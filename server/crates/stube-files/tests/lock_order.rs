//! Folders before the files in them ("Lock order" in `src/tree.rs`), also when one write
//! changes a whole folder.
//!
//! Each test plays a write that holds the folder and then wants a file in it, whose ID is
//! older than the folder's. PostgreSQL would end one of the two with SQLSTATE 40P01 if the
//! other write already had the file.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "failed fixture setup fails the test"
)]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{
    FakeJobs, FixedSettings, Storage, app, begin, call, context_with_services, home, household,
    linked_file, linked_folder, member, migrated,
};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_files::purge::{self, PurgeRequest};
use stube_files::subtree::{self, SyncRequest};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use uuid::Uuid;

struct World {
    db: TestDb,
    ctx: ModuleCtx,
    household: HouseholdId,
    alice: Principal,
    space: Uuid,
    /// In the home folder.
    trip: Uuid,
    /// In `trip`.
    days: Uuid,
    /// In `days`, and older than it.
    note: Uuid,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "A").await;
        let alice = member(db.db(), household, "member").await;
        let ctx = context_with_services(
            db.db(),
            Storage::unlimited(db.db()).handle(),
            serde_json::Value::Null,
            Arc::new(FixedSettings::default()),
            Arc::new(FakeJobs::default()),
        );
        let (space, root) = home(&ctx, &alice).await;
        let mut tx = begin(db.db(), household).await;
        let note = linked_file(&mut tx, &alice, space, root, "note.md").await;
        let trip = linked_folder(&mut tx, &alice, space, root, "Trip").await;
        let days = linked_folder(&mut tx, &alice, space, trip, "Days").await;
        sqlx::query("UPDATE m_files.nodes SET parent_id = $2 WHERE id = $1")
            .bind(note)
            .bind(days)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert!(note < days);
        Self {
            db,
            ctx,
            household,
            alice,
            space,
            trip,
            days,
            note,
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, "files.test")
    }

    async fn begin(&self) -> HouseholdTx {
        begin(self.db.db(), self.household).await
    }

    async fn send(&self, method: Method, path: &str, body: Option<&str>) -> StatusCode {
        let app = app(&self.db, self.ctx.clone(), self.alice.clone(), "test");
        let path = format!("/api/files/v1/{path}");
        call(app, method, &path, "test", None, body).await.0
    }

    /// Puts `ids` in the trash, one after the other, 60 days ago.
    async fn trash(&self, ids: &[Uuid]) {
        for id in ids {
            let status = self
                .send(Method::DELETE, &format!("nodes/{id}"), None)
                .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        let mut tx = self.begin().await;
        sqlx::query(
            "UPDATE m_files.nodes SET trashed_at = now() - interval '60 days' \
             WHERE trashed_at IS NOT NULL",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Runs `write` while another one holds `days` and, once `write` waits, takes `note`.
    /// Both must get what they want.
    async fn beside<T>(&self, write: impl Future<Output = T>) -> T {
        let mut other = self.begin().await;
        lock(&mut other, self.days).await.unwrap();
        let other = async {
            until(&mut other, WAITS_FOR_ME).await;
            lock(&mut other, self.note).await.unwrap();
            other.commit().await.unwrap();
        };
        both(write, other).await
    }

    async fn left(&self) -> i64 {
        let mut tx = self.begin().await;
        sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE id = ANY($1)")
            .bind([self.trip, self.days, self.note])
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

const WAITS_FOR_ME: &str = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
    WHERE datname = current_database() AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))";
/// Another transaction has its ID.
const ONE_MORE_WRITES: &str = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
    WHERE datname = current_database() AND pid <> pg_backend_pid() AND backend_xid IS NOT NULL)";

async fn lock(tx: &mut HouseholdTx, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT FROM m_files.nodes WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(tx.conn())
        .await
        .map(drop)
}

/// Returns once `state` is true.
async fn until(tx: &mut HouseholdTx, state: &'static str) {
    loop {
        sqlx::query("SELECT pg_stat_clear_snapshot()")
            .execute(tx.conn())
            .await
            .unwrap();
        let reached: bool = sqlx::query_scalar(state)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        if reached {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn both<T>(write: impl Future<Output = T>, other: impl Future<Output = ()>) -> T {
    let met = async { tokio::join!(write, other).0 };
    tokio::time::timeout(Duration::from_secs(30), met)
        .await
        .expect("the two writes meet and end")
}

#[tokio::test]
async fn the_job_after_a_restore_takes_folders_first() {
    let world = World::new().await;
    // The job starts to lock once every older transaction has ended, so the other write has
    // to begin after the job.
    let mut older = world.begin().await;
    lock(&mut older, world.trip).await.unwrap();
    let request = SyncRequest::folder(world.trip);
    let scope = world.scope();
    let job = subtree::step(&world.ctx, &scope, &request, 500);
    let other = async {
        until(&mut older, ONE_MORE_WRITES).await;
        let mut other = world.begin().await;
        lock(&mut other, world.days).await.unwrap();
        older.commit().await.unwrap();
        until(&mut other, WAITS_FOR_ME).await;
        lock(&mut other, world.note).await.unwrap();
        other.commit().await.unwrap();
    };

    assert_eq!(both(job, other).await.unwrap(), None);
}

#[tokio::test]
async fn deleting_a_folder_for_good_takes_folders_first() {
    let world = World::new().await;
    // The note was in the trash before its folder, so it is also marked by itself.
    world.trash(&[world.note, world.trip]).await;

    let deleted = purge::delete_permanently(&world.ctx, &world.alice, world.trip);

    assert!(world.beside(deleted).await.unwrap().is_none());
    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn a_step_of_the_delete_job_takes_folders_first() {
    let world = World::new().await;
    world.trash(&[world.trip]).await;
    let scope = world.scope();
    assert_eq!(purge::expire(&world.ctx, &scope).await.unwrap(), 1);

    let request = PurgeRequest::default();
    let step = purge::purge_step(&world.ctx, &scope, &request);

    assert!(world.beside(step).await.unwrap());
    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn emptying_the_trash_takes_folders_first() {
    let world = World::new().await;
    world.trash(&[world.note, world.days]).await;

    let emptied = purge::empty(&world.ctx, &world.alice, world.space);

    world.beside(emptied).await.unwrap();
}

#[tokio::test]
async fn the_end_of_the_retention_takes_folders_first() {
    let world = World::new().await;
    world.trash(&[world.note, world.days]).await;

    let scope = world.scope();
    let expired = purge::expire(&world.ctx, &scope);

    assert_eq!(world.beside(expired).await.unwrap(), 2);
}

/// The note lies beside the folder it moves into.
#[tokio::test]
async fn a_move_takes_folders_first() {
    let world = World::new().await;
    let up = format!("nodes/{}", world.note);
    let into = |folder: Uuid| format!(r#"{{"parent":"stube:files:folder:{folder}"}}"#);
    let body = into(world.trip);
    assert_eq!(
        world.send(Method::PATCH, &up, Some(&body)).await,
        StatusCode::OK
    );

    let body = into(world.days);
    let moved = world.send(Method::PATCH, &up, Some(&body));

    assert_eq!(world.beside(moved).await, StatusCode::OK);
}
