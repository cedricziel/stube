//! A retry after access was removed and given back is 403 and names the way out.

use super::retry_support::*;
use super::*;
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

fn retry_tool(listed: &Reply) -> &Value {
    listed.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "workflows_retry_run")
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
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

    let listed = w.f.mcp_list(&agent);
    let tool = retry_tool(&listed);
    let description = tool["description"].as_str().unwrap();
    assert!(description.contains("off and on again"), "{description}");
    let can_retry = tool["outputSchema"]["properties"]["can_retry"]["description"]
        .as_str()
        .unwrap();
    assert!(can_retry.contains("off and on again"), "{can_retry}");
    for text in [description, can_retry] {
        let lower = text.to_lowercase();
        for word in ["job", "generation", "execution key", "pruned"] {
            assert!(!lower.contains(word), "{word} in {text}");
        }
    }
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
    assert!(forbidden.contains("off and on again"), "{forbidden}");
    assert!(!forbidden.to_lowercase().contains("job"), "{forbidden}");
}
