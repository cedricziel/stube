//! A component reaches only what the calling member may, and only as its action declares.
#![expect(clippy::panic, clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::Arc;

use stube_authz::engine::Engine;
use stube_db::records::RecordStore;
use stube_db::testing::TestDb;
use stube_gateway::{PgChanges, SealedCursors, ZeroEpoch};
use stube_jobs::events::ModuleEvents;
use stube_sdk::records::{Records, Role, collection_type, record_type};
use stube_sdk::{HouseholdId, Id, Jti, Principal, PrincipalKind, Scopes};
use stube_wasm::{CallError, Caller, Host, Limits, Loaded, Output, Rights};

const COMPONENT: &[u8] = include_bytes!("components/contract-1.63.wasm");

/// Two households: Ada and Bo live in the first, Cy in the second.
struct Home {
    _db: TestDb,
    module: Loaded,
    records: Arc<dyn Records>,
    /// The storage of another module.
    other: Arc<dyn Records>,
    ada: Principal,
    bo: Principal,
    cy: Principal,
}

impl Home {
    async fn new() -> Self {
        Self::within(Limits::default()).await
    }

    async fn within(limits: Limits) -> Self {
        let db = TestDb::new().await.unwrap();
        stube_db::migrate::migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_authz::migrations(),
                stube_jobs::migrations(),
                stube_gateway::migrations(),
            ],
        )
        .await
        .unwrap();
        let (collection, inventory, tables) = (
            collection_type(),
            record_type("inventory"),
            record_type("tables"),
        );
        let core = stube_authz::builtins::builtins();
        let schema =
            stube_authz::schema::compile(core.iter().map(|ty| (stube_sdk::CORE_ID, ty)).chain([
                ("inventory", &collection),
                ("inventory", &inventory),
                ("tables", &collection),
                ("tables", &tables),
            ]))
            .unwrap();
        let engine = Arc::new(Engine::new(Arc::new(schema)));
        let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
        let sealer = Arc::new(stube_db::sealer::PgSealer::new(ring));
        let store = |module| -> Arc<dyn Records> {
            Arc::new(
                RecordStore::new(
                    db.db().clone(),
                    module,
                    engine.clone(),
                    Arc::new(PgChanges::new(sealer.clone(), Arc::new(ZeroEpoch))),
                    Arc::new(ModuleEvents::records()),
                    Arc::new(SealedCursors::new(sealer.clone())),
                )
                .unwrap(),
            )
        };
        let households = stube_db::households::Households::new(db.db().clone());
        let first = households.create("first").await.unwrap().id;
        let second = households.create("second").await.unwrap().id;
        Self {
            module: Host::new(limits).unwrap().load(COMPONENT).unwrap(),
            records: store("inventory"),
            other: store("tables"),
            ada: member(&db, first, "ada").await,
            bo: member(&db, first, "bo").await,
            cy: member(&db, second, "cy").await,
            _db: db,
        }
    }

    async fn call(
        &self,
        actor: &Principal,
        rights: Rights,
        action: &str,
        arguments: &str,
    ) -> Result<Output, CallError> {
        let caller = Caller {
            records: self.records.clone(),
            actor: actor.clone(),
            rights,
        };
        self.module.call(caller, action, arguments).await
    }

    async fn ok(&self, actor: &Principal, rights: Rights, action: &str, arguments: &str) -> String {
        let answer = self.call(actor, rights, action, arguments).await;
        answer.unwrap().result
    }

    async fn refused(
        &self,
        actor: &Principal,
        rights: Rights,
        action: &str,
        arguments: &str,
    ) -> u16 {
        match self.call(actor, rights, action, arguments).await {
            Err(CallError::Refused { status, .. }) => status,
            answer => panic!("{action} was not refused: {answer:?}"),
        }
    }
}

async fn member(db: &TestDb, household: HouseholdId, name: &str) -> Principal {
    let account = Id::new();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id,kind,username,display_name,instance_admin,created_at)
         VALUES ($1,'person',$2,'Person',false,now())",
    )
    .bind(account)
    .bind(name)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,'member',now())",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Principal::mint(PrincipalKind::User, Jti::new(name), Scopes::default())
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(stube_sdk::Role::Member)
}

#[tokio::test]
async fn component_acts_as_the_caller() {
    let home = Home::new().await;
    let id = home.ok(&home.ada, Rights::Write, "create", "Pantry").await;
    let made = home.call(&home.ada, Rights::Write, "insert", &id).await;
    let made = made.unwrap();
    assert_eq!(
        made.seen.0.into_iter().collect::<Vec<_>>(),
        [(id.parse().unwrap(), Role::Owner)],
        "the host knows whose data the answer may hold"
    );
    assert_eq!(home.ok(&home.ada, Rights::Read, "rows", &id).await, "1");
    // The storage names Ada as the owner, and holds the row the component wrote.
    let uuid = id.parse().unwrap();
    assert_eq!(
        home.records.open(&home.ada, uuid).await.unwrap().role,
        Role::Owner
    );
    let row = home
        .records
        .get(&home.ada, uuid, made.result.parse().unwrap())
        .await
        .unwrap();
    assert_eq!(row.cells.len(), 1);

    let patched = format!("{id} {}", made.result);
    assert_eq!(home.ok(&home.ada, Rights::Read, "row", &patched).await, "1");
    assert_eq!(
        home.ok(&home.ada, Rights::Write, "patch", &patched).await,
        "2"
    );
    assert_eq!(home.ok(&home.ada, Rights::Read, "rows", &id).await, "0");
    let size = home.ok(&home.ada, Rights::Read, "export", &id).await;
    assert!(size.parse::<usize>().unwrap() > 0);
}

#[tokio::test]
async fn ungranted_and_foreign_collections_are_not_found() {
    let home = Home::new().await;
    let id = home.ok(&home.ada, Rights::Write, "create", "Pantry").await;
    let unknown = uuid::Uuid::now_v7().to_string();
    for (who, id) in [
        (&home.bo, id.as_str()),
        (&home.cy, &id),
        (&home.ada, &unknown),
        (&home.ada, "no ID"),
    ] {
        assert_eq!(home.refused(who, Rights::Delete, "titles", id).await, 404);
        assert_eq!(home.refused(who, Rights::Delete, "insert", id).await, 404);
    }
    assert_eq!(home.ok(&home.bo, Rights::Read, "discover", "").await, "0");

    // With a grant to read, Bo reads and still cannot write.
    let bo = format!("{id} {}", home.bo.account_id().unwrap());
    home.ok(&home.ada, Rights::Write, "share", &bo).await;
    let seen = home.call(&home.bo, Rights::Read, "titles", &id).await;
    let seen = seen.unwrap();
    assert!(seen.result.starts_with("Pantry"), "{}", seen.result);
    assert_eq!(seen.seen.0.values().collect::<Vec<_>>(), [&Role::Reader]);
    let found = home.call(&home.bo, Rights::Read, "discover", "").await;
    assert_eq!(
        found.unwrap().seen,
        seen.seen,
        "a listed collection counts as read"
    );
    assert_eq!(
        home.refused(&home.bo, Rights::Delete, "insert", &id).await,
        403
    );
}

#[tokio::test]
async fn another_modules_collection_is_not_found() {
    let home = Home::new().await;
    let table = home
        .other
        .create(&home.ada, None, "Budget")
        .await
        .unwrap()
        .id
        .to_string();
    assert_eq!(
        home.refused(&home.ada, Rights::Read, "titles", &table)
            .await,
        404
    );
    assert_eq!(home.ok(&home.ada, Rights::Read, "discover", "").await, "0");
}

#[tokio::test]
async fn read_only_action_cannot_write() {
    let home = Home::new().await;
    assert_eq!(
        home.refused(&home.ada, Rights::Read, "create", "Pantry")
            .await,
        403
    );
    assert_eq!(home.records.list(&home.ada).await.unwrap(), []);

    let id = home.ok(&home.ada, Rights::Write, "create", "Pantry").await;
    let row = home.ok(&home.ada, Rights::Write, "insert", &id).await;
    let bo = home.bo.account_id().unwrap();
    for (action, arguments) in [
        ("insert", id.clone()),
        ("patch", format!("{id} {row}")),
        ("delete", format!("{id} {row}")),
        ("share", format!("{id} {bo}")),
    ] {
        assert_eq!(
            home.refused(&home.ada, Rights::Read, action, &arguments)
                .await,
            403,
            "{action}"
        );
    }
    assert_eq!(home.ok(&home.ada, Rights::Read, "rows", &id).await, "1");
}

#[tokio::test]
async fn refusal_after_a_change_says_so() {
    let home = Home::new().await;
    let id = home.ok(&home.ada, Rights::Write, "create", "Pantry").await;
    let first = home.ok(&home.ada, Rights::Write, "insert", &id).await;
    let second = home.ok(&home.ada, Rights::Write, "insert", &id).await;
    let bo = home.bo.account_id().unwrap();
    for (does, was) in [
        ("create Cellar".to_owned(), true),
        (format!("insert {id}"), true),
        (format!("patch {id} {first}"), true),
        (format!("delete {id} {second}"), true),
        (format!("share {id} {bo}"), true),
        (format!("unshare {id} {bo}"), true),
        (format!("rename {id}"), true),
        // This row is gone, so nothing is deleted.
        (format!("delete {id} {second}"), false),
        (format!("rows {id}"), false),
    ] {
        let answer = home.call(&home.ada, Rights::Delete, "then_refuse", &does);
        match answer.await {
            Err(CallError::Refused {
                status: 404,
                changed,
                ..
            }) => assert_eq!(changed, was, "{does}"),
            answer => panic!("{does}: {answer:?}"),
        }
    }
}

#[tokio::test]
async fn undeclared_deletion_is_refused() {
    let home = Home::new().await;
    let id = home.ok(&home.ada, Rights::Write, "create", "Pantry").await;
    let row = home.ok(&home.ada, Rights::Write, "insert", &id).await;
    let row = format!("{id} {row}");
    let bo = format!("{id} {}", home.bo.account_id().unwrap());
    assert_eq!(home.ok(&home.ada, Rights::Write, "share", &bo).await, "1");

    for (action, arguments) in [("delete", &row), ("unshare", &bo)] {
        assert_eq!(
            home.refused(&home.ada, Rights::Write, action, arguments)
                .await,
            403,
            "{action}"
        );
    }
    assert_eq!(home.ok(&home.bo, Rights::Read, "rows", &id).await, "1");

    assert_eq!(
        home.ok(&home.ada, Rights::Delete, "delete", &row).await,
        "2"
    );
    assert_eq!(
        home.ok(&home.ada, Rights::Delete, "unshare", &bo).await,
        "0"
    );
    assert_eq!(
        home.refused(&home.bo, Rights::Read, "titles", &id).await,
        404
    );
}

#[tokio::test]
async fn exports_wait_for_their_turn() {
    let home = Home::within(Limits {
        exports: 1,
        time: std::time::Duration::from_secs(2),
        ..Limits::default()
    })
    .await;
    let id = home.ok(&home.ada, Rights::Write, "create", "Pantry").await;
    let keep = home.call(&home.ada, Rights::Read, "keep_export", &id);
    let second = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        // Other work does not wait for the export.
        assert_eq!(home.ok(&home.ada, Rights::Read, "rows", &id).await, "0");
        home.ok(&home.ada, Rights::Read, "export", &id).await
    };
    let start = std::time::Instant::now();
    let (keep, _) = tokio::join!(keep, second);
    assert!(matches!(keep, Err(CallError::TimedOut)));
    assert!(start.elapsed() >= std::time::Duration::from_secs(2));
}
