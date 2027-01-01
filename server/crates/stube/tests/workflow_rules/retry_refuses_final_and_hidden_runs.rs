//! Retry refuses final, waiting, stopped, hidden, missing and unauthorized runs.

use super::retry_support::*;
use super::*;
use stube_sdk::AccountId;

fn tool_names(reply: &Reply) -> Vec<String> {
    reply.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

async fn reset_baseline(w: &World, run: Uuid, job: Uuid) {
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'pending', uncertain = false, \
                updated_at = now() WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'scheduled', error_code = NULL, attempt = 0, \
                finished_at = NULL, claim_token = NULL, lease_expires_at = NULL, \
                run_at = now() + interval '1 hour', updated_at = now() WHERE id = $1",
    )
    .bind(job)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

async fn update_run(w: &World, run: Uuid, status: &str, uncertain: bool) {
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.runs SET status = $3, uncertain = $4, updated_at = now() \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .bind(status)
    .bind(uncertain)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

async fn update_job(w: &World, job: Uuid, sql: &'static str) {
    let admin = w.f.admin_pool().await;
    sqlx::query(sql).bind(job).execute(&admin).await.unwrap();
    admin.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers every final, waiting, rule, job, access and scope refusal"
)]
async fn retry_refuses_final_and_hidden_runs() {
    let w = World::new().await;
    let mut row = w.row;
    let rule = history_support::active_rule(&w, &w.user, &w.table, &row, "Refusal rule");
    assert_eq!(w.table.patch(&mut row, "5").await, 2);
    assert_eq!(w.table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();
    assert_eq!(run_job_id(&w, run).await, Some(job));

    let succeeded_job = "UPDATE core.jobs SET state = 'succeeded', error_code = NULL, \
         attempt = 1, finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
         updated_at = now() WHERE id = $1";
    let dead_job = "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', \
         attempt = 5, finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
         updated_at = now() WHERE id = $1";
    for (name, status, uncertain, job_sql) in [
        ("succeeded", "succeeded", false, succeeded_job),
        ("cancelled", "cancelled", false, dead_job),
        ("stopped", "stopped", false, dead_job),
        ("not accepted", "failed", false, dead_job),
    ] {
        reset_baseline(&w, run, job).await;
        update_run(&w, run, status, uncertain).await;
        update_job(&w, job, job_sql).await;
        let before = snapshot(&w, run).await;
        assert_refused(
            &w,
            &w.user,
            &w.agent,
            run,
            409,
            "urn:stube:problem:conflict",
            &before,
            name,
        )
        .await;
    }

    // Waiting and running Jobs are not retryable.
    reset_baseline(&w, run, job).await;
    let before = snapshot(&w, run).await;
    assert_refused(
        &w,
        &w.user,
        &w.agent,
        run,
        409,
        "urn:stube:problem:conflict",
        &before,
        "waiting",
    )
    .await;
    update_run(&w, run, "running", false).await;
    update_job(
        &w,
        job,
        "UPDATE core.jobs SET state = 'running', error_code = NULL, attempt = 1, \
         finished_at = NULL, claim_token = gen_random_uuid(), \
         lease_expires_at = now() + interval '1 hour', updated_at = now() WHERE id = $1",
    )
    .await;
    let before = snapshot(&w, run).await;
    assert_refused(
        &w,
        &w.user,
        &w.agent,
        run,
        409,
        "urn:stube:problem:conflict",
        &before,
        "running",
    )
    .await;

    // A failed temporary run whose rule is off conflicts.
    reset_baseline(&w, run, job).await;
    update_run(&w, run, "failed", true).await;
    update_job(
        &w,
        job,
        "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', attempt = 5, \
         finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
         updated_at = now() WHERE id = $1",
    )
    .await;
    let stored = w.stored_rule(rule).await.unwrap();
    let off = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{rule}/disable"),
        Some(stored.revision),
        None,
        None,
    );
    assert_status(&off, 200);
    let detail = history_support::get_run_rest(&w, &w.user, run);
    assert_status(&detail, 200);
    visible(
        &detail.body,
        run,
        rule,
        "failed",
        Some("temporary_failure"),
        true,
        false,
    );
    let before = snapshot(&w, run).await;
    assert_refused(
        &w,
        &w.user,
        &w.agent,
        run,
        409,
        "urn:stube:problem:conflict",
        &before,
        "rule off",
    )
    .await;

    // The rule edited and turned on again has another generation.
    let stored = w.stored_rule(rule).await.unwrap();
    let edited = new_rule_input(&w.table, row.id, &w.list, "Edited refusal rule");
    let edit = rest_request_at(
        &w.f.addr,
        &w.user,
        "PUT",
        &format!("{ROOT}/{rule}"),
        Some(stored.revision),
        None,
        Some(&edited.to_string()),
    );
    assert_status(&edit, 200);
    let stored = w.stored_rule(rule).await.unwrap();
    let on = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{rule}/enable"),
        Some(stored.revision),
        None,
        Some(&edited.to_string()),
    );
    assert_status(&on, 200);
    let detail = history_support::get_run_rest(&w, &w.user, run);
    assert_status(&detail, 200);
    visible(
        &detail.body,
        run,
        rule,
        "failed",
        Some("temporary_failure"),
        true,
        false,
    );
    let before = snapshot(&w, run).await;
    assert_refused(
        &w,
        &w.user,
        &w.agent,
        run,
        409,
        "urn:stube:problem:conflict",
        &before,
        "rule edited and on again",
    )
    .await;

    // A pruned Job counts as ended and cannot be repeated.
    let mut second_row = w.table.insert_row().await;
    let second_rule =
        history_support::active_rule(&w, &w.user, &w.table, &second_row, "Pruned rule");
    assert_eq!(w.table.patch(&mut second_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut second_row, "2").await, 3);
    let second_run = wait_runs(&w, second_rule, 1).await[0].0;
    let second_job = job_id_for_run(&w, second_run).await.unwrap();
    update_run(&w, second_run, "failed", true).await;
    update_job(
        &w,
        second_job,
        "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', attempt = 5, \
         finished_at = now(), updated_at = now() WHERE id = $1",
    )
    .await;
    let admin = w.f.admin_pool().await;
    sqlx::query("DELETE FROM core.jobs WHERE id = $1")
        .bind(second_job)
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let before = snapshot(&w, second_run).await;
    assert_refused(
        &w,
        &w.user,
        &w.agent,
        second_run,
        409,
        "urn:stube:problem:conflict",
        &before,
        "pruned Job",
    )
    .await;

    // Another member, another household and an unknown run are 404.
    let member: AccountId = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    assert_refused(
        &w,
        &member_user,
        &member_agent,
        second_run,
        404,
        "urn:stube:problem:not-found",
        &before,
        "another member",
    )
    .await;
    let _other_admin = enable_other(&w.f).await;
    let other_user = w.f.token("user", SCOPES, "/api", w.f.other);
    let other_agent = w.f.token("agent", SCOPES, "/mcp", w.f.other);
    assert_refused(
        &w,
        &other_user,
        &other_agent,
        second_run,
        404,
        "urn:stube:problem:not-found",
        &before,
        "another household",
    )
    .await;
    let unknown = Uuid::now_v7();
    let unknown_rest = retry_rest(&w, &w.user, unknown, None);
    assert_problem(&unknown_rest, 404, "urn:stube:problem:not-found");
    let unknown_mcp = retry_mcp(&w, &w.agent, unknown, None);
    assert_tool_problem(&unknown_mcp, 404, "urn:stube:problem:not-found");
    assert_eq!(
        snapshot(&w, second_run).await,
        before,
        "unknown changed state"
    );

    // Missing workflows:write is 403 and hides the tool.
    let weak_user =
        w.f.token("user", "core:read workflows:read", "/api", w.f.home);
    let weak_agent =
        w.f.token("agent", "core:read workflows:read", "/mcp", w.f.home);
    let listed = w.f.mcp_list(&weak_agent);
    assert!(
        !tool_names(&listed).contains(&"workflows_retry_run".to_owned()),
        "{}",
        listed.text
    );
    assert_refused(
        &w,
        &weak_user,
        &weak_agent,
        second_run,
        403,
        "urn:stube:problem:forbidden",
        &before,
        "missing scope",
    )
    .await;

    // Lost source and lost list access are 403.
    let shared_member: AccountId = w.f.new_member().await;
    w.f.approve_account(shared_member).await;
    let shared_user = w.f.token_for(shared_member, "user", SCOPES, "/api");
    let shared_agent = w.f.token_for(shared_member, "agent", SCOPES, "/mcp");
    let shared_principal = member_principal(shared_member, w.f.home);
    let owner = raw_principal(w.account, w.f.home, &[]);
    let shared_table = PantryStock::new(&w.f, owner).await;
    let mut shared_row = shared_table.insert_row().await;
    let revision = shared_table.collection_revision().await;
    shared_table
        .set_reader(&shared_principal, revision, true)
        .await;
    let shared_rule = history_support::active_rule(
        &w,
        &shared_user,
        &shared_table,
        &shared_row,
        "Shared refusal",
    );
    assert_eq!(shared_table.patch(&mut shared_row, "5").await, 2);
    assert_eq!(shared_table.patch(&mut shared_row, "2").await, 3);
    let shared_run = wait_runs(&w, shared_rule, 1).await[0].0;
    let shared_job = job_id_for_run(&w, shared_run).await.unwrap();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'scheduled', attempt = 0, error_code = NULL, \
                finished_at = NULL, claim_token = NULL, lease_expires_at = NULL, \
                run_at = now() + interval '1 hour', updated_at = now() WHERE id = $1",
    )
    .bind(shared_job)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;

    let revision = shared_table.collection_revision().await;
    shared_table
        .set_reader(&shared_principal, revision, false)
        .await;
    let before = snapshot(&w, shared_run).await;
    assert_refused(
        &w,
        &shared_user,
        &shared_agent,
        shared_run,
        403,
        "urn:stube:problem:forbidden",
        &before,
        "lost source",
    )
    .await;

    let revision = shared_table.collection_revision().await;
    shared_table
        .set_reader(&shared_principal, revision, true)
        .await;
    setup::demote_guest(&w.f, w.f.home, shared_member).await;
    let before = snapshot(&w, shared_run).await;
    assert_refused(
        &w,
        &shared_user,
        &shared_agent,
        shared_run,
        403,
        "urn:stube:problem:forbidden",
        &before,
        "lost list",
    )
    .await;
}
