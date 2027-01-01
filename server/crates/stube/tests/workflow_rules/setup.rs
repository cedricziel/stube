//! Shared fixture for the Workflows rule API tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::authz::Authz;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::events::Events;
use stube_sdk::exports::{ExportSink, ExportTarget, Exporter, FileWriter};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::Jobs;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::records::{FieldKind, Records as _, SchemaChange, Value as Cell};
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, GlobalId, HouseholdId, Manifest, Migration,
    Module, ModuleCtx, ModuleError, Principal, Problem, TxScope,
};
use stube_testkit::fakes::{NoCursors, NoSealer};
use stube_workflows::Workflows;
use uuid::Uuid;

use crate::fixture::{self, PantryStock, Row};
use crate::parity::{CLIENT, Fixture, Reply};

/// A real Workflows module that keeps its host context for tests that seed bindings.
pub(crate) struct CapturingWorkflows {
    inner: Workflows,
    ctx: Arc<Mutex<Option<ModuleCtx>>>,
}

impl Module for CapturingWorkflows {
    fn manifest(&self) -> Manifest {
        self.inner.manifest()
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        self.inner.contribute(out)
    }

    fn migrations(&self) -> &'static [Migration] {
        self.inner.migrations()
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        let cell = Arc::clone(&self.ctx);
        let inner = &self.inner;
        Box::pin(async move {
            inner.start(ctx.clone()).await?;
            *cell.lock().unwrap() = Some(ctx);
            Ok(())
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        self.inner.worker_context_ready(ctx)
    }

    fn call_tool<'a>(
        &'a self,
        call: &'a dyn ToolCallCtx,
        action: &'a str,
        args: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        self.inner.call_tool(call, action, args)
    }

    fn call_target<'a>(
        &'a self,
        call: &'a dyn ToolCallCtx,
        action: &'a str,
        args: &'a Value,
    ) -> BoxFuture<'a, Option<String>> {
        self.inner.call_target(call, action, args)
    }
}

pub(crate) const ROOT: &str = "/api/workflows/v1/rules";
pub(crate) const SCOPES: &str = "core:read core:write tables:read tables:write tasks:read tasks:write \
                                workflows:read workflows:write";
pub(crate) const CLIENT_ID: &str = CLIENT;

pub(crate) struct World {
    pub(crate) f: Fixture,
    pub(crate) user: String,
    pub(crate) agent: String,
    pub(crate) table: PantryStock,
    pub(crate) row: Row,
    pub(crate) list: GlobalId,
    pub(crate) account: AccountId,
    pub(crate) workflows: ModuleCtx,
    pub(crate) workflows_instance: Workflows,
}

pub(crate) fn gid(module: &str, kind: &str, id: Uuid) -> GlobalId {
    GlobalId::from_parts(module, kind, id).unwrap()
}

pub(crate) fn member_principal(account: AccountId, household: HouseholdId) -> Principal {
    fixture::principal(account, household, &[])
}

pub(crate) fn new_rule_input(
    table: &PantryStock,
    row: Uuid,
    list: &GlobalId,
    label: &str,
) -> Value {
    let source = table.source(row);
    json!({
        "collection_id": source.collection.to_string(),
        "row_id": source.row.to_string(),
        "stock_field_id": source.stock.to_string(),
        "minimum_field_id": source.minimum.to_string(),
        "list_id": list.to_string(),
        "label": label,
    })
}

pub(crate) async fn toggle_as(f: &Fixture, token: &str, module: &str, enabled: bool) {
    let path = format!("/api/v1/household/modules/{module}");
    let reply = f.rest(token, "PUT", &path, Some(json!({"enabled": enabled})));
    assert_eq!(reply.status, 200, "{}", reply.text);
}

pub(crate) fn enable_modules(f: &Fixture, _household: HouseholdId, token: &str) {
    for module in ["tables", "tasks", "workflows"] {
        let path = format!("/api/v1/household/modules/{module}");
        let reply = f.rest(token, "PUT", &path, Some(json!({"enabled": true})));
        assert_eq!(reply.status, 200, "{}", reply.text);
    }
}

pub(crate) async fn enable_home(f: &Fixture) -> String {
    f.own_home().await;
    let admin = f.token("user", "core:read core:write core:admin", "/api", f.home);
    enable_modules(f, f.home, &admin);
    admin
}

pub(crate) async fn enable_other(f: &Fixture) -> String {
    f.join_other().await;
    f.own(f.other).await;
    f.approve_client_in(f.account, CLIENT_ID, f.other).await;
    let admin = f.token("user", "core:read core:write core:admin", "/api", f.other);
    enable_modules(f, f.other, &admin);
    admin
}

impl World {
    pub(crate) async fn new() -> Self {
        let cell = Arc::new(Mutex::new(None));
        let workflows_instance = Workflows::default();
        let f = Fixture::with_modules_and_env(
            vec![
                Box::new(stube_tables::Tables::default()),
                Box::new(stube_tasks::Tasks::default()),
                Box::new(CapturingWorkflows {
                    inner: workflows_instance.clone(),
                    ctx: Arc::clone(&cell),
                }),
            ],
            &[("STUBE_JOBS__QUEUES__DEFAULT__RUN_IN", "worker")],
        )
        .await;
        let _ = enable_home(&f).await;
        let account = f.account;
        let owner = fixture::principal(account, f.home, &[]);
        let table = PantryStock::new(&f, owner).await;
        let row = table.insert_row().await;
        let user = f.token("user", SCOPES, "/api", f.home);
        let agent = f.token("agent", SCOPES, "/mcp", f.home);
        let list = create_list(&f, &user, "Groceries").await;
        let workflows = cell.lock().unwrap().clone().unwrap();
        Self {
            f,
            user,
            agent,
            table,
            row,
            list,
            account,
            workflows,
            workflows_instance,
        }
    }

    pub(crate) fn input(&self, label: &str) -> Value {
        new_rule_input(&self.table, self.row.id, &self.list, label)
    }

    pub(crate) fn create_rest(&self, label: &str) -> Reply {
        self.f
            .rest(&self.user, "POST", ROOT, Some(self.input(label)))
    }

    pub(crate) fn read_rest(&self, local: Uuid) -> Reply {
        self.f
            .rest(&self.user, "GET", &format!("{ROOT}/{local}"), None)
    }

    pub(crate) fn read_mcp(&self, local: Uuid) -> Reply {
        self.f.mcp_call(
            &self.agent,
            "workflows_get",
            &json!({"id": local.to_string()}),
        )
    }

    pub(crate) async fn rule_count(&self, household: HouseholdId) -> i64 {
        let admin = self.f.admin_pool().await;
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_workflows.rules WHERE household_id = $1")
                .bind(household)
                .fetch_one(&admin)
                .await
                .unwrap();
        admin.close().await;
        count
    }

    pub(crate) async fn export_text(&self, account: AccountId) -> String {
        export_text(&self.f, account).await
    }
}

pub(crate) async fn create_list(f: &Fixture, token: &str, name: &str) -> GlobalId {
    let made = f.rest(
        token,
        "POST",
        "/api/tasks/v1/lists",
        Some(json!({"name": name, "kind": "shared"})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let id: Uuid = made.body["id"].as_str().unwrap().parse().unwrap();
    gid("tasks", "list", id)
}

pub(crate) fn local_id(global: &Value) -> Uuid {
    global
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

pub(crate) fn expected_global(id: Uuid) -> String {
    gid("workflows", "rule", id).to_string()
}

pub(crate) async fn count_relations(f: &Fixture, household: HouseholdId) -> (i64, i64, i64, i64) {
    let admin = f.admin_pool().await;
    let bindings: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.record_comparisons WHERE household_id = $1")
            .bind(household)
            .fetch_one(&admin)
            .await
            .unwrap();
    let approvals: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.record_approvals WHERE household_id = $1")
            .bind(household)
            .fetch_one(&admin)
            .await
            .unwrap();
    let runs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_workflows.runs WHERE household_id = $1")
            .bind(household)
            .fetch_one(&admin)
            .await
            .unwrap();
    let jobs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE household_id = $1 AND kind = 'workflows.purchase'",
    )
    .bind(household)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    (bindings, approvals, runs, jobs)
}

pub(crate) struct Archive(BTreeMap<String, Vec<u8>>);

struct AllEnabled;

impl HouseholdModules for AllEnabled {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async {
            Ok(["tasks", "tables", "workflows"]
                .into_iter()
                .map(str::to_owned)
                .collect())
        })
    }
}

impl ExportSink for Archive {
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>> {
        let bytes = self.0.entry(path.to_owned()).or_default();
        Box::pin(async move { Ok(FileWriter::new(bytes)) })
    }
}

pub(crate) async fn export_files(f: &Fixture, account: AccountId) -> BTreeMap<String, String> {
    let module = Workflows::default();
    let contributions = Arc::new(
        stube::server::contributions_for(vec![
            Box::new(stube_tables::Tables::default()),
            Box::new(stube_tasks::Tasks::default()),
            Box::new(module.clone()),
        ])
        .unwrap(),
    );
    let manifest = module.manifest();
    let schema = Arc::new(stube_authz::validator::compile(&contributions).unwrap());
    let engine = Arc::new(stube_authz::engine::Engine::new(schema));
    let authz = stube_authz::ModuleAuthz::new(Arc::clone(&engine), manifest.id);
    let source = ModuleTxSource::new(f.db().clone(), manifest.id).unwrap();
    let registry = Arc::new(KindRegistry::from_contributions(&contributions, |id| {
        id != "workflows"
    }));
    let jobs: Arc<dyn Jobs> = Arc::new(ModuleJobs::new("workflows", registry));
    let event_types = Arc::new(EventTypes::from_contributions(&contributions));
    let events: Arc<dyn Events> = Arc::new(ModuleEvents::new("workflows", event_types));
    let ctx = ModuleCtxBuilder::new(
        &manifest,
        json!({}),
        ModuleMetrics::new(manifest.id, Arc::new(SharedMetrics::default())),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllEnabled))
    .cursors(Arc::new(NoCursors))
    .tx_source(Arc::new(source))
    .service::<dyn Authz>(Capability::Authz, Arc::new(authz))
    .service::<dyn Jobs>(Capability::Jobs, Arc::clone(&jobs))
    .service::<dyn Events>(Capability::Events, events)
    .service::<()>(Capability::RecordComparisons, Arc::new(()))
    .service::<()>(Capability::Mcp, Arc::new(()))
    .build()
    .unwrap();
    let (_, exporter) = contributions
        .get::<Box<dyn Exporter>>()
        .find(|(owner, _)| *owner == "workflows")
        .unwrap();
    let scope = TxScope::for_job(f.home, "core.export");
    let mut archive = Archive(BTreeMap::new());
    exporter
        .export(&ctx, &scope, ExportTarget::Account(account), &mut archive)
        .await
        .unwrap();
    archive
        .0
        .into_iter()
        .map(|(path, bytes)| (path, String::from_utf8(bytes).unwrap()))
        .collect()
}

pub(crate) async fn export_text(f: &Fixture, account: AccountId) -> String {
    export_files(f, account)
        .await
        .into_values()
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) async fn make_table_with_text_field(
    f: &Fixture,
    actor: &Principal,
) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
    let records = fixture::record_store(f);
    let mut table = records.create(actor, None, "Text pantry").await.unwrap();
    for (name, kind) in [
        ("Stock", FieldKind::Decimal),
        ("Minimum", FieldKind::Decimal),
        ("Note", FieldKind::Text),
    ] {
        table = records
            .alter(
                actor,
                None,
                table.id,
                table.revision,
                SchemaChange::Add {
                    name: name.to_owned(),
                    kind,
                },
            )
            .await
            .unwrap();
    }
    let stock = table.fields[0].id;
    let minimum = table.fields[1].id;
    let note = table.fields[2].id;
    let cells = BTreeMap::from([
        (stock, Cell::Decimal("3".into())),
        (minimum, Cell::Decimal("3".into())),
        (note, Cell::Text("keep".into())),
    ]);
    let row = records.insert(actor, None, table.id, cells).await.unwrap();
    (table.id, row.id, stock, minimum, note)
}

pub(crate) fn source_gid(module: &str, kind: &str, id: Uuid) -> String {
    gid(module, kind, id).to_string()
}

pub(crate) async fn demote_guest(f: &Fixture, household: HouseholdId, account: AccountId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = 'guest' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub(crate) async fn restore_member(f: &Fixture, household: HouseholdId, account: AccountId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = 'member' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub(crate) async fn delete_rule(f: &Fixture, rule_id: Uuid) {
    let admin = f.admin_pool().await;
    sqlx::query("DELETE FROM m_workflows.rules WHERE id = $1")
        .bind(rule_id)
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}
