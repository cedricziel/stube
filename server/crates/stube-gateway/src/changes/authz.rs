//! `/changes` against the authorization engine: the permission epoch from
//! `Authz::acl_epoch` and the production `AuthzChangeFilter` (group 19).

use std::sync::Arc;

use stube_authz::engine::Engine;
use stube_db::testing::TestDb;
use stube_sdk::authz::{
    AuthzTypeDef, ObjectRef, SubjectRef, SubjectType as S, TupleKey, TupleWrite,
};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{
    AuthzChangeFilter, ChangeKind, ChangeSet, Changes, CoreProblem, GlobalId, HouseholdId,
    Principal, Problem, Role, SyncState,
};

use super::{AuthzEpoch, PgChanges, ZeroEpoch};
use crate::testing::{household, household_tx, sealer, user};

const FOLDERS: &str = "files/folders";

/// Files' folder type: viewers and editors see a folder, members see nothing they were
/// not given.
fn engine() -> Arc<Engine> {
    let folder = AuthzTypeDef::new("folder")
        .relation("owner", [S::ACCOUNT])
        .relation("viewer", S::SHAREES_AND_LINK)
        .permission("view", ["viewer", "owner"])
        .permission("share", ["owner", "household:manage"])
        .visibility("view")
        .share_role("viewer", "view");
    let core = stube_authz::builtins::builtins();
    let schema =
        stube_authz::schema::compile(core.iter().map(|d| (stube_sdk::CORE_ID, d)).chain([
            ("files", &folder),
            ("tables", &stube_sdk::records::collection_type()),
            ("tables", &stube_sdk::records::record_type("tables")),
        ]))
        .unwrap();
    Arc::new(Engine::new(Arc::new(schema)))
}

/// A household with an admin, bob and carol, its authorization engine and a change log
/// whose epoch comes from `epoch`.
struct Household {
    db: TestDb,
    home: HouseholdId,
    engine: Arc<Engine>,
    changes: PgChanges,
    admin: Principal,
    bob: Principal,
    carol: Principal,
}

impl Household {
    async fn new(authz_epoch: bool) -> Self {
        let db = TestDb::new().await.unwrap();
        stube_db::migrate::migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_authz::migrations(),
                stube_jobs::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let home = household(&db, "home").await;
        let engine = engine();
        let changes = if authz_epoch {
            PgChanges::new(sealer(), Arc::new(AuthzEpoch::new(engine.clone())))
        } else {
            PgChanges::new(sealer(), Arc::new(ZeroEpoch))
        };
        let member = |jti: &str, role| {
            user(jti, &[])
                .with_household_id(home)
                .with_membership_role(role)
        };
        Self {
            admin: member("admin", Role::Admin),
            bob: member("bob", Role::Member),
            carol: member("carol", Role::Member),
            db,
            home,
            engine,
            changes,
        }
    }

    async fn tx(&self) -> HouseholdTx {
        household_tx(&self.db, self.home).await
    }

    /// Gives `to` the viewer role on `folder`.
    async fn share(&self, folder: &GlobalId, to: &Principal) {
        let mut tx = self.tx().await;
        let viewer = TupleKey::new(
            ObjectRef::from(folder),
            "viewer",
            SubjectRef::new("core/account", to.account_id().unwrap().uuid()),
        );
        self.engine
            .write(&mut tx, &self.admin, &[TupleWrite::permanent(viewer)], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn record(&self, changes: &[(GlobalId, ChangeKind)]) {
        let mut tx = self.tx().await;
        self.changes
            .record(&mut tx, FOLDERS, changes)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn state(&self, p: &Principal) -> SyncState {
        let mut tx = self.tx().await;
        self.changes.state(&mut tx, p, FOLDERS).await.unwrap()
    }

    async fn since(&self, p: &Principal, state: &SyncState) -> Result<ChangeSet, Problem> {
        let mut tx = self.tx().await;
        let filter = AuthzChangeFilter::new(&*self.engine);
        self.changes
            .since(&mut tx, p, FOLDERS, state, 500, &filter)
            .await
    }
}

fn folder() -> GlobalId {
    GlobalId::from_parts("files", "folder", uuid::Uuid::now_v7()).unwrap()
}

#[tokio::test]
async fn sharing_an_object_invalidates_state_with_410() {
    let home = Household::new(true).await;
    let state = home.state(&home.bob).await;
    home.since(&home.bob, &state).await.unwrap();

    // A folder bob never saw in the log becomes visible to him.
    home.share(&folder(), &home.bob).await;

    let problem = home.since(&home.bob, &state).await.unwrap_err();
    assert_eq!(
        problem.type_uri(),
        CoreProblem::CannotCalculateChanges.type_uri()
    );
    // After the full resync, a fresh state works.
    let fresh = home.state(&home.bob).await;
    home.since(&home.bob, &fresh).await.unwrap();
}

#[tokio::test]
async fn changes_omit_ids_of_objects_the_member_cannot_view() {
    let home = Household::new(true).await;
    let (shared, private) = (folder(), folder());
    home.share(&shared, &home.bob).await;
    let state = home.state(&home.bob).await;

    home.record(&[
        (shared.clone(), ChangeKind::Created),
        (private.clone(), ChangeKind::Created),
    ])
    .await;
    home.record(&[(private, ChangeKind::Updated)]).await;

    let set = home.since(&home.bob, &state).await.unwrap();
    assert_eq!((set.created, set.updated), (vec![shared], vec![]));
}

#[tokio::test]
async fn changes_report_destroyed_id_only_to_former_viewers() {
    // `remove_object` moves the epoch, which resets every state of the household; the
    // epoch is held still here so the filter's answer for destroyed ids shows.
    let home = Household::new(false).await;
    let gone = folder();
    home.share(&gone, &home.bob).await;
    home.record(&[(gone.clone(), ChangeKind::Created)]).await;
    let (bob, carol) = (home.state(&home.bob).await, home.state(&home.carol).await);

    let mut tx = home.tx().await;
    home.engine
        .remove_object(&mut tx, &home.admin, &ObjectRef::from(&gone))
        .await
        .unwrap();
    home.changes
        .record(&mut tx, FOLDERS, &[(gone.clone(), ChangeKind::Destroyed)])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(home.since(&home.bob, &bob).await.unwrap().destroyed, [gone]);
    assert_eq!(
        home.since(&home.carol, &carol).await.unwrap().destroyed,
        Vec::<GlobalId>::new()
    );
}

#[tokio::test]
async fn removing_an_object_resets_states_with_410() {
    let home = Household::new(true).await;
    let gone = folder();
    home.share(&gone, &home.bob).await;
    home.record(&[(gone.clone(), ChangeKind::Created)]).await;
    let state = home.state(&home.bob).await;

    let mut tx = home.tx().await;
    home.engine
        .remove_object(&mut tx, &home.admin, &ObjectRef::from(&gone))
        .await
        .unwrap();
    home.changes
        .record(&mut tx, FOLDERS, &[(gone, ChangeKind::Destroyed)])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The delete moved the epoch: bob resyncs instead of reading a delta.
    let problem = home.since(&home.bob, &state).await.unwrap_err();
    assert_eq!(
        problem.type_uri(),
        CoreProblem::CannotCalculateChanges.type_uri()
    );
    let fresh = home.state(&home.bob).await;
    assert_eq!(home.since(&home.bob, &fresh).await.unwrap().destroyed, []);
}

mod records;
