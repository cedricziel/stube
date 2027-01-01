//! Test harness for changing, turning off and deleting Workflows rules.

use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_sdk::events::EventSubscriber;
use stube_sdk::records::ComparisonApproval;
use stube_sdk::{AccountId, GlobalId, HouseholdId, Module, TxScope};
use stube_workflows::Workflows;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::setup::{ROOT, World, gid};
use crate::fixture::{self, PantryStock};
use crate::parity::{Fixture, Reply};

pub(crate) const CONSUMER: &str = "workflows.pantry";
pub(crate) const ACTION: &str = "tasks.add-shopping-item";

pub(crate) fn update_input(input: &Value, id: Uuid, revision: i64) -> Value {
    let mut value = input.as_object().unwrap().clone();
    value.insert("id".into(), json!(id.to_string()));
    value.insert("revision".into(), json!(revision));
    Value::Object(value)
}

pub(crate) fn disable_args(id: Uuid, revision: i64) -> Value {
    json!({"id": id.to_string(), "revision": revision})
}

pub(crate) fn delete_args(id: Uuid, revision: i64, key: Option<&str>) -> Value {
    let mut value = json!({"id": id.to_string(), "revision": revision});
    if let Some(key) = key {
        value["idempotency_key"] = json!(key);
    }
    value
}

/// One REST request with optional `If-Match`, `Idempotency-Key` and JSON body.
pub(crate) fn rest_request_at(
    addr: &str,
    token: &str,
    method: &str,
    path: &str,
    revision: Option<i64>,
    key: Option<&str>,
    body: Option<&str>,
) -> Reply {
    let mut headers = vec![("Authorization".to_owned(), format!("Bearer {token}"))];
    if let Some(revision) = revision {
        headers.push(("If-Match".to_owned(), format!("\"{revision}\"")));
    }
    if let Some(key) = key {
        headers.push(("Idempotency-Key".to_owned(), format!("\"{key}\"")));
    }
    if let Some(body) = body {
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        headers.push(("Content-Length".to_owned(), body.len().to_string()));
    }
    crate::parity::request(addr, method, path, &headers, body)
}

/// One MCP `tools/call` with JSON arguments.
pub(crate) fn mcp_request_at(addr: &str, token: &str, tool: &str, arguments: &Value) -> Reply {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": tool,
            "arguments": arguments,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        },
    })
    .to_string();
    let headers = vec![
        ("Authorization".to_owned(), format!("Bearer {token}")),
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Accept".to_owned(),
            "application/json, text/event-stream".to_owned(),
        ),
        ("MCP-Protocol-Version".to_owned(), "2026-07-28".to_owned()),
        ("Mcp-Method".to_owned(), "tools/call".to_owned()),
        ("Mcp-Name".to_owned(), tool.to_owned()),
        ("Content-Length".to_owned(), body.len().to_string()),
    ];
    crate::parity::request(addr, "POST", "/mcp", &headers, Some(&body))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoredRule {
    pub(crate) enabled: bool,
    pub(crate) revision: i64,
    pub(crate) generation: i64,
    pub(crate) label: String,
    pub(crate) binding: Option<Uuid>,
    pub(crate) list_id: String,
    pub(crate) approved_scopes: Vec<String>,
}

impl World {
    pub(crate) fn rest_edit(&self, id: Uuid, revision: i64, input: &Value) -> Reply {
        rest_request_at(
            &self.f.addr,
            &self.user,
            "PUT",
            &format!("{ROOT}/{id}"),
            Some(revision),
            None,
            Some(&input.to_string()),
        )
    }

    pub(crate) fn rest_idem(
        &self,
        token: &str,
        method: &str,
        path: &str,
        revision: i64,
        key: &str,
        body: Option<&Value>,
    ) -> Reply {
        let text = body.map(Value::to_string);
        rest_request_at(
            &self.f.addr,
            token,
            method,
            path,
            Some(revision),
            Some(key),
            text.as_deref(),
        )
    }

    pub(crate) async fn enable_rule(
        &self,
        account: AccountId,
        rule_id: Uuid,
        table: &PantryStock,
        row: Uuid,
        list: &GlobalId,
        label: &str,
    ) -> Uuid {
        let actor = fixture::principal(account, self.f.home, &["tables:read", "tasks:write"]);
        let source = table.source(row);
        let binding = Uuid::now_v7();
        let generation = 1i64;
        let approvals = self.workflows.comparison_approvals().unwrap();
        let scope = TxScope::from_principal(&actor).unwrap();
        let mut tx = self.workflows.begin(&scope).await.unwrap();
        approvals
            .bind(&actor, &mut tx, &source, binding, generation, CONSUMER)
            .await
            .unwrap();
        let approval = ComparisonApproval {
            rule: gid("workflows", "rule", rule_id),
            generation,
            binding,
            consumer: CONSUMER.into(),
            source,
            action: ACTION.into(),
            target: list.clone(),
            input: json!({"list_id": list.to_string(), "label": label}),
        };
        approvals.confirm(&actor, &mut tx, approval).await.unwrap();
        sqlx::query(
            "UPDATE rules SET enabled = true, binding_id = $3, generation = $4, \
                    approved_scopes = ARRAY['tasks:write'] \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(self.f.home)
        .bind(rule_id)
        .bind(binding)
        .bind(generation)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        binding
    }

    pub(crate) async fn stored_rule(&self, id: Uuid) -> Option<StoredRule> {
        type StoredRow = (bool, i64, i64, String, Option<Uuid>, String, Vec<String>);
        let admin = self.f.admin_pool().await;
        let row: Option<StoredRow> = sqlx::query_as(
            "SELECT enabled, revision, generation, label, binding_id, list_id, approved_scopes \
                 FROM m_workflows.rules WHERE household_id = $1 AND id = $2",
        )
        .bind(self.f.home)
        .bind(id)
        .fetch_optional(&admin)
        .await
        .unwrap();
        admin.close().await;
        row.map(
            |(enabled, revision, generation, label, binding, list_id, approved_scopes)| {
                StoredRule {
                    enabled,
                    revision,
                    generation,
                    label,
                    binding,
                    list_id,
                    approved_scopes,
                }
            },
        )
    }

    pub(crate) async fn run_count(&self, rule_id: Uuid) -> i64 {
        let admin = self.f.admin_pool().await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_workflows.runs WHERE household_id = $1 AND rule_id = $2",
        )
        .bind(self.f.home)
        .bind(rule_id)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        count
    }

    pub(crate) async fn runs(&self, rule_id: Uuid) -> Vec<(Uuid, String, bool)> {
        let admin = self.f.admin_pool().await;
        let rows = sqlx::query_as(
            "SELECT id, status, uncertain FROM m_workflows.runs \
             WHERE household_id = $1 AND rule_id = $2 ORDER BY id",
        )
        .bind(self.f.home)
        .bind(rule_id)
        .fetch_all(&admin)
        .await
        .unwrap();
        admin.close().await;
        rows
    }

    pub(crate) async fn wait_run(&self, rule_id: Uuid) -> Uuid {
        fixture::wait_until("a workflow run", || async {
            let admin = self.f.admin_pool().await;
            let id: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM m_workflows.runs \
                 WHERE household_id = $1 AND rule_id = $2 ORDER BY id LIMIT 1",
            )
            .bind(self.f.home)
            .bind(rule_id)
            .fetch_optional(&admin)
            .await
            .unwrap();
            admin.close().await;
            id
        })
        .await
    }

    pub(crate) async fn job_state_for_run(&self, run_id: Uuid) -> (String, Option<String>) {
        let admin = self.f.admin_pool().await;
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT state::text, error_code FROM core.jobs \
             WHERE household_id = $1 AND payload->>'run_id' = $2 \
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(self.f.home)
        .bind(run_id.to_string())
        .fetch_optional(&admin)
        .await
        .unwrap();
        admin.close().await;
        row.unwrap_or_else(|| ("missing".into(), None))
    }

    pub(crate) async fn wait_job_terminal(&self, run_id: Uuid) -> (String, Option<String>) {
        fixture::wait_until("a workflow job in a final state", || async {
            let state = self.job_state_for_run(run_id).await;
            matches!(state.0.as_str(), "succeeded" | "dead" | "cancelled").then_some(state)
        })
        .await
    }

    pub(crate) async fn tuple_count(&self, rule_id: Uuid) -> i64 {
        let admin = self.f.admin_pool().await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples \
             WHERE household_id = $1 AND object_type = 'workflows/rule' AND object_id = $2",
        )
        .bind(self.f.home)
        .bind(rule_id)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        count
    }

    pub(crate) async fn binding_row(&self, binding: Uuid) -> Option<(Option<Uuid>, i64, String)> {
        let admin = self.f.admin_pool().await;
        let row = sqlx::query_as(
            "SELECT collection_id, generation, consumer FROM core.record_comparisons \
             WHERE household_id = $1 AND binding_id = $2",
        )
        .bind(self.f.home)
        .bind(binding)
        .fetch_optional(&admin)
        .await
        .unwrap();
        admin.close().await;
        row
    }

    pub(crate) async fn approval_count(&self, binding: Uuid) -> i64 {
        let admin = self.f.admin_pool().await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM core.record_approvals \
             WHERE household_id = $1 AND binding_id = $2",
        )
        .bind(self.f.home)
        .bind(binding)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        count
    }

    pub(crate) async fn crossing_count(&self, binding: Uuid) -> i64 {
        let admin = self.f.admin_pool().await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM core.record_crossings \
             WHERE household_id = $1 AND binding_id = $2",
        )
        .bind(self.f.home)
        .bind(binding)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        count
    }

    pub(crate) async fn enabled_binding_count(&self) -> i64 {
        let admin = self.f.admin_pool().await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM core.record_comparisons \
             WHERE household_id = $1 AND collection_id IS NOT NULL \
               AND split_part(consumer, '.', 1) = 'workflows'",
        )
        .bind(self.f.home)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        count
    }

    pub(crate) async fn item_count(&self) -> i64 {
        let admin = self.f.admin_pool().await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_tasks.shopping_items \
             WHERE household_id = $1 AND list_id = $2 AND deleted_at IS NULL",
        )
        .bind(self.f.home)
        .bind(self.list.uuid())
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        count
    }
}

pub(crate) fn pantry_subscriber(w: &World) -> EventSubscriber {
    let contributions =
        stube::server::contributions_for(vec![Box::new(w.workflows_instance.clone())]).unwrap();
    contributions
        .get::<EventSubscriber>()
        .find(|(owner, sub)| *owner == "workflows" && sub.name == CONSUMER)
        .unwrap()
        .1
        .clone()
}

pub(crate) async fn begin_guard(f: &Fixture, household: HouseholdId) -> stube_sdk::HouseholdTx {
    fixture::begin_module(f.db(), "workflows", &TxScope::for_job(household, "test")).await
}

pub(crate) struct Worker {
    stop: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<Result<(), stube::worker::WorkerError>>,
}

impl Worker {
    pub(crate) fn start(f: &Fixture) -> Self {
        let modules: Vec<Box<dyn Module>> = vec![
            Box::new(stube_tables::Tables::default()),
            Box::new(stube_tasks::Tasks::default()),
            Box::new(Workflows::default()),
        ];
        let env = f.env();
        let sources = crate::inprocess::sources(&env, f.dir());
        let loaded = stube::server::load(&sources, modules).unwrap();
        let worker = stube::worker::Worker {
            queues: vec!["default".into()],
            concurrency: None,
        };
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            stube::worker::serve(loaded, &worker, async move {
                let _ = stopped.await;
            })
            .await
        });
        Self {
            stop: Some(stop),
            task,
        }
    }

    pub(crate) async fn stop(mut self) {
        let _ = self.stop.take().unwrap().send(());
        let ended = tokio::time::timeout(fixture::PATIENCE, self.task).await;
        assert!(ended.is_ok(), "worker did not stop");
        ended.unwrap().unwrap().unwrap();
    }
}
