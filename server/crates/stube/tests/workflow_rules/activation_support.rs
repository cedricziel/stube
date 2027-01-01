//! Shared helpers for activating Workflows rules through the real REST and MCP APIs.

use super::*;
use crate::fixture;
use stube_sdk::GlobalId;

pub(crate) fn enable_path(id: Uuid) -> String {
    format!("{ROOT}/{id}/enable")
}

pub(crate) fn enable_args(input: &Value, id: Uuid, revision: i64) -> Value {
    update_input(input, id, revision)
}

pub(crate) fn rest_enable(w: &World, id: Uuid, revision: i64, input: &Value) -> Reply {
    rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &enable_path(id),
        Some(revision),
        None,
        Some(&input.to_string()),
    )
}

pub(crate) fn rest_enable_as(
    w: &World,
    token: &str,
    id: Uuid,
    revision: i64,
    input: &Value,
) -> Reply {
    rest_request_at(
        &w.f.addr,
        token,
        "POST",
        &enable_path(id),
        Some(revision),
        None,
        Some(&input.to_string()),
    )
}

pub(crate) fn rest_enable_idem(
    w: &World,
    token: &str,
    id: Uuid,
    revision: i64,
    key: &str,
    input: &Value,
) -> Reply {
    rest_request_at(
        &w.f.addr,
        token,
        "POST",
        &enable_path(id),
        Some(revision),
        Some(key),
        Some(&input.to_string()),
    )
}

pub(crate) fn ask_enable(w: &World, token: &str, args: &Value) -> Reply {
    w.f.mcp_call_as(
        token,
        "workflows_enable",
        args,
        &json!({"elicitation": {"form": {}}}),
    )
}

pub(crate) fn answer_enable(
    w: &World,
    token: &str,
    args: &Value,
    asked: &Reply,
    accept: bool,
) -> Reply {
    let response = if accept {
        json!({"action": "accept", "content": {"confirm": true}})
    } else {
        json!({"action": "decline"})
    };
    w.f.mcp_call_params(
        token,
        "workflows_enable",
        json!({
            "arguments": args,
            "requestState": asked.body["result"]["requestState"],
            "inputResponses": {"confirm": response},
        }),
        &json!({"elicitation": {"form": {}}}),
    )
}

pub(crate) fn mcp_enable_agreed(w: &World, token: &str, args: &Value) -> Reply {
    let asked = ask_enable(w, token, args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    answer_enable(w, token, args, &asked, true)
}

pub(crate) fn mcp_enable_replay(w: &World, token: &str, args: &Value) -> Reply {
    w.f.mcp_call_as(
        token,
        "workflows_enable",
        args,
        &json!({"elicitation": {"form": {}}}),
    )
}

pub(crate) async fn item_rows(w: &World, list: &GlobalId) -> Vec<(String, bool)> {
    let admin = w.f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT label, checked FROM m_tasks.shopping_items \
         WHERE household_id = $1 AND list_id = $2 AND deleted_at IS NULL \
         ORDER BY label, id",
    )
    .bind(w.f.home)
    .bind(list.uuid())
    .fetch_all(&admin)
    .await
    .unwrap();
    admin.close().await;
    rows
}

pub(crate) async fn wait_runs(w: &World, rule: Uuid, count: usize) -> Vec<(Uuid, String, bool)> {
    fixture::wait_until("the workflow runs", || async {
        let rows = w.runs(rule).await;
        (rows.len() >= count).then_some(rows)
    })
    .await
}

pub(crate) async fn wait_events_delivered(w: &World) {
    fixture::wait_until("workflows event delivery", || async {
        let admin = w.f.admin_pool().await;
        let done: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM core.events \
               WHERE household_id = $1 AND position IS NULL) \
             AND coalesce((SELECT scanned FROM core.event_subscriptions \
               WHERE subscriber = 'workflows.pantry'), 0) \
               >= (SELECT coalesce(max(position), 0) FROM core.events) \
             AND coalesce((SELECT l.position >= l.target FROM core.event_lanes l \
               WHERE l.subscriber = 'workflows.pantry' AND l.household_id = $1), true)",
        )
        .bind(w.f.home)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        done.then_some(())
    })
    .await;
}
