//! One shared collection, a private one for each member and those that people add, in a module
//! that has nothing else.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]
use serde_json::{Value, json};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    AccountId, Capability, Contributions, GlobalId, HouseholdId, HouseholdTx, Manifest, Migration,
    Module, ModuleCtx, ModuleError, ModulesConfig, Principal, PrincipalKind, Problem, Registry,
    SharedMetrics, TxScope, Validators,
    authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite},
    collections::{
        Collections, Opened,
        added::{Added, DeletionTable, Deletions, LIMIT, NameRefused, Row, valid_name},
        hold_access,
    },
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    db::sqlx,
    events::{DeliveryTx, EventEnvelope, EventHandler, EventId, EventSubscriber},
    principal::{Jti, Role, Scopes},
    search::Search,
    time::{Duration as TimeDuration, OffsetDateTime},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer, NoSearch};
use uuid::Uuid;

const SHELVES: Collections = Collections::new("books", "shelf", "shelves");
const BOXES: Added = Added::new("books", "box", "boxes");
const DELETIONS: Deletions = Deletions::new(
    "books.deletions",
    BOXES,
    &[DeletionTable {
        table: "cards",
        collection: "book_id",
        time: "kept_at",
        people: "seen_by",
    }],
);

const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "shelves",
    sql: "CREATE TABLE shelves (
              household_id uuid NOT NULL, id uuid NOT NULL, account_id uuid, left_at timestamptz,
              PRIMARY KEY (household_id, id),
              UNIQUE NULLS NOT DISTINCT (household_id, account_id));
          CREATE TABLE boxes (
              household_id uuid NOT NULL, id uuid NOT NULL, account_id uuid, left_at timestamptz,
              added boolean NOT NULL, name text, deleted_at timestamptz,
              PRIMARY KEY (household_id, id));
          CREATE TABLE cards (
              household_id uuid NOT NULL, id uuid NOT NULL, book_id uuid,
              kept_at timestamptz NOT NULL, seen_by uuid[],
              PRIMARY KEY (household_id, id));
          SELECT core.enable_tenant_isolation('shelves');
          SELECT core.enable_tenant_isolation('boxes');
          SELECT core.enable_tenant_isolation('cards');",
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
    let (shelf, added) = (SHELVES.authz_type(), BOXES.authz_type());
    let core = stube_authz::builtins::builtins();
    let types = core.iter().map(|def| ("core", def));
    let types = types.chain([("books", &shelf), ("books", &added)]);
    let engine =
        stube_authz::engine::Engine::new(Arc::new(stube_authz::schema::compile(types).unwrap()));
    let manifest = Manifest::new("books", "1.0.0")
        .contract("^1.27")
        .capabilities(&[Capability::Db, Capability::Authz, Capability::Search]);
    let metrics = ModuleMetrics::new("books", Arc::new(SharedMetrics::default()));
    let ctx = ModuleCtxBuilder::new(&manifest, ().into(), metrics)
        .tx_source(Arc::new(
            ModuleTxSource::new(db.db().clone(), "books").unwrap(),
        ))
        .service::<dyn Authz>(
            Capability::Authz,
            Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine), "books")),
        )
        .service::<dyn Search>(Capability::Search, Arc::new(NoSearch))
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

async fn begin(ctx: &ModuleCtx, who: &Principal) -> HouseholdTx {
    let scope = TxScope::from_principal(who).unwrap();
    ctx.begin(&scope).await.unwrap()
}

async fn add(ctx: &ModuleCtx, who: &Principal, name: &str) -> Result<Row, Problem> {
    let mut tx = begin(ctx, who).await;
    let made = BOXES.create(ctx, &mut tx, who, name, &[]).await?;
    tx.commit().await?;
    Ok(made)
}

/// What a token may do.
const READ: (bool, bool) = (true, false);
const EDIT: (bool, bool) = (false, true);

/// The names of those that this person can use.
async fn boxes(ctx: &ModuleCtx, who: &Principal, token: (bool, bool)) -> Vec<String> {
    let mut tx = begin(ctx, who).await;
    let rows = BOXES.open(ctx, &mut tx, who, token).await.unwrap();
    rows.into_iter().map(|row| row.name).collect()
}

#[tokio::test]
async fn someone_else_never_opens_an_added_collection() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let made = add(&ctx, &anna, "Attic").await.unwrap();
    let gone = add(&ctx, &anna, "Cellar").await.unwrap();
    let mut tx = begin(&ctx, &anna).await;
    let deleted = BOXES.delete(&ctx, &mut tx, &anna, gone.id).await;
    deleted.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(boxes(&ctx, &anna, EDIT).await, ["Attic"]);
    for role in [Role::Owner, Role::Admin, Role::Member, Role::Guest] {
        let other = person(&db, home, role).await;
        for token in [READ, EDIT, (true, true)] {
            assert_eq!(boxes(&ctx, &other, token).await, [""; 0]);
        }
        let mut tx = begin(&ctx, &other).await;
        let theirs = BOXES.deleted(&ctx, &mut tx, &other).await.unwrap();
        assert!(theirs.is_empty());
        let account = other.account_id().unwrap();
        let theirs = BOXES.owned_by(&ctx, &mut tx, account).await.unwrap();
        assert!(theirs.is_empty());
        let name = Some("Mine");
        let changed = BOXES.change(&mut tx, &other, made.id, name, &[]).await;
        assert_eq!(changed.unwrap_err().status().as_u16(), 403);
        let deleted = BOXES.delete(&ctx, &mut tx, &other, made.id).await;
        assert_eq!(deleted.unwrap_err().status().as_u16(), 403);
        let restored = BOXES.restore(&ctx, &mut tx, &other, gone.id).await;
        assert_eq!(restored.unwrap_err().status().as_u16(), 404);
        let taken = BOXES.take_over(&ctx, &mut tx, &other, made.id).await;
        assert_eq!(taken.unwrap_err().status().as_u16(), 404);
    }
    assert_eq!(boxes(&ctx, &anna, EDIT).await, ["Attic"]);
}

#[tokio::test]
async fn who_can_only_see_one_changes_nothing_and_loses_it_when_it_is_deleted() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let bert = person(&db, home, Role::Member).await;
    let guest = person(&db, home, Role::Guest).await;
    let made = add(&ctx, &anna, "Attic").await.unwrap();
    let mut tx = begin(&ctx, &anna).await;
    let sees = [&bert, &guest].map(|who| {
        let who = SubjectRef::new("core/account", who.account_id().unwrap().uuid());
        TupleWrite::permanent(TupleKey::new(BOXES.object(made.id), "viewer", who))
    });
    let authz = ctx.authz().unwrap();
    authz.write(&mut tx, &anna, &sees, &[]).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(boxes(&ctx, &bert, READ).await, ["Attic"]);
    assert_eq!(boxes(&ctx, &bert, EDIT).await, [""; 0]);
    assert_eq!(boxes(&ctx, &guest, READ).await, [""; 0]);
    let mut tx = begin(&ctx, &bert).await;
    let changed = BOXES.change(&mut tx, &bert, made.id, Some("Mine"), &[]);
    assert_eq!(changed.await.unwrap_err().status().as_u16(), 403);
    let deleted = BOXES.delete(&ctx, &mut tx, &bert, made.id).await;
    assert_eq!(deleted.unwrap_err().status().as_u16(), 403);
    drop(tx);

    let mut tx = begin(&ctx, &anna).await;
    let deleted = BOXES.delete(&ctx, &mut tx, &anna, made.id).await;
    deleted.unwrap();
    let restored = BOXES.restore(&ctx, &mut tx, &anna, made.id).await;
    restored.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(boxes(&ctx, &anna, EDIT).await, ["Attic"]);
    assert_eq!(boxes(&ctx, &bert, READ).await, [""; 0]);
}

#[test]
fn a_name_says_nothing_false() {
    for name in [
        "Club",
        "Family 👨\u{200d}👩\u{200d}👧 ❤\u{fe0f}",
        "Private lessons",
        "مدرسة",
    ] {
        assert_eq!(valid_name(&format!(" {name}\n"), 60).as_deref(), Ok(name));
    }
    assert_eq!(valid_name(&"é".repeat(60), 60).unwrap().chars().count(), 60);
    for (name, why) in [
        ("", NameRefused::Length),
        (" \u{200d}\u{fe0f} ", NameRefused::Length),
        (&"é".repeat(61), NameRefused::Length),
        ("Club\u{202e}", NameRefused::Hidden),
        ("Pri\u{200b}vate", NameRefused::Hidden),
        ("Club\nTrip", NameRefused::Hidden),
        ("PRIVATE", NameRefused::Reserved),
        ("House\u{200d}hold", NameRefused::Reserved),
    ] {
        assert_eq!(valid_name(name, 60), Err(why), "{name:?}");
    }
}

#[tokio::test]
async fn limit_counts_deleted_ones() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let first = add(&ctx, &anna, "Attic").await.unwrap();
    let mut tx = begin(&ctx, &anna).await;
    let deleted = BOXES.delete(&ctx, &mut tx, &anna, first.id).await;
    deleted.unwrap();
    tx.commit().await.unwrap();
    for _ in 1..LIMIT {
        add(&ctx, &anna, "Attic").await.unwrap();
    }
    let refused = add(&ctx, &anna, "Attic").await.unwrap_err();
    assert_eq!(refused.status().as_u16(), 507);
    // Everyone has a limit of their own.
    let bert = person(&db, home, Role::Member).await;
    add(&ctx, &bert, "Attic").await.unwrap();
}

/// Moves the day when their owner left into the past.
async fn left(ctx: &ModuleCtx, scope: &TxScope, days: i32) {
    let mut tx = ctx.begin(scope).await.unwrap();
    sqlx::query("UPDATE boxes SET left_at=now()-make_interval(days=>$1) WHERE left_at IS NOT NULL")
        .bind(days)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    BOXES.tidy(ctx, scope).await.unwrap();
}

#[tokio::test]
async fn leaver_loses_what_only_they_saw_after_30_days() {
    let (db, ctx, home) = setup().await;
    let scope = TxScope::for_job(home, "books.box");
    let anna = person(&db, home, Role::Member).await;
    let bert = person(&db, home, Role::Member).await;
    add(&ctx, &anna, "Attic").await.unwrap();
    add(&ctx, &bert, "Cellar").await.unwrap();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(home)
        .bind(anna.account_id().unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    BOXES.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(boxes(&ctx, &anna, READ).await, [""; 0]);
    for (days, names) in [(29, vec!["Attic", "Cellar"]), (31, vec!["Cellar"])] {
        left(&ctx, &scope, days).await;
        let mut tx = ctx.begin(&scope).await.unwrap();
        let kept: Vec<String> = sqlx::query_scalar("SELECT name FROM boxes ORDER BY name")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        assert_eq!(kept, names, "after {days} days");
    }
    assert_eq!(boxes(&ctx, &bert, EDIT).await, ["Cellar"]);
}

/// Takes what a writing request takes.
async fn hold(ctx: &ModuleCtx, who: &Principal) -> Result<HouseholdTx, u16> {
    let mut tx = begin(ctx, who).await;
    let held = hold_access(ctx, &mut tx, who).await;
    held.map(|()| tx)
        .map_err(|problem| problem.status().as_u16())
}

async fn in_time<T>(work: impl Future<Output = T>) -> T {
    let done = tokio::time::timeout(Duration::from_secs(20), work).await;
    done.unwrap()
}

/// Changes something about the household as the server does.
async fn change(db: &TestDb, home: HouseholdId, who: &Principal, statement: &'static str) {
    let mut tx = db.db().instance_tx().await.unwrap();
    let query = sqlx::query(statement).bind(home);
    let query = query.bind(who.account_id().unwrap());
    query.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn writers_hold_access_together_also_when_they_are_the_first() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let bert = person(&db, home, Role::Guest).await;
    let first = hold(&ctx, &anna).await.unwrap();
    let second = in_time(hold(&ctx, &bert)).await.unwrap();
    first.commit().await.unwrap();
    second.commit().await.unwrap();

    let forget = "DELETE FROM core.authz_revisions WHERE household_id=$1 AND $2::uuid IS NOT NULL";
    change(&db, home, &anna, forget).await;
    let one = async |who| hold(&ctx, who).await.unwrap().commit().await.unwrap();
    in_time(async { tokio::join!(one(&anna), one(&bert)) }).await;
}

#[tokio::test]
async fn hold_reads_the_role_of_now() {
    let (db, ctx, home) = setup().await;
    let owner = person(&db, home, Role::Owner).await;
    let set = "UPDATE core.memberships SET role='member' WHERE household_id=$1 AND account_id=$2";
    change(&db, home, &owner, set).await;
    // What a member may do is all that these collections ask for.
    hold(&ctx, &owner).await.unwrap();
    let set = "UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2";
    change(&db, home, &owner, set).await;
    assert_eq!(hold(&ctx, &owner).await.unwrap_err(), 403);
    let leave = "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2";
    change(&db, home, &owner, leave).await;
    assert_eq!(hold(&ctx, &owner).await.unwrap_err(), 401);
}

/// A long import keeps a change of access waiting, and the other way round.
#[tokio::test]
async fn too_long_a_wait_says_try_again() {
    let (db, ctx, home) = setup().await;
    let anna = person(&db, home, Role::Member).await;
    let impatient = async || {
        let mut tx = begin(&ctx, &anna).await;
        let limit = sqlx::query("SET LOCAL statement_timeout='100ms'");
        limit.execute(tx.conn()).await.unwrap();
        tx
    };
    let authz = ctx.authz().unwrap();
    let saving = hold(&ctx, &anna).await.unwrap();
    let mut sharing = impatient().await;
    let refused = authz.write(&mut sharing, &anna, &[], &[]).await;
    let refused = Problem::from(refused.unwrap_err());
    assert_eq!(refused.status().as_u16(), 503);
    drop((saving, sharing));

    let mut sharing = begin(&ctx, &anna).await;
    authz.write(&mut sharing, &anna, &[], &[]).await.unwrap();
    let mut saving = impatient().await;
    let refused = hold_access(&ctx, &mut saving, &anna).await;
    assert_eq!(refused.unwrap_err().status().as_u16(), 503);
}

const SUBSCRIBER: &str = "books.deletions";
const SHARE_CREATED: &str = "dev.stube.core.share.created";
const SHARE_DELETED: &str = "dev.stube.core.share.deleted";
const MEMBERSHIP_REMOVED: &str = "dev.stube.core.membership.removed";
const JOIN_MEMBERSHIP: &str =
    "INSERT INTO core.memberships (household_id,account_id,role,created_at)
     VALUES ($1,$2,'member',now())";
const LEAVE_MEMBERSHIP: &str =
    "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2";

struct DeletionModule(Arc<OnceLock<ModuleCtx>>);

impl Module for DeletionModule {
    fn manifest(&self) -> Manifest {
        Manifest::new("books", "1.0.0")
            .contract("^1")
            .capabilities(&[Capability::Events])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        DELETIONS.contribute(contributions, self.0.clone());
        Ok(())
    }
}

struct DeletionFixture {
    db: TestDb,
    ctx: ModuleCtx,
    home: HouseholdId,
    handler: Arc<dyn EventHandler>,
    anna: Principal,
    ben: Principal,
    eve: Principal,
    anna_account: Uuid,
    ben_account: Uuid,
    cleo_account: Uuid,
    eve_account: Uuid,
    book: Row,
    other_book: Row,
}

async fn deletion_fixture() -> DeletionFixture {
    let (db, ctx, home) = setup().await;

    let cell = Arc::new(OnceLock::new());
    cell.set(ctx.clone()).unwrap();
    let mut registry = Registry::default();
    registry.provide(Capability::Events);
    registry.register(Box::new(DeletionModule(cell))).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let collected = stube_sdk::contributions::collect(&order, &Validators::new()).unwrap();
    let mut subscribers = collected.contributions.get::<EventSubscriber>();
    let (_, subscriber) = subscribers.next().unwrap();
    assert_eq!(subscriber.name, SUBSCRIBER);
    let handler = subscriber.handler.clone();

    let anna = person(&db, home, Role::Member).await;
    let ben = person(&db, home, Role::Member).await;
    let cleo = person(&db, home, Role::Member).await;
    let other_home = Households::new(db.db().clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let eve = person(&db, other_home, Role::Member).await;
    let anna_account = anna.account_id().unwrap().uuid();
    let ben_account = ben.account_id().unwrap().uuid();
    let cleo_account = cleo.account_id().unwrap().uuid();
    let eve_account = eve.account_id().unwrap().uuid();
    let book = add(&ctx, &anna, "Attic").await.unwrap();
    let other_book = add(&ctx, &eve, "Other attic").await.unwrap();

    DeletionFixture {
        db,
        ctx,
        home,
        handler,
        anna,
        ben,
        eve,
        anna_account,
        ben_account,
        cleo_account,
        eve_account,
        book,
        other_book,
    }
}

fn sorted(mut accounts: Vec<Uuid>) -> Vec<Uuid> {
    accounts.sort_unstable();
    accounts
}

async fn stored_seen_by(
    fixture: &DeletionFixture,
    actor: &Principal,
    card: Uuid,
) -> Option<Vec<Uuid>> {
    let mut tx = begin(&fixture.ctx, actor).await;
    let row: Option<Option<Vec<Uuid>>> =
        sqlx::query_scalar("SELECT seen_by FROM cards WHERE id=$1")
            .bind(card)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    row.flatten()
}

async fn assert_seen_by(
    fixture: &DeletionFixture,
    actor: &Principal,
    cards: &[Uuid],
    expected: &[Uuid],
) {
    for card in cards {
        let stored = stored_seen_by(fixture, actor, *card).await;
        assert_eq!(stored.map(sorted), Some(sorted(expected.to_vec())));
    }
}

async fn keep_deleted_card(
    fixture: &DeletionFixture,
    actor: &Principal,
    book: Option<Uuid>,
    kept_at: OffsetDateTime,
    expected: &[Uuid],
) -> Uuid {
    let mut tx = begin(&fixture.ctx, actor).await;
    let people = DELETIONS
        .seen_by(&fixture.ctx, &mut tx, book)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sorted(people.clone()), sorted(expected.to_vec()));
    let card = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO cards(household_id,id,book_id,kept_at,seen_by) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(tx.household().uuid())
    .bind(card)
    .bind(book)
    .bind(kept_at)
    .bind(Some(people))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    card
}

async fn change_tuple(
    fixture: &DeletionFixture,
    actor: &Principal,
    book: Uuid,
    relation: &str,
    subject: SubjectRef,
    add: bool,
) {
    let mut tx = begin(&fixture.ctx, actor).await;
    let key = TupleKey::new(BOXES.object(book), relation, subject);
    let authz = fixture.ctx.authz().unwrap();
    if add {
        let writes = [TupleWrite::permanent(key)];
        authz.write(&mut tx, actor, &writes, &[]).await.unwrap();
    } else {
        authz.write(&mut tx, actor, &[], &[key]).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn grant_editor(
    fixture: &DeletionFixture,
    actor: &Principal,
    book: Uuid,
    account: Uuid,
    time: OffsetDateTime,
) {
    change_tuple(
        fixture,
        actor,
        book,
        "editor",
        SubjectRef::new("core/account", account),
        true,
    )
    .await;
    deliver_event(
        fixture,
        actor,
        SHARE_CREATED,
        share_event(book, &[account]),
        time,
    )
    .await;
}

async fn revoke_editor(
    fixture: &DeletionFixture,
    actor: &Principal,
    book: Uuid,
    account: Uuid,
    time: OffsetDateTime,
) {
    change_tuple(
        fixture,
        actor,
        book,
        "editor",
        SubjectRef::new("core/account", account),
        false,
    )
    .await;
    deliver_event(fixture, actor, SHARE_DELETED, share_event(book, &[]), time).await;
}

fn share_event(book: Uuid, gained: &[Uuid]) -> Value {
    let newly_viewing: Vec<String> = gained
        .iter()
        .map(|account| format!("stube:core:account:{account}"))
        .collect();
    json!({"object": format!("stube:books:box:{book}"), "newly_viewing": newly_viewing})
}

fn membership_event(account: Uuid) -> Value {
    json!({"account": format!("stube:core:account:{account}")})
}

async fn deliver_event(
    fixture: &DeletionFixture,
    actor: &Principal,
    kind: &str,
    data: Value,
    time: OffsetDateTime,
) {
    let scope = TxScope::from_principal(actor).unwrap();
    let home = scope.household();
    let tx = fixture.ctx.begin(&scope).await.unwrap();
    let mut delivery = DeliveryTx::household(tx, scope);
    let subject = GlobalId::from_parts("core", "event", Uuid::now_v7()).unwrap();
    let event = EventEnvelope::new(EventId::new(), home, "core", kind, subject, data, time);
    fixture.handler.handle(&mut delivery, &event).await.unwrap();
    delivery.into_household().unwrap().commit().await.unwrap();
}

fn next_time(clock: &mut OffsetDateTime) -> OffsetDateTime {
    let now = *clock;
    *clock += TimeDuration::seconds(10);
    now
}

async fn assert_collection_refused(fixture: &DeletionFixture, collection: Uuid) {
    let mut tx = begin(&fixture.ctx, &fixture.anna).await;
    let error = DELETIONS
        .seen_by(&fixture.ctx, &mut tx, Some(collection))
        .await
        .unwrap_err();
    assert_eq!(error.status().as_u16(), 404);
    tx.rollback().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_owner_and_viewers_are_stored() {
    let fixture = deletion_fixture().await;
    let mut clock = OffsetDateTime::now_utc() - TimeDuration::minutes(10);
    let gift = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account],
    )
    .await;
    assert_seen_by(&fixture, &fixture.anna, &[gift], &[fixture.anna_account]).await;

    grant_editor(
        &fixture,
        &fixture.anna,
        fixture.book.id,
        fixture.ben_account,
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(&fixture, &fixture.anna, &[gift], &[fixture.anna_account]).await;
    let seen = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[seen],
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn access_that_ended_hides_older_deletions() {
    let fixture = deletion_fixture().await;
    let mut clock = OffsetDateTime::now_utc() - TimeDuration::minutes(10);
    let gift = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account],
    )
    .await;
    let other_card = keep_deleted_card(
        &fixture,
        &fixture.eve,
        Some(fixture.other_book.id),
        next_time(&mut clock),
        &[fixture.eve_account],
    )
    .await;

    grant_editor(
        &fixture,
        &fixture.anna,
        fixture.book.id,
        fixture.ben_account,
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(&fixture, &fixture.anna, &[gift], &[fixture.anna_account]).await;
    let seen = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[seen],
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;

    revoke_editor(
        &fixture,
        &fixture.anna,
        fixture.book.id,
        fixture.ben_account,
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[gift, seen],
        &[fixture.anna_account],
    )
    .await;

    grant_editor(
        &fixture,
        &fixture.anna,
        fixture.book.id,
        fixture.ben_account,
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[gift, seen],
        &[fixture.anna_account],
    )
    .await;
    let back = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[back],
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;

    assert_seen_by(
        &fixture,
        &fixture.eve,
        &[other_card],
        &[fixture.eve_account],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_left_finds_nothing_older() {
    let fixture = deletion_fixture().await;
    let mut clock = OffsetDateTime::now_utc() - TimeDuration::minutes(10);
    let everyone = SubjectRef::new("core/household", fixture.home.uuid()).with_relation("edit");
    change_tuple(
        &fixture,
        &fixture.anna,
        fixture.book.id,
        "editor",
        everyone,
        true,
    )
    .await;
    deliver_event(
        &fixture,
        &fixture.anna,
        SHARE_CREATED,
        share_event(
            fixture.book.id,
            &[fixture.ben_account, fixture.cleo_account],
        ),
        next_time(&mut clock),
    )
    .await;
    let rope = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[
            fixture.anna_account,
            fixture.ben_account,
            fixture.cleo_account,
        ],
    )
    .await;

    change(&fixture.db, fixture.home, &fixture.ben, LEAVE_MEMBERSHIP).await;
    deliver_event(
        &fixture,
        &fixture.anna,
        MEMBERSHIP_REMOVED,
        membership_event(fixture.ben_account),
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[rope],
        &[fixture.anna_account, fixture.cleo_account],
    )
    .await;

    change(&fixture.db, fixture.home, &fixture.ben, JOIN_MEMBERSHIP).await;
    let back = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[
            fixture.anna_account,
            fixture.ben_account,
            fixture.cleo_account,
        ],
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[rope],
        &[fixture.anna_account, fixture.cleo_account],
    )
    .await;
    assert_seen_by(
        &fixture,
        &fixture.anna,
        &[back],
        &[
            fixture.anna_account,
            fixture.ben_account,
            fixture.cleo_account,
        ],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_later_owner_sees_only_what_they_saw() {
    let fixture = deletion_fixture().await;
    let mut clock = OffsetDateTime::now_utc() - TimeDuration::minutes(10);
    let before = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account],
    )
    .await;
    grant_editor(
        &fixture,
        &fixture.anna,
        fixture.book.id,
        fixture.ben_account,
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(&fixture, &fixture.anna, &[before], &[fixture.anna_account]).await;
    let while_ben = keep_deleted_card(
        &fixture,
        &fixture.anna,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.anna_account, fixture.ben_account],
    )
    .await;

    let mut tx = begin(&fixture.ctx, &fixture.anna).await;
    sqlx::query(
        "WITH owner AS (
             DELETE FROM core.authz_tuples WHERE object_id=$1 AND relation='owner'
         )
         UPDATE boxes SET account_id=NULL WHERE id=$1",
    )
    .bind(fixture.book.id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin(&fixture.ctx, &fixture.ben).await;
    BOXES
        .take_over(&fixture.ctx, &mut tx, &fixture.ben, fixture.book.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let after = keep_deleted_card(
        &fixture,
        &fixture.ben,
        Some(fixture.book.id),
        next_time(&mut clock),
        &[fixture.ben_account],
    )
    .await;

    grant_editor(
        &fixture,
        &fixture.ben,
        fixture.book.id,
        fixture.cleo_account,
        next_time(&mut clock),
    )
    .await;
    assert_seen_by(&fixture, &fixture.ben, &[before], &[]).await;
    assert_seen_by(
        &fixture,
        &fixture.ben,
        &[while_ben, after],
        &[fixture.ben_account],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_or_deleted_collection_is_refused() {
    let fixture = deletion_fixture().await;

    assert_collection_refused(&fixture, Uuid::now_v7()).await;

    let deleted = add(&fixture.ctx, &fixture.anna, "Gone").await.unwrap();
    let mut tx = begin(&fixture.ctx, &fixture.anna).await;
    BOXES
        .delete(&fixture.ctx, &mut tx, &fixture.anna, deleted.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_collection_refused(&fixture, deleted.id).await;

    assert_collection_refused(&fixture, fixture.other_book.id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_default_collection_stores_nobody() {
    let fixture = deletion_fixture().await;
    let mut tx = begin(&fixture.ctx, &fixture.anna).await;
    assert_eq!(
        DELETIONS
            .seen_by(&fixture.ctx, &mut tx, None)
            .await
            .unwrap(),
        None
    );

    let default_book = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO boxes(household_id,id,account_id,added,name)
         VALUES ($1,$2,NULL,false,'Shared')",
    )
    .bind(fixture.home.uuid())
    .bind(default_book)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(
        DELETIONS
            .seen_by(&fixture.ctx, &mut tx, Some(default_book))
            .await
            .unwrap(),
        None
    );
    tx.commit().await.unwrap();
}
