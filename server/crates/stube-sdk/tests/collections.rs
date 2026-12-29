//! One shared collection and a private one for each member, in a module that has nothing else.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]
use std::sync::Arc;
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    AccountId, Capability, HouseholdId, Manifest, Migration, ModuleCtx, Principal, PrincipalKind,
    SharedMetrics, TxScope,
    authz::{Authz, ObjectRef},
    collections::{Collections, Opened},
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    db::sqlx,
    principal::{Jti, Role, Scopes},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};
use uuid::Uuid;

const SHELVES: Collections = Collections::new("books", "shelf", "shelves");

const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "shelves",
    sql: "CREATE TABLE shelves (
              household_id uuid NOT NULL, id uuid NOT NULL, account_id uuid, left_at timestamptz,
              PRIMARY KEY (household_id, id),
              UNIQUE NULLS NOT DISTINCT (household_id, account_id));
          SELECT core.enable_tenant_isolation('shelves');",
}];

async fn setup() -> (TestDb, ModuleCtx, HouseholdId) {
    let db = TestDb::new().await.unwrap();
    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        MigrationSource::module("books", MIGRATIONS),
    ];
    migrate(db.db(), &sources).await.unwrap();
    let shelf = SHELVES.authz_type();
    let core = stube_authz::builtins::builtins();
    let types = core.iter().map(|def| ("core", def));
    let types = types.chain([("books", &shelf)]);
    let engine =
        stube_authz::engine::Engine::new(Arc::new(stube_authz::schema::compile(types).unwrap()));
    let manifest = Manifest::new("books", "1.0.0")
        .contract("^1.27")
        .capabilities(&[Capability::Db, Capability::Authz]);
    let metrics = ModuleMetrics::new("books", Arc::new(SharedMetrics::default()));
    let ctx = ModuleCtxBuilder::new(&manifest, ().into(), metrics)
        .tx_source(Arc::new(
            ModuleTxSource::new(db.db().clone(), "books").unwrap(),
        ))
        .service::<dyn Authz>(
            Capability::Authz,
            Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine), "books")),
        )
        .sealer(Arc::new(NoSealer))
        .household_modules(Arc::new(AllModulesOn))
        .cursors(Arc::new(NoCursors))
        .build()
        .unwrap();
    let home = Households::new(db.db().clone()).create("Home").await;
    (db, ctx, home.unwrap().id)
}

/// Someone who belongs to the household, with every right of an administrator in their token.
async fn person(db: &TestDb, home: HouseholdId, role: Role) -> Principal {
    let name = match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
        Role::Guest => "guest",
    };
    let account = AccountId::new();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id,kind,username,display_name,instance_admin,created_at)
         VALUES ($1,'person',$2,'Person',$3,now())",
    )
    .bind(account)
    .bind(account.uuid().simple().to_string())
    .bind(role != Role::Guest)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,$3,now())",
    )
    .bind(home)
    .bind(account)
    .bind(name)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let scopes = Scopes::from_iter(["core:admin", "instance:admin"]);
    Principal::mint(PrincipalKind::User, Jti::new("session"), scopes)
        .with_account_id(account)
        .with_household_id(home)
        .with_membership_role(role)
}

async fn open(ctx: &ModuleCtx, who: &Principal, permission: &str) -> Opened {
    let mut tx = ctx
        .begin(&TxScope::from_principal(who).unwrap())
        .await
        .unwrap();
    let opened = SHELVES.open(ctx, &mut tx, who, permission).await.unwrap();
    tx.commit().await.unwrap();
    opened
}

#[tokio::test]
async fn a_role_never_opens_a_private_collection() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let others = [
        person(&db, home, Role::Owner).await,
        person(&db, home, Role::Admin).await,
        person(&db, home, Role::Member).await,
        person(&db, home, Role::Guest).await,
    ];
    let hers = open(&ctx, &anna, "edit").await;
    let object = |id: Uuid| ObjectRef::new("books/shelf", id);
    let private = object(hers.private.unwrap());
    for other in &others {
        for permission in ["view", "edit"] {
            let theirs = open(&ctx, other, permission).await;
            let guest = theirs.private.is_none();
            assert_eq!(theirs.shared, hers.shared.filter(|_| !guest));
            assert_ne!(theirs.private, hers.private);
            let mut tx = ctx
                .begin(&TxScope::from_principal(other).unwrap())
                .await
                .unwrap();
            let authz = ctx.authz().unwrap();
            let held = authz.check(&mut tx, other, permission, &private).await;
            assert!(!held.unwrap());
        }
    }
    assert_eq!(open(&ctx, &others[3], "view").await.private, None);

    // The same without a caller, as an export asks.
    let scope = TxScope::for_job(home, "books.test");
    let mut tx = ctx.begin(&scope).await.unwrap();
    let account = |who: &Principal| who.account_id().unwrap();
    let own = SHELVES.private_of(&ctx, &mut tx, account(&anna)).await;
    assert_eq!(own.unwrap(), hers.private);
    for other in &others {
        let own = SHELVES.private_of(&ctx, &mut tx, account(other)).await;
        assert_ne!(own.unwrap(), hers.private);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_first_requests_make_one_collection() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let bert = person(&db, home, Role::Owner).await;
    let (one, two, three) = tokio::join!(
        open(&ctx, &anna, "view"),
        open(&ctx, &bert, "view"),
        open(&ctx, &anna, "edit"),
    );
    assert_eq!((one.shared, one.private), (three.shared, three.private));
    assert_eq!(one.shared, two.shared);
    assert!(one.private.is_some() && two.private.is_some());
    assert_ne!(one.private, two.private);
    let mut tx = ctx
        .begin(&TxScope::from_principal(&anna).unwrap())
        .await
        .unwrap();
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM shelves")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(made, 3);
}

#[tokio::test]
async fn private_only_makes_no_shared_collection() {
    const DRAWERS: Collections = Collections::new("books", "shelf", "shelves").private_only();
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let bert = person(&db, home, Role::Owner).await;
    let guest = person(&db, home, Role::Guest).await;
    let mut own = Vec::new();
    // Twice, because the second request finds what the first one made.
    for who in [&anna, &bert, &guest, &anna] {
        let mut tx = ctx
            .begin(&TxScope::from_principal(who).unwrap())
            .await
            .unwrap();
        let opened = DRAWERS.open(&ctx, &mut tx, who, "edit").await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(opened.shared, None);
        own.push(opened.private);
    }
    assert_eq!(own[2], None);
    assert_eq!(own[0], own[3]);
    assert!(own[0].is_some() && own[1].is_some() && own[0] != own[1]);
    let scope = TxScope::for_job(home, "books.test");
    DRAWERS.tidy(&ctx, &scope).await.unwrap();
    let mut tx = ctx.begin(&scope).await.unwrap();
    let made: Vec<Option<Uuid>> = sqlx::query_scalar("SELECT account_id FROM shelves")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(made.len(), 2);
    assert!(made.iter().all(Option::is_some));
}
