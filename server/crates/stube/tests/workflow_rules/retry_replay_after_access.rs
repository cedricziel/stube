//! A keyed replay after access ends shows the hidden run and starts nothing.

use super::retry_support::*;
use super::*;
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retry_keyed_replay_hides_after_access_ends_and_refuses_another_run() {
    let w = World::new().await;
    let member: AccountId = w.f.new_member().await;
    w.f.approve_account(member).await;
    let user = w.f.token_for(member, "user", SCOPES, "/api");
    let principal = member_principal(member, w.f.home);
    let owner = raw_principal(w.account, w.f.home, &[]);
    let table = PantryStock::new(&w.f, owner).await;
    let mut row = table.insert_row().await;
    let revision = table.collection_revision().await;
    table.set_reader(&principal, revision, true).await;
    let rule = history_support::active_rule(&w, &user, &table, &row, "Replay item");
    assert_eq!(table.patch(&mut row, "5").await, 2);
    assert_eq!(table.patch(&mut row, "2").await, 3);
    let first = wait_runs(&w, rule, 1).await[0].0;
    let first_job = job_id_for_run(&w, first).await.unwrap();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', attempt = 5, \
                finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
                updated_at = now() WHERE id = $1",
    )
    .bind(first_job)
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'failed', uncertain = true, \
                updated_at = now() WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(first)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let key = "replay-after-access";
    let retried = retry_rest(&w, &user, first, Some(key));
    assert_status(&retried, 200);
    visible(&retried.body, first, rule, "pending", None, true, false);
    assert_eq!(run_retries(&w, first).await, 1);

    assert_eq!(table.patch(&mut row, "5").await, 4);
    assert_eq!(table.patch(&mut row, "2").await, 5);
    let runs = wait_runs(&w, rule, 2).await;
    let second = runs
        .into_iter()
        .map(|(id, _, _)| id)
        .find(|id| *id != first)
        .unwrap();
    let second_job = job_id_for_run(&w, second).await.unwrap();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'scheduled', attempt = 0, error_code = NULL, \
                finished_at = NULL, claim_token = NULL, lease_expires_at = NULL, \
                run_at = now() + interval '1 hour', updated_at = now() WHERE id = $1",
    )
    .bind(second_job)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let second_before = snapshot(&w, second).await;
    let reused = retry_rest(&w, &user, second, Some(key));
    assert_problem(&reused, 422, "urn:stube:problem:idempotency-key-reused");
    assert_eq!(snapshot(&w, second).await, second_before);

    // Access ends; the same key still answers only the hidden run and starts nothing.
    let revision = table.collection_revision().await;
    table.set_reader(&principal, revision, false).await;
    hold_job(&w, first_job).await;
    let before = snapshot(&w, first).await;
    let replay = retry_rest(&w, &user, first, Some(key));
    assert_status(&replay, 200);
    assert!(replay.idempotency_replayed(), "{}", replay.text);
    assert_eq!(
        replay.body["id"],
        json!(gid("workflows", "run", first).to_string())
    );
    assert_eq!(replay.body["rule_id"], json!(expected_global(rule)));
    assert_eq!(replay.body["available"], false);
    assert_eq!(replay.body["status"], "stopped");
    assert_eq!(replay.body.as_object().unwrap().len(), 4, "{}", replay.text);
    for key in [
        "reason",
        "uncertain",
        "can_retry",
        "created_at",
        "updated_at",
    ] {
        assert!(replay.body.get(key).is_none(), "{key} in {}", replay.text);
    }
    assert_eq!(snapshot(&w, first).await, before, "a replay started work");
}
