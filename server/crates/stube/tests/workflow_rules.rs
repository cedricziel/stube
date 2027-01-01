//! Create and read owner-only pantry rules that stay off (household-workflows 13c-create).
#![cfg(all(feature = "tables", feature = "tasks", feature = "workflows"))]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "workflow_rules/activation_concurrency.rs"]
mod activation_concurrency;
#[path = "workflow_rules/activation_confirm.rs"]
mod activation_confirm;
#[path = "workflow_rules/activation_edit.rs"]
mod activation_edit;
#[path = "workflow_rules/activation_failure.rs"]
mod activation_failure;
#[path = "workflow_rules/activation_question.rs"]
mod activation_question;
#[path = "workflow_rules/activation_replay.rs"]
mod activation_replay;
#[path = "workflow_rules/activation_runs.rs"]
mod activation_runs;
#[path = "workflow_rules/activation_support.rs"]
mod activation_support;
#[path = "workflow_rules/concurrency.rs"]
mod concurrency;
#[path = "workflow_rules/concurrent_retry_parity_one_effect.rs"]
mod concurrent_retry_parity_one_effect;
#[path = "workflow_rules/definition.rs"]
mod definition;
#[path = "workflow_rules/delete.rs"]
mod delete;
#[path = "workflow_rules/ended_job_shows_as_failed_and_uncertain.rs"]
mod ended_job_shows_as_failed_and_uncertain;
#[path = "workflow_rules/export.rs"]
mod export;
#[path = "common/fixture.rs"]
mod fixture;
#[path = "workflow_rules/harness.rs"]
mod harness;
#[path = "workflow_rules/hiding.rs"]
mod hiding;
#[path = "workflow_rules/history_denies_other_members_and_scopes.rs"]
mod history_denies_other_members_and_scopes;
#[path = "workflow_rules/history_follows_the_run_source.rs"]
mod history_follows_the_run_source;
#[path = "workflow_rules/history_pages_only_own_runs.rs"]
mod history_pages_only_own_runs;
#[path = "workflow_rules/history_parity_redacts_after_revocation.rs"]
mod history_parity_redacts_after_revocation;
#[path = "workflow_rules/history_shows_each_outcome.rs"]
mod history_shows_each_outcome;
#[path = "workflow_rules/history_support.rs"]
mod history_support;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "workflow_rules/listing.rs"]
mod listing;
#[path = "common/net.rs"]
mod net;
#[path = "workflow_rules/pantry_crossing_end_to_end.rs"]
mod pantry_crossing_end_to_end;
#[path = "parity/mod.rs"]
mod parity;
#[path = "workflow_rules/purge.rs"]
mod purge;
#[path = "workflow_rules/refused_run_shows_not_accepted.rs"]
mod refused_run_shows_not_accepted;
#[path = "workflow_rules/replay.rs"]
mod replay;
#[path = "workflow_rules/replay_change.rs"]
mod replay_change;
#[path = "workflow_rules/retry_locked_recheck.rs"]
mod retry_locked_recheck;
#[path = "workflow_rules/retry_refuses_ended_approval.rs"]
mod retry_refuses_ended_approval;
#[path = "workflow_rules/retry_refuses_final_and_hidden_runs.rs"]
mod retry_refuses_final_and_hidden_runs;
#[path = "workflow_rules/retry_replay_after_access.rs"]
mod retry_replay_after_access;
#[path = "workflow_rules/retry_support.rs"]
mod retry_support;
#[path = "workflow_rules/rollback.rs"]
mod rollback;
#[path = "workflow_rules/setup.rs"]
mod setup;
#[path = "workflow_rules/stale_attempt_cannot_end_a_retried_run.rs"]
mod stale_attempt_cannot_end_a_retried_run;
#[path = "workflow_rules/stale_change.rs"]
mod stale_change;
#[path = "workflow_rules/stale_edit_conflicts.rs"]
mod stale_edit_conflicts;
#[path = "workflow_rules/turn_off.rs"]
mod turn_off;
#[path = "common/workflow.rs"]
mod workflow;

use activation_support::*;
use harness::*;
use parity::Reply;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_sdk::records::{Records as _, SchemaChange};
use uuid::Uuid;

use fixture::{PantryStock, principal as raw_principal};
use setup::{
    ROOT, SCOPES, World, create_list, enable_other, expected_global, gid, local_id,
    make_table_with_text_field, member_principal, new_rule_input, toggle_as,
};

fn is_success(reply: &Reply) -> bool {
    reply.body["result"]["isError"] != true && reply.body.get("result").is_some()
}

fn assert_status(reply: &Reply, status: u16) {
    assert_eq!(reply.status, status, "{}", reply.text);
}

fn assert_problem(reply: &Reply, status: u16, problem: &str) {
    assert_eq!(
        (reply.status, reply.problem()),
        (status, problem),
        "{}",
        reply.text
    );
}

fn assert_tool_problem(reply: &Reply, status: u16, problem: &str) {
    assert_eq!(
        reply.tool_problem()["status"].as_u64(),
        Some(u64::from(status)),
        "{}",
        reply.text
    );
    assert_eq!(
        reply.tool_problem()["type"].as_str(),
        Some(problem),
        "{}",
        reply.text
    );
}

fn without_id(mut value: Value) -> Value {
    value.as_object_mut().unwrap().remove("id");
    value
}

fn resolve_title(w: &World, user: &str, agent: &str, id: &Value) -> String {
    let args = json!({"ids": [id]});
    let rest =
        w.f.rest(user, "POST", "/api/v1/objects/resolve", Some(args.clone()));
    assert_status(&rest, 200);
    let items = rest.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", rest.text);
    let title = items[0]["title"].as_str().unwrap().to_owned();
    let mcp = w.f.mcp_call(agent, "core_resolve", &args);
    assert!(is_success(&mcp), "{}", mcp.text);
    let items = mcp.structured()["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", mcp.text);
    assert_eq!(items[0]["title"], title, "{}", mcp.text);
    title
}
