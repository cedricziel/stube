//! Postgres tests of the change tables and `PgChanges`.

use sqlx::PgConnection;
use stube_sdk::HouseholdId;

use crate::testing::{household, household_tx, migrated};

async fn insert(conn: &mut PgConnection, household: HouseholdId) -> Result<(), sqlx::Error> {
    sqlx::query(
        "WITH counter AS ( \
           INSERT INTO core.change_counters (household_id, collection, seq) \
           VALUES ($1, 'files/folders', 1) \
           ON CONFLICT (household_id, collection) DO UPDATE \
             SET seq = core.change_counters.seq + 1 \
           RETURNING seq) \
         INSERT INTO core.change_log (household_id, collection, seq, object_id, kind) \
         SELECT $1, 'files/folders', seq, 'files/folder:x', 1 FROM counter",
    )
    .bind(household)
    .execute(conn)
    .await
    .map(drop)
}

async fn counts(conn: &mut PgConnection) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.change_counters), \
                (SELECT count(*) FROM core.change_log)",
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn change_tables_are_household_isolated() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    let mut tx = household_tx(&db, a).await;
    insert(tx.conn(), a).await.unwrap();
    assert_eq!(counts(tx.conn()).await, (1, 1));
    tx.commit().await.unwrap();

    let mut tx = household_tx(&db, b).await;
    assert_eq!(counts(tx.conn()).await, (0, 0));
    // Writing into another household is refused by the policies' check.
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    // A connection bound to no household and not in instance scope.
    let mut conn = db.db().pool().acquire().await.unwrap();
    assert_eq!(counts(&mut conn).await, (0, 0));
    assert!(insert(&mut conn, a).await.is_err());
}

#[tokio::test]
async fn instance_scope_can_prune_change_log() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    for h in [a, b] {
        let mut tx = household_tx(&db, h).await;
        insert(tx.conn(), h).await.unwrap();
        tx.commit().await.unwrap();
    }

    let mut tx = db.db().instance_tx().await.unwrap();
    assert_eq!(counts(tx.conn()).await, (2, 2));
    // Instance scope reads and deletes, but never writes entries.
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    for (table, sql) in [
        ("change_log", "DELETE FROM core.change_log"),
        ("change_counters", "DELETE FROM core.change_counters"),
    ] {
        let deleted = sqlx::query(sql)
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(deleted, 2, "{table}");
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn rls_startup_check_passes_on_change_tables() {
    let db = migrated().await;

    stube_db::invariants::check_schema(db.db()).await.unwrap();
}

mod service {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    use stube_db::testing::TestDb;
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{
        BoxFuture, ChangeFilter, ChangeKind, ChangeSet, Changes, CoreProblem, GlobalId, Principal,
        Problem, SyncState,
    };

    use super::super::{AclEpoch, PgChanges};
    use crate::testing::{household, household_tx, migrated, sealer, user};

    const FOLDERS: &str = "files/folder:0190a3d8-0000-7000-8000-000000000001";

    /// An epoch the test sets.
    #[derive(Default)]
    pub(super) struct SetEpoch(pub(super) AtomicU64);

    impl AclEpoch for SetEpoch {
        fn acl_epoch<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, Problem>> {
            Box::pin(async { Ok(self.0.load(Ordering::SeqCst)) })
        }
    }

    /// Lets the caller see every object.
    pub(super) struct Everything;

    impl ChangeFilter for Everything {
        fn visible<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
            Box::pin(async { Ok(ids.to_vec()) })
        }

        fn was_visible<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
            Box::pin(async { Ok(ids.to_vec()) })
        }
    }

    pub(super) fn id() -> GlobalId {
        GlobalId::from_parts("files", "file", uuid::Uuid::now_v7()).unwrap()
    }

    /// A household's change log, with one member.
    pub(super) struct Log {
        pub(super) db: TestDb,
        pub(super) changes: PgChanges,
        pub(super) epoch: Arc<SetEpoch>,
        pub(super) alice: Principal,
    }

    impl Log {
        pub(super) async fn new() -> Self {
            let db = migrated().await;
            let home = household(&db, "home").await;
            let epoch = Arc::new(SetEpoch::default());
            Self {
                changes: PgChanges::new(sealer(), epoch.clone()),
                epoch,
                alice: user("alice", &[]).with_household_id(home),
                db,
            }
        }

        pub(super) async fn tx(&self) -> HouseholdTx {
            household_tx(&self.db, self.alice.household_id().unwrap()).await
        }

        /// Records `changes` in a transaction of their own.
        pub(super) async fn record(&self, changes: &[(GlobalId, ChangeKind)]) {
            let mut tx = self.tx().await;
            self.changes
                .record(&mut tx, FOLDERS, changes)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        pub(super) async fn state(&self) -> SyncState {
            let mut tx = self.tx().await;
            self.changes
                .state(&mut tx, &self.alice, FOLDERS)
                .await
                .unwrap()
        }

        pub(super) async fn since_with(
            &self,
            state: &SyncState,
            max: u32,
            filter: &dyn ChangeFilter,
        ) -> Result<ChangeSet, Problem> {
            let mut tx = self.tx().await;
            self.changes
                .since(&mut tx, &self.alice, FOLDERS, state, max, filter)
                .await
        }

        pub(super) async fn since(
            &self,
            state: &SyncState,
            max: u32,
        ) -> Result<ChangeSet, Problem> {
            self.since_with(state, max, &Everything).await
        }

        /// `since` as `principal` on `collection`.
        pub(super) async fn since_as(
            &self,
            principal: &Principal,
            collection: &str,
            state: &SyncState,
        ) -> Result<ChangeSet, Problem> {
            let mut tx = self.tx().await;
            self.changes
                .since(&mut tx, principal, collection, state, 500, &Everything)
                .await
        }
    }

    pub(super) fn assert_gone(result: Result<ChangeSet, Problem>) {
        let problem = result.unwrap_err();
        assert_eq!(
            problem.type_uri(),
            CoreProblem::CannotCalculateChanges.type_uri()
        );
        assert_eq!(problem.status(), http::StatusCode::GONE);
    }

    fn ids(set: &ChangeSet) -> (Vec<GlobalId>, Vec<GlobalId>, Vec<GlobalId>) {
        (
            set.created.clone(),
            set.updated.clone(),
            set.destroyed.clone(),
        )
    }

    #[tokio::test]
    async fn incremental_sync_reports_each_kind_and_new_state_is_current() {
        let log = Log::new().await;
        let (old, gone) = (id(), id());
        log.record(&[
            (old.clone(), ChangeKind::Created),
            (gone.clone(), ChangeKind::Created),
        ])
        .await;
        let state = log.state().await;
        let new = id();
        log.record(&[(new.clone(), ChangeKind::Created)]).await;
        log.record(&[
            (old.clone(), ChangeKind::Updated),
            (gone.clone(), ChangeKind::Destroyed),
        ])
        .await;

        let set = log.since(&state, 500).await.unwrap();

        assert_eq!(ids(&set), (vec![new], vec![old], vec![gone]));
        assert!(!set.has_more);
        let after = log.since(&set.new_state, 500).await.unwrap();
        assert_eq!(ids(&after), (vec![], vec![], vec![]));
    }

    #[tokio::test]
    async fn created_then_updated_reports_created_only() {
        let log = Log::new().await;
        let state = log.state().await;
        let object = id();
        log.record(&[(object.clone(), ChangeKind::Created)]).await;
        log.record(&[(object.clone(), ChangeKind::Updated)]).await;

        let set = log.since(&state, 500).await.unwrap();

        assert_eq!(ids(&set), (vec![object], vec![], vec![]));
    }

    #[tokio::test]
    async fn created_then_destroyed_reports_neither() {
        let log = Log::new().await;
        let state = log.state().await;
        let object = id();
        log.record(&[(object.clone(), ChangeKind::Created)]).await;
        // Within one transaction too.
        let brief = id();
        log.record(&[
            (object.clone(), ChangeKind::Destroyed),
            (brief.clone(), ChangeKind::Created),
            (brief, ChangeKind::Destroyed),
        ])
        .await;

        let set = log.since(&state, 500).await.unwrap();

        assert_eq!(ids(&set), (vec![], vec![], vec![]));
        assert!(!set.has_more);
    }

    #[tokio::test]
    async fn concurrent_transaction_committing_late_is_not_skipped() {
        let log = Arc::new(Log::new().await);
        let state = log.state().await;
        let (first, second) = (id(), id());
        let mut t1 = log.tx().await;
        log.changes
            .record(&mut t1, FOLDERS, &[(first.clone(), ChangeKind::Created)])
            .await
            .unwrap();
        // T2 changes the collection meanwhile; it cannot commit before T1.
        let t2 = tokio::spawn({
            let log = Arc::clone(&log);
            let second = second.clone();
            async move { log.record(&[(second, ChangeKind::Created)]).await }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!t2.is_finished());

        // A client syncs while both are open.
        let synced = log.since(&state, 500).await.unwrap();
        assert_eq!(ids(&synced), (vec![], vec![], vec![]));
        t1.commit().await.unwrap();
        t2.await.unwrap();

        let set = log.since(&synced.new_state, 500).await.unwrap();
        assert_eq!(ids(&set), (vec![first, second], vec![], vec![]));
    }

    #[tokio::test]
    async fn truncates_on_transaction_boundary_with_has_more() {
        let log = Log::new().await;
        let state = log.state().await;
        let groups: Vec<Vec<GlobalId>> = (0..3).map(|_| vec![id(), id()]).collect();
        for group in &groups {
            let changes: Vec<_> = group
                .iter()
                .map(|g| (g.clone(), ChangeKind::Created))
                .collect();
            log.record(&changes).await;
        }

        // Five fit two groups of two, not three.
        let first = log.since(&state, 5).await.unwrap();
        assert!(first.has_more);
        assert_eq!(first.created, [&groups[0][..], &groups[1][..]].concat());

        let rest = log.since(&first.new_state, 5).await.unwrap();
        assert!(!rest.has_more);
        assert_eq!(rest.created, groups[2]);
    }

    #[tokio::test]
    async fn single_transaction_larger_than_max_is_410() {
        let log = Log::new().await;
        let state = log.state().await;
        log.record(&[(id(), ChangeKind::Created), (id(), ChangeKind::Created)])
            .await;

        assert_gone(log.since(&state, 1).await);
        assert_eq!(log.since(&state, 2).await.unwrap().created.len(), 2);
    }

    #[tokio::test]
    async fn max_changes_zero_is_validation_400() {
        let log = Log::new().await;
        let state = log.state().await;

        let problem = log.since(&state, 0).await.unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(problem.status(), http::StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn state_older_than_retention_is_410() {
        let log = Log::new().await;
        let old = log.state().await;
        log.record(&[(id(), ChangeKind::Created)]).await;
        let current = log.state().await;
        log.record(&[(id(), ChangeKind::Created)]).await;
        let latest = log.state().await;
        // The first transaction's entries were pruned.
        let mut tx = log.db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.change_log WHERE seq = 1")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_gone(log.since(&old, 500).await);
        assert_eq!(log.since(&current, 500).await.unwrap().created.len(), 1);
        // Everything pruned: a current state stays valid, an older one does not.
        let mut tx = log.db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.change_log")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_gone(log.since(&current, 500).await);
        assert_eq!(log.since(&latest, 500).await.unwrap().created, []);
    }

    #[tokio::test]
    async fn gap_left_by_pruning_is_410() {
        let log = Log::new().await;
        let state = log.state().await;
        for _ in 0..3 {
            log.record(&[(id(), ChangeKind::Created)]).await;
        }
        // A prune removed the middle transaction only.
        let mut tx = log.db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.change_log WHERE seq = 2")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_gone(log.since(&state, 500).await);
    }

    #[tokio::test]
    async fn epoch_mismatch_is_410_cannot_calculate_changes() {
        let log = Log::new().await;
        let state = log.state().await;
        log.epoch.0.store(1, Ordering::SeqCst);

        assert_gone(log.since(&state, 500).await);
        // A state from the new epoch works.
        log.since(&log.state().await, 500).await.unwrap();
    }

    #[tokio::test]
    async fn unknown_state_is_410() {
        let log = Log::new().await;

        assert_gone(log.since(&SyncState::new("not a state"), 500).await);
    }

    #[tokio::test]
    async fn edited_state_with_current_epoch_and_older_seq_is_410() {
        let log = Log::new().await;
        for _ in 0..2 {
            log.record(&[(id(), ChangeKind::Created)]).await;
        }
        let state = log.state().await;
        assert_eq!(log.since(&state, 500).await.unwrap().created, []);

        // What an edit would produce if the state were readable: the current epoch, seq 0.
        let forged = SyncState::new(URL_SAFE_NO_PAD.encode(br#"{"v":1,"e":0,"s":0}"#));
        assert_gone(log.since(&forged, 500).await);
        // Any changed byte of the sealed state.
        let mut bytes = URL_SAFE_NO_PAD.decode(state.as_str()).unwrap();
        for i in [0, bytes.len() / 2, bytes.len() - 1] {
            bytes[i] ^= 1;
            let edited = SyncState::new(URL_SAFE_NO_PAD.encode(&bytes));
            assert_gone(log.since(&edited, 500).await);
            bytes[i] ^= 1;
        }
    }

    #[tokio::test]
    async fn state_from_other_account_is_410() {
        let log = Log::new().await;
        let state = log.state().await;
        let bob = user("bob", &[]).with_household_id(log.alice.household_id().unwrap());

        assert_gone(log.since_as(&bob, FOLDERS, &state).await);
        log.since_as(&log.alice, FOLDERS, &state).await.unwrap();
    }

    #[tokio::test]
    async fn state_from_other_collection_is_410() {
        let log = Log::new().await;
        let state = log.state().await;

        assert_gone(log.since_as(&log.alice, "files/folder:other", &state).await);
    }

    #[tokio::test]
    async fn state_does_not_expose_epoch_or_seq_in_plaintext() {
        let log = Log::new().await;
        log.epoch.0.store(7, Ordering::SeqCst);
        for _ in 0..3 {
            log.record(&[(id(), ChangeKind::Created)]).await;
        }
        let state = log.state().await;

        let bytes = URL_SAFE_NO_PAD.decode(state.as_str()).unwrap();
        let plaintext = br#"{"v":1,"e":7,"s":3}"#;
        assert!(!bytes.windows(plaintext.len()).any(|w| w == plaintext));
        assert!(!bytes.windows(4).any(|w| w == br#""e":"#));
        assert_eq!(stube_sdk::SyncPosition::decode(&bytes), None);
        // Nothing to read in the first bytes either: two states for the same
        // position differ, the nonce is random.
        assert_ne!(log.state().await, state);
    }
}

#[tokio::test]
async fn change_log_entries_older_than_30_days_are_pruned() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    for h in [a, b] {
        let mut tx = household_tx(&db, h).await;
        for _ in 0..3 {
            insert(tx.conn(), h).await.unwrap();
        }
        // Two of each household's three transactions are past the window.
        sqlx::query(
            "UPDATE core.change_log SET committed_at = now() - interval '30 days 1 second' \
             WHERE seq <= 2",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    assert_eq!(super::prune_changes(db.db()).await.unwrap(), 4);

    let mut tx = db.db().instance_tx().await.unwrap();
    let left: Vec<i64> = sqlx::query_scalar("SELECT seq FROM core.change_log")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    // The counters stay, so new transactions keep counting on.
    assert_eq!((left, counts(tx.conn()).await.0), (vec![3, 3], 2));
}
