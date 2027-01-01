//! Shared helpers for the Workflows run history tests.

use super::*;
use crate::fixture::{self, Row};
use stube_sdk::AccountId;

pub(crate) fn assert_hidden(view: &Value, run: Uuid, rule: Uuid) {
    assert_eq!(view["id"], json!(gid("workflows", "run", run).to_string()));
    assert_eq!(view["rule_id"], json!(expected_global(rule)));
    assert_eq!(view["available"], false);
    assert_eq!(view["status"], "stopped");
    for key in ["reason", "uncertain", "created_at", "updated_at"] {
        assert!(view.get(key).is_none(), "{key} left in {view}");
    }
    assert_eq!(view.as_object().unwrap().len(), 4, "{view}");
}

pub(crate) fn exported_run(files: &std::collections::BTreeMap<String, String>, run: Uuid) -> Value {
    let path = format!("workflows/runs/{run}.json");
    let text = files.get(&path).unwrap();
    serde_json::from_str(text).unwrap()
}

pub(crate) async fn assert_hidden_run_export(w: &World, account: AccountId, run: Uuid, rule: Uuid) {
    let files = setup::export_files(&w.f, account).await;
    let view = exported_run(&files, run);
    assert_hidden(&view, run, rule);
}

pub(crate) fn runs_path(rule: Uuid) -> String {
    format!("{ROOT}/{rule}/runs")
}

pub(crate) fn run_path(run: Uuid) -> String {
    format!("/api/workflows/v1/runs/{run}")
}

pub(crate) fn list_runs_rest(w: &World, token: &str, rule: Uuid, query: &str) -> Reply {
    let suffix = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    w.f.rest(token, "GET", &format!("{}{suffix}", runs_path(rule)), None)
}

pub(crate) fn list_runs_mcp(w: &World, token: &str, rule: Uuid, extra: &Value) -> Reply {
    let mut args = json!({"rule_id": rule.to_string()});
    if let Some(object) = extra.as_object() {
        for (key, value) in object {
            args[key] = value.clone();
        }
    }
    w.f.mcp_call(token, "workflows_list_runs", &args)
}

pub(crate) fn get_run_rest(w: &World, token: &str, run: Uuid) -> Reply {
    w.f.rest(token, "GET", &run_path(run), None)
}

pub(crate) fn get_run_mcp(w: &World, token: &str, run: Uuid) -> Reply {
    w.f.mcp_call(token, "workflows_get_run", &json!({"id": run.to_string()}))
}

pub(crate) fn active_rule(
    w: &World,
    token: &str,
    table: &PantryStock,
    row: &Row,
    label: &str,
) -> Uuid {
    let input = new_rule_input(table, row.id, &w.list, label);
    let made = w.f.rest(token, "POST", ROOT, Some(input.clone()));
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let on = rest_enable_as(w, token, id, 1, &input);
    assert_status(&on, 200);
    id
}

/// Inserts one succeeded run directly. Used only for paging and denial tests where the
/// outcome itself is not under test; outcome tests drive the real activation and worker path.
pub(crate) async fn insert_run(w: &World, rule: Uuid, run: Uuid, revision: i64, at: &str) {
    let source = w.table.source(w.row.id);
    let collection = source.collection.to_string();
    let list = w.list.to_string();
    insert_seeded_run(w, rule, run, revision, at, Some((&collection, &list))).await;
}

pub(crate) async fn insert_sourced_run(
    w: &World,
    rule: Uuid,
    run: Uuid,
    revision: i64,
    at: &str,
    collection: &str,
    list: &str,
) {
    insert_seeded_run(w, rule, run, revision, at, Some((collection, list))).await;
}

pub(crate) async fn insert_unsourced_run(
    w: &World,
    rule: Uuid,
    run: Uuid,
    revision: i64,
    at: &str,
) {
    insert_seeded_run(w, rule, run, revision, at, None).await;
}

async fn insert_seeded_run(
    w: &World,
    rule: Uuid,
    run: Uuid,
    revision: i64,
    at: &str,
    source: Option<(&str, &str)>,
) {
    let admin = w.f.admin_pool().await;
    let (collection, list) = source.unzip();
    sqlx::query(
        "INSERT INTO m_workflows.runs \
         (household_id, id, rule_id, generation, row_id, revision, action, status, uncertain, \
          created_at, updated_at, collection_id, list_id) \
         VALUES ($1, $2, $3, 1, $4, $5, $6, 'succeeded', false, \
                 $7::timestamptz, $7::timestamptz, $8, $9)",
    )
    .bind(w.f.home)
    .bind(run)
    .bind(rule)
    .bind(w.row.id)
    .bind(revision)
    .bind(ACTION)
    .bind(at)
    .bind(collection)
    .bind(list)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

/// Makes Tasks reject an item with `label`, using the real retry path.
pub(crate) async fn fail_item_inserts_for(w: &World, label: &str) {
    let admin = w.f.admin_pool().await;
    let escaped = label.replace('\'', "''");
    let sql = format!(
        "CREATE OR REPLACE FUNCTION m_tasks.test_fail_item() RETURNS trigger \
         LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'test item insert failure'; END $$; \
         DROP TRIGGER IF EXISTS test_fail_item ON m_tasks.shopping_items; \
         CREATE TRIGGER test_fail_item BEFORE INSERT ON m_tasks.shopping_items \
         FOR EACH ROW WHEN (NEW.label = '{escaped}') \
         EXECUTE FUNCTION m_tasks.test_fail_item();"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}

pub(crate) async fn clear_item_fault(w: &World) {
    let admin = w.f.admin_pool().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(
        "DROP TRIGGER IF EXISTS test_fail_item ON m_tasks.shopping_items; \
         DROP FUNCTION IF EXISTS m_tasks.test_fail_item();",
    ))
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

/// Nudges a backed-off Job to run now until it reaches a final state.
pub(crate) async fn drive_retries(w: &World, run: Uuid) -> (String, Option<String>) {
    let admin = w.f.admin_pool().await;
    let result = fixture::wait_until("the workflow job to finish", || async {
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT state::text, error_code FROM core.jobs \
             WHERE household_id = $1 AND payload->>'run_id' = $2 \
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(w.f.home)
        .bind(run.to_string())
        .fetch_optional(&admin)
        .await
        .unwrap();
        match row {
            Some((state, code)) if matches!(state.as_str(), "succeeded" | "dead" | "cancelled") => {
                Some((state, code))
            }
            Some((state, _)) => {
                if state == "scheduled" {
                    sqlx::query(
                        "UPDATE core.jobs SET run_at = now(), updated_at = now() \
                         WHERE household_id = $1 AND payload->>'run_id' = $2 \
                           AND state = 'scheduled'",
                    )
                    .bind(w.f.home)
                    .bind(run.to_string())
                    .execute(&admin)
                    .await
                    .unwrap();
                    sqlx::query("SELECT pg_notify('core_jobs', $1)")
                        .bind("default")
                        .execute(&admin)
                        .await
                        .unwrap();
                }
                None
            }
            None => None,
        }
    })
    .await;
    admin.close().await;
    result
}
