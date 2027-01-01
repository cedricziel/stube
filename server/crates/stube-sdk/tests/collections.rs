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
        added::{Added, Deletions, LIMIT, NameRefused, Row, valid_name},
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
    &[("cards", "book_id", "kept_at", "seen_by")],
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

macro_rules! run {
    ($sql:expr, $conn:expr $(, $arg:expr)* $(,)?) => {
        sqlx::query($sql)$(.bind($arg))*.execute($conn).await
    };
}
macro_rules! one {
    ($sql:expr, $conn:expr $(, $arg:expr)* $(,)?) => {
        sqlx::query_scalar($sql)$(.bind($arg))*.fetch_optional($conn).await
    };
}
const CREATED: &str = "dev.stube.core.share.created";
const DELETED: &str = "dev.stube.core.share.deleted";
const LEFT: &str = "dev.stube.core.membership.removed";
const JOIN: &str = "INSERT INTO core.memberships (household_id,account_id,role,created_at) VALUES ($1,$2,'member',now())";
const LEAVE: &str = "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2";
type Time = OffsetDateTime;
type Handler = Arc<dyn EventHandler>;
struct DeletionModule(Arc<OnceLock<ModuleCtx>>);
impl Module for DeletionModule {
    fn manifest(&self) -> Manifest {
        let m = Manifest::new("books", "1.0.0").contract("^1");
        m.capabilities(&[Capability::Events])
    }
    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        DELETIONS.contribute(contributions, self.0.clone());
        Ok(())
    }
}
fn sorted(mut accounts: Vec<Uuid>) -> Vec<Uuid> {
    accounts.sort_unstable();
    accounts
}
async fn check(ctx: &ModuleCtx, who: &Principal, cards: &[Uuid], want: &[Uuid]) {
    let mut tx = begin(ctx, who).await;
    for card in cards {
        let sql = "SELECT seen_by FROM cards WHERE id=$1";
        let row: Option<Option<Vec<Uuid>>> = one!(sql, tx.conn(), card).unwrap();
        assert_eq!(row.flatten().map(sorted), Some(sorted(want.to_vec())));
    }
}
async fn kept(c: &ModuleCtx, u: &Principal, book: Option<Uuid>, t: Time, w: &[Uuid]) -> Uuid {
    let mut tx = begin(c, u).await;
    let people = DELETIONS.seen_by(c, &mut tx, book).await.unwrap();
    assert_eq!(people.clone().map(sorted), Some(sorted(w.to_vec())));
    let id = Uuid::now_v7();
    let sql = "INSERT INTO cards(household_id,id,book_id,kept_at,seen_by)
               VALUES ($1,$2,$3,$4,$5)";
    run!(sql, tx.conn(), tx.household().uuid(), id, book, t, people).unwrap();
    tx.commit().await.unwrap();
    id
}
async fn tuple(c: &ModuleCtx, a: &Principal, book: Uuid, r: &str, s: SubjectRef, add: bool) {
    let mut tx = begin(c, a).await;
    let key = TupleKey::new(BOXES.object(book), r, s);
    let authz = c.authz().unwrap();
    let done = if add {
        let writes = [TupleWrite::permanent(key)];
        authz.write(&mut tx, a, &writes, &[]).await
    } else {
        authz.write(&mut tx, a, &[], &[key]).await
    };
    done.unwrap();
    tx.commit().await.unwrap();
}
fn share(book: Uuid, gained: &[Uuid]) -> Value {
    let g: Vec<_> = gained
        .iter()
        .map(|i| format!("stube:core:account:{i}"))
        .collect();
    json!({"object": format!("stube:books:box:{book}"), "newly_viewing": g})
}
async fn send(c: &ModuleCtx, h: &Handler, who: &Principal, kind: &str, data: Value, at: Time) {
    let scope = TxScope::from_principal(who).unwrap();
    let home = scope.household();
    let tx = c.begin(&scope).await.unwrap();
    let mut delivery = DeliveryTx::household(tx, scope);
    let subject = GlobalId::from_parts("core", "event", Uuid::now_v7()).unwrap();
    let event = EventEnvelope::new(EventId::new(), home, "core", kind, subject, data, at);
    h.handle(&mut delivery, &event).await.unwrap();
    delivery.into_household().unwrap().commit().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_saw_a_deletion() {
    let (db, ctx, home) = setup().await;
    let cell = Arc::new(OnceLock::new());
    cell.set(ctx.clone()).unwrap();
    let mut registry = Registry::default();
    registry.provide(Capability::Events);
    registry.register(Box::new(DeletionModule(cell))).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let all = stube_sdk::contributions::collect(&order, &Validators::new()).unwrap();
    let mut subs = all.contributions.get::<EventSubscriber>();
    let (_, subscriber) = subs.next().unwrap();
    assert_eq!(subscriber.name, "books.deletions");
    let h: Handler = subscriber.handler.clone();
    let anna = person(&db, home, Role::Member).await;
    let ben = person(&db, home, Role::Member).await;
    let cleo = person(&db, home, Role::Member).await;
    let other = Households::new(db.db().clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let eve = person(&db, other, Role::Member).await;
    let [a, b, c, ev] = [&anna, &ben, &cleo, &eve].map(|p| p.account_id().unwrap().uuid());
    let b_who = SubjectRef::new("core/account", b);
    let c_who = SubjectRef::new("core/account", c);
    let book = add(&ctx, &anna, "Attic").await.unwrap();
    let other_book = add(&ctx, &eve, "Other attic").await.unwrap();
    let mut clock = OffsetDateTime::now_utc() - TimeDuration::minutes(10);
    let mut at = || {
        let now = clock;
        clock += TimeDuration::seconds(10);
        now
    };
    let mut tx = begin(&ctx, &anna).await;
    assert_eq!(DELETIONS.seen_by(&ctx, &mut tx, None).await.unwrap(), None);
    tx.commit().await.unwrap();
    let gift = kept(&ctx, &anna, Some(book.id), at(), &[a]).await;
    let other_card = kept(&ctx, &eve, Some(other_book.id), at(), &[ev]).await;
    tuple(&ctx, &anna, book.id, "editor", b_who.clone(), true).await;
    send(&ctx, &h, &anna, CREATED, share(book.id, &[b]), at()).await;
    let seen = kept(&ctx, &anna, Some(book.id), at(), &[a, b]).await;
    check(&ctx, &anna, &[seen], &[a, b]).await;
    tuple(&ctx, &anna, book.id, "editor", b_who.clone(), false).await;
    send(&ctx, &h, &anna, DELETED, share(book.id, &[]), at()).await;
    check(&ctx, &anna, &[gift, seen], &[a]).await;
    tuple(&ctx, &anna, book.id, "editor", b_who.clone(), true).await;
    send(&ctx, &h, &anna, CREATED, share(book.id, &[b]), at()).await;
    check(&ctx, &anna, &[gift, seen], &[a]).await;
    let hall = add(&ctx, &anna, "Hall").await.unwrap();
    let everyone = SubjectRef::new("core/household", home.uuid()).with_relation("edit");
    tuple(&ctx, &anna, hall.id, "editor", everyone, true).await;
    send(&ctx, &h, &anna, CREATED, share(hall.id, &[b, c]), at()).await;
    let rope = kept(&ctx, &anna, Some(hall.id), at(), &[a, b, c]).await;
    change(&db, home, &ben, LEAVE).await;
    let left = json!({"account": format!("stube:core:account:{b}")});
    send(&ctx, &h, &anna, LEFT, left, at()).await;
    change(&db, home, &ben, JOIN).await;
    let back = kept(&ctx, &anna, Some(hall.id), at(), &[a, b, c]).await;
    check(&ctx, &anna, &[rope], &[a, c]).await;
    check(&ctx, &anna, &[back], &[a, b, c]).await;
    let club = add(&ctx, &anna, "Club").await.unwrap();
    let before = kept(&ctx, &anna, Some(club.id), at(), &[a]).await;
    tuple(&ctx, &anna, club.id, "editor", b_who, true).await;
    send(&ctx, &h, &anna, CREATED, share(club.id, &[b]), at()).await;
    let while_ben = kept(&ctx, &anna, Some(club.id), at(), &[a, b]).await;
    let mut tx = begin(&ctx, &anna).await;
    let sql = "WITH d AS (DELETE FROM core.authz_tuples WHERE object_id=$1 AND relation='owner') UPDATE boxes SET account_id=NULL WHERE id=$1";
    run!(sql, tx.conn(), club.id).unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin(&ctx, &ben).await;
    BOXES.take_over(&ctx, &mut tx, &ben, club.id).await.unwrap();
    tx.commit().await.unwrap();
    let after = kept(&ctx, &ben, Some(club.id), at(), &[b]).await;
    tuple(&ctx, &ben, club.id, "editor", c_who, true).await;
    send(&ctx, &h, &ben, CREATED, share(club.id, &[c]), at()).await;
    check(&ctx, &ben, &[before], &[]).await;
    check(&ctx, &ben, &[while_ben, after], &[b]).await;
    check(&ctx, &eve, &[other_card], &[ev]).await;
}
