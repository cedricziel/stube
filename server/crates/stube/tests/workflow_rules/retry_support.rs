//! Shared helpers for retrying Workflow runs.

use super::*;

pub(crate) fn retry_path(run: Uuid) -> String {
    format!("/api/workflows/v1/runs/{run}/retry")
}

pub(crate) fn retry_rest(w: &World, token: &str, run: Uuid, key: Option<&str>) -> Reply {
    rest_request_at(&w.f.addr, token, "POST", &retry_path(run), None, key, None)
}

pub(crate) fn retry_mcp(w: &World, token: &str, run: Uuid, key: Option<&str>) -> Reply {
    let mut args = json!({"id": run.to_string()});
    if let Some(key) = key {
        args["idempotency_key"] = json!(key);
    }
    mcp_request_at(&w.f.addr, token, "workflows_retry_run", &args)
}

pub(crate) async fn job_id_for_run(w: &World, run: Uuid) -> Option<Uuid> {
    let admin = w.f.admin_pool().await;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM core.jobs WHERE household_id = $1 AND payload->>'run_id' = $2 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(w.f.home)
    .bind(run.to_string())
    .fetch_optional(&admin)
    .await
    .unwrap();
    admin.close().await;
    id
}

pub(crate) async fn run_job_id(w: &World, run: Uuid) -> Option<Uuid> {
    let admin = w.f.admin_pool().await;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT job_id FROM m_workflows.runs WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    id
}

pub(crate) async fn run_retries(w: &World, run: Uuid) -> i32 {
    let admin = w.f.admin_pool().await;
    let retries: i32 = sqlx::query_scalar(
        "SELECT retries FROM m_workflows.runs WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    retries
}

pub(crate) async fn run_json(w: &World, run: Uuid) -> Value {
    let admin = w.f.admin_pool().await;
    let text: String = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM m_workflows.runs r \
         WHERE r.household_id = $1 AND r.id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    serde_json::from_str(&text).unwrap()
}

pub(crate) async fn job_json(w: &World, job: Uuid) -> Option<Value> {
    let admin = w.f.admin_pool().await;
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(j)::text FROM core.jobs j \
         WHERE j.household_id = $1 AND j.id = $2",
    )
    .bind(w.f.home)
    .bind(job)
    .fetch_optional(&admin)
    .await
    .unwrap();
    admin.close().await;
    text.map(|text| serde_json::from_str(&text).unwrap())
}

/// Puts a retried Job an hour ahead. A retry leaves it due now, and the server's job
/// maintenance turns a due Job `pending` at any moment, also between two snapshots.
pub(crate) async fn hold_job(w: &World, job: Uuid) {
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'scheduled', run_at = now() + interval '1 hour', \
                updated_at = now() WHERE id = $1",
    )
    .bind(job)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

/// Makes a held Job due again.
pub(crate) async fn release_job(w: &World, job: Uuid) {
    let admin = w.f.admin_pool().await;
    sqlx::query("UPDATE core.jobs SET run_at = now(), updated_at = now() WHERE id = $1")
        .bind(job)
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}

#[derive(Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) run: Value,
    pub(crate) job: Option<Value>,
    pub(crate) items: Value,
}

/// The server moves a job from `scheduled` to `pending` at any moment, so both count as the
/// same state here.
fn waiting_as_one(mut job: Value) -> Value {
    if matches!(job["state"].as_str(), Some("scheduled" | "pending")) {
        job["state"] = json!("waiting");
        job["updated_at"] = Value::Null;
    }
    job
}

pub(crate) async fn snapshot(w: &World, run: Uuid) -> Snapshot {
    let job = match job_id_for_run(w, run).await {
        Some(id) => job_json(w, id).await.map(waiting_as_one),
        None => None,
    };
    let admin = w.f.admin_pool().await;
    let items_text: String = sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(to_jsonb(i) ORDER BY i.id), '[]'::jsonb)::text \
         FROM m_tasks.shopping_items i WHERE i.household_id = $1",
    )
    .bind(w.f.home)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    Snapshot {
        run: run_json(w, run).await,
        job,
        items: serde_json::from_str(&items_text).unwrap(),
    }
}

pub(crate) async fn execution_key(w: &World, job: Uuid) -> String {
    let admin = w.f.admin_pool().await;
    let key: String = sqlx::query_scalar(
        "SELECT execution_key::text FROM core.record_executions WHERE job_id = $1",
    )
    .bind(job)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    key
}

pub(crate) async fn receipt_keys(w: &World) -> Vec<String> {
    let admin = w.f.admin_pool().await;
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT execution_key::text FROM m_tasks.action_receipts \
         WHERE household_id = $1 ORDER BY execution_key",
    )
    .bind(w.f.home)
    .fetch_all(&admin)
    .await
    .unwrap();
    admin.close().await;
    keys
}

pub(crate) async fn item_labels(w: &World) -> Vec<String> {
    let admin = w.f.admin_pool().await;
    let labels: Vec<String> = sqlx::query_scalar(
        "SELECT label FROM m_tasks.shopping_items \
         WHERE household_id = $1 AND deleted_at IS NULL ORDER BY label, id",
    )
    .bind(w.f.home)
    .fetch_all(&admin)
    .await
    .unwrap();
    admin.close().await;
    labels
}

pub(crate) fn visible(
    view: &Value,
    run: Uuid,
    rule: Uuid,
    status: &str,
    reason: Option<&str>,
    uncertain: bool,
    can_retry: bool,
) {
    assert_eq!(view["id"], json!(gid("workflows", "run", run).to_string()));
    assert_eq!(view["rule_id"], json!(expected_global(rule)));
    assert_eq!(view["available"], true, "{view}");
    assert_eq!(view["status"], status, "{view}");
    assert_eq!(
        view["reason"],
        reason.map_or(Value::Null, |reason| json!(reason)),
        "{view}"
    );
    assert_eq!(view["uncertain"], uncertain, "{view}");
    assert_eq!(view["can_retry"], can_retry, "{view}");
    assert!(view["created_at"].is_string(), "{view}");
    assert!(view["updated_at"].is_string(), "{view}");
}

#[expect(
    clippy::too_many_arguments,
    reason = "the helper names the caller tokens, the expected refusal and the snapshot"
)]
pub(crate) async fn assert_refused(
    w: &World,
    user: &str,
    agent: &str,
    run: Uuid,
    status: u16,
    problem: &str,
    before: &Snapshot,
    context: &str,
) {
    let rest = retry_rest(w, user, run, None);
    assert_eq!(
        (rest.status, rest.problem()),
        (status, problem),
        "{context}: {}",
        rest.text
    );
    let mcp = retry_mcp(w, agent, run, None);
    let tool_status = mcp.tool_problem()["status"]
        .as_u64()
        .or_else(|| mcp.body["status"].as_u64());
    let tool_type = mcp.tool_problem()["type"]
        .as_str()
        .or_else(|| mcp.body["type"].as_str());
    assert_eq!(
        tool_status,
        Some(u64::from(status)),
        "{context}: {}",
        mcp.text
    );
    assert_eq!(tool_type, Some(problem), "{context}: {}", mcp.text);
    assert_eq!(&snapshot(w, run).await, before, "{context} changed state");
}
