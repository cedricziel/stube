//! Prune and repeat on one old ended Job (household-workflows D10).

use serde_json::Value;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobError, Jobs as _};

use super::repeat_support::repeat;
use super::setup::{Case, service};
use crate::fixture::{begin, pid, wait_until_blocked};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prune_never_deletes_a_job_repeated_at_the_same_time() {
    let case = Case::without_worker().await;
    let admin = case.f.admin_pool().await;
    let job = case.enqueue("{}").await;
    let mut tx = begin(&case.f, case.f.home).await;
    service().cancel(&mut tx, job).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE core.jobs SET finished_at = now() - interval '8 days' WHERE id = $1")
        .bind(job)
        .execute(&admin)
        .await
        .unwrap();

    // Hold the promoter so the repeated Job stays `scheduled` while it is checked.
    let mut promoter = begin(&case.f, case.f.home).await;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('core.jobs.promote'))")
        .execute(promoter.conn())
        .await
        .unwrap();

    let mut repeat_tx = Some(begin(&case.f, case.f.home).await);
    service()
        .repeat_execution(repeat_tx.as_mut().unwrap(), job)
        .await
        .unwrap();
    let repeat_pid = pid(repeat_tx.as_mut().unwrap().conn()).await;
    let db = case.f.db().clone();
    let mut prune_task = tokio::spawn(async move {
        let mut tx = db.instance_tx().await.unwrap();
        let deleted = stube_jobs::prune::prune_batch(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        deleted
    });
    let mut watcher = admin.acquire().await.unwrap();
    let mut committed = false;
    let deleted = tokio::select! {
        result = &mut prune_task => result.unwrap(),
        _ = wait_until_blocked(&mut watcher, repeat_pid, 1) => {
            repeat_tx.take().unwrap().commit().await.unwrap();
            committed = true;
            prune_task.await.unwrap()
        }
    };
    if !committed {
        repeat_tx.take().unwrap().commit().await.unwrap();
    }
    assert_eq!(deleted, 0, "prune deleted the repeated Job");
    let row: Option<String> =
        sqlx::query_scalar("SELECT to_jsonb(j)::text FROM core.jobs j WHERE j.id = $1")
            .bind(job)
            .fetch_optional(&admin)
            .await
            .unwrap();
    let row: Value = serde_json::from_str(&row.expect("the repeated Job was pruned")).unwrap();
    assert_eq!(row["state"], "scheduled", "{row}");

    // The other order: prune deletes first, repeat answers NotFound.
    let next = case.enqueue_next_crossing().await;
    let mut tx = begin(&case.f, case.f.home).await;
    service().cancel(&mut tx, next).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE core.jobs SET finished_at = now() - interval '8 days' WHERE id = $1")
        .bind(next)
        .execute(&admin)
        .await
        .unwrap();
    let mut prune_tx = case.f.db().instance_tx().await.unwrap();
    assert_eq!(
        stube_jobs::prune::prune_batch(&mut prune_tx).await.unwrap(),
        1
    );
    prune_tx.commit().await.unwrap();
    assert_eq!(repeat(&case, next).await, Err(JobError::NotFound));
    promoter.rollback().await.unwrap();
}
