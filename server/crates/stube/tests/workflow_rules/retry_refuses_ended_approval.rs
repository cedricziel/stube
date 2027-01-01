//! A retry after access was removed and given back is 403; turning the rule off and on
//! again gives 409 because the run cannot be retried.

use super::retry_support::*;
use super::*;
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

async fn job_count(w: &World, run: Uuid) -> i64 {
    let admin = w.f.admin_pool().await;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE household_id = $1 AND payload->>'run_id' = $2",
    )
    .bind(w.f.home)
    .bind(run.to_string())
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    count
}

fn retry_tool(listed: &Reply) -> &Value {
    listed.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "workflows_retry_run")
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers the ended approval, turning the rule off and on again and every text"
)]
async fn retry_refuses_ended_approval_from_repeat_execution() {
    let w = World::new().await;
    let member: AccountId = w.f.new_member().await;
    w.f.approve_account(member).await;
    let user = w.f.token_for(member, "user", SCOPES, "/api");
    let agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let principal = member_principal(member, w.f.home);
    let owner = raw_principal(w.account, w.f.home, &[]);
    let table = PantryStock::new(&w.f, owner).await;
    let mut row = table.insert_row().await;
    let revision = table.collection_revision().await;
    table.set_reader(&principal, revision, true).await;
    let rule = history_support::active_rule(&w, &user, &table, &row, "Ended approval");
    assert_eq!(table.patch(&mut row, "5").await, 2);
    assert_eq!(table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', attempt = 5, \
                finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
                updated_at = now() WHERE id = $1",
    )
    .bind(job)
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'failed', uncertain = true, \
                updated_at = now() WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;

    // Removing the reader grant ends the approval; giving it back does not revive it.
    let revision = table.collection_revision().await;
    table.set_reader(&principal, revision, false).await;
    let revision = table.collection_revision().await;
    table.set_reader(&principal, revision, true).await;

    let detail = history_support::get_run_rest(&w, &user, run);
    assert_status(&detail, 200);
    visible(
        &detail.body,
        run,
        rule,
        "failed",
        Some("temporary_failure"),
        true,
        true,
    );
    let before = snapshot(&w, run).await;
    assert_refused(
        &w,
        &user,
        &agent,
        run,
        403,
        "urn:stube:problem:forbidden",
        &before,
        "ended approval",
    )
    .await;

    // Turning the rule off and on again makes a new rule generation. The old run keeps
    // the old one, so it can no longer be retried.
    let stored = w.stored_rule(rule).await.unwrap();
    let off = rest_request_at(
        &w.f.addr,
        &user,
        "POST",
        &format!("{ROOT}/{rule}/disable"),
        Some(stored.revision),
        None,
        None,
    );
    assert_status(&off, 200);
    let stored = w.stored_rule(rule).await.unwrap();
    let input = new_rule_input(&table, row.id, &w.list, "Ended approval");
    let on = rest_enable_as(&w, &user, rule, stored.revision, &input);
    assert_status(&on, 200);
    let detail = history_support::get_run_rest(&w, &user, run);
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
        &user,
        &agent,
        run,
        409,
        "urn:stube:problem:conflict",
        &before,
        "rule turned off and on again",
    )
    .await;
    assert_eq!(job_count(&w, run).await, 1, "a second Job was started");

    let listed = w.f.mcp_list(&agent);
    let tool = retry_tool(&listed);
    let description = tool["description"].as_str().unwrap();
    let can_retry = tool["outputSchema"]["properties"]["can_retry"]["description"]
        .as_str()
        .unwrap();
    let document: Value = serde_json::from_str(
        &stube::server::openapi_document(
            vec![Box::new(stube_workflows::Workflows::default())],
            "0.0.0",
        )
        .unwrap(),
    )
    .unwrap();
    let forbidden = document["paths"]["/api/workflows/v1/runs/{id}/retry"]["post"]["responses"]
        ["403"]["description"]
        .as_str()
        .unwrap();
    let retry_description =
        document["paths"]["/api/workflows/v1/runs/{id}/retry"]["post"]["description"]
            .as_str()
            .unwrap();
    for text in [description, can_retry, forbidden, retry_description] {
        assert!(text.contains("this run can no longer be retried"), "{text}");
        assert!(text.contains("later additions only"), "{text}");
    }
    for text in [description, can_retry] {
        let lower = text.to_lowercase();
        for word in ["job", "generation", "execution key", "pruned"] {
            assert!(!lower.contains(word), "{word} in {text}");
        }
    }
    assert!(!forbidden.to_lowercase().contains("job"), "{forbidden}");
}
