//! Personal workflow rules (household-workflows group 6).
#![cfg(feature = "workflows")]
#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/fixture.rs"]
mod fixture;
#[path = "workflows/handoff.rs"]
mod handoff;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

use parity::Fixture;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::actions::ActionCall;
use stube_sdk::authz::{Access, Authz, MAX_BATCH, ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::events::Events;
use stube_sdk::exports::{ExportSink, ExportTarget, Exporter, FileWriter};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::Jobs;
use stube_sdk::{
    AccountId, AllContributions, BoxFuture, Capability, GlobalId, HouseholdId, HouseholdTx, Jti,
    Manifest, Migration, Module, Principal, PrincipalKind::User, Problem, Role, Scopes, TxScope,
};
use stube_testkit::fakes::{NoCursors, NoSealer};
use stube_workflows::Workflows;
use uuid::Uuid;

const MODULE: &str = "workflows";
const SCOPES: [&str; 4] = [
    "core:read",
    "tasks:write",
    "workflows:read",
    "workflows:write",
];
const SCOPE: &str = "workflows:write";

/// Installs Workflows schema in the fixture database without contributing its subscriber
/// to the fixture server's background event loops; handoff tests drive delivery directly.
struct FixtureWorkflows(Workflows);

impl Module for FixtureWorkflows {
    fn manifest(&self) -> Manifest {
        self.0.manifest()
    }

    fn migrations(&self) -> &'static [Migration] {
        self.0.migrations()
    }
}

struct Harness {
    f: Fixture,
    contributions: Arc<AllContributions>,
    engine: Arc<stube_authz::engine::Engine>,
    ctx: ModuleCtx,
    principals: [Principal; 3],
}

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

struct Rule {
    id: Uuid,
    global: GlobalId,
    label: String,
    binding: String,
}

fn principal(account: AccountId, household: HouseholdId) -> Principal {
    let scopes = Scopes::from_iter(SCOPES);
    Principal::mint(User, Jti::new("workflows"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

async fn harness() -> Harness {
    let f = Fixture::with_modules(vec![Box::new(FixtureWorkflows(Workflows::default()))]).await;
    let module = Workflows::default();
    let manifest = module.manifest();
    let contributions = Arc::new(
        stube::server::contributions_for(vec![
            Box::new(module.clone()),
            Box::new(stube_tasks::Tasks::default()),
        ])
        .unwrap(),
    );
    let schema = Arc::new(stube_authz::validator::compile(&contributions).unwrap());
    let engine = Arc::new(stube_authz::engine::Engine::new(schema));
    let authz = stube_authz::ModuleAuthz::new(Arc::clone(&engine), manifest.id);
    let source = ModuleTxSource::new(f.db().clone(), manifest.id).unwrap();
    let registry = Arc::new(KindRegistry::from_contributions(&contributions, |id| {
        id != MODULE
    }));
    let jobs: Arc<dyn Jobs> = Arc::new(ModuleJobs::new(MODULE, registry));
    let event_types = Arc::new(EventTypes::from_contributions(&contributions));
    let events: Arc<dyn Events> = Arc::new(ModuleEvents::new(MODULE, event_types));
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
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<()>(Capability::RecordComparisons, Arc::new(()))
    .build()
    .unwrap();
    module.start(ctx.clone()).await.unwrap();
    let principals = [
        principal(f.account, f.home),
        principal(f.new_member().await, f.home),
        principal(f.stranger().await, f.other),
    ];
    Harness {
        f,
        contributions,
        engine,
        ctx,
        principals,
    }
}

struct Archive(BTreeMap<String, Vec<u8>>);

impl ExportSink for Archive {
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>> {
        let bytes = self.0.entry(path.to_owned()).or_default();
        Box::pin(async move { Ok(FileWriter::new(bytes)) })
    }
}

impl Harness {
    async fn begin(&self, scope: &TxScope) -> HouseholdTx {
        fixture::begin_module(self.f.db(), MODULE, scope).await
    }

    async fn seed_rule(&self, owner: &Principal, label: &str) -> Rule {
        let binding = Uuid::now_v7();
        self.seed_rule_at(owner, label, binding, 1, true).await
    }

    async fn seed_rule_at(
        &self,
        owner: &Principal,
        label: &str,
        binding: Uuid,
        generation: i64,
        enabled: bool,
    ) -> Rule {
        let id = Uuid::now_v7();
        let list = format!("stube:tasks:list:{}", Uuid::now_v7());
        let tx_scope = TxScope::from_principal(owner).unwrap();
        let mut tx = self.begin(&tx_scope).await;
        let insert = concat!(
            "INSERT INTO m_workflows.rules ",
            "(household_id, id, owner_account_id, binding_id, generation, label, list_id, ",
            "approved_scopes, enabled, revision) ",
            "VALUES ($1, $2, $3, $4, $5, $6, $7, ARRAY[$8], $9, 1)"
        );
        sqlx::query(insert)
            .bind(tx_scope.household())
            .bind(id)
            .bind(owner.account_id().unwrap())
            .bind(binding)
            .bind(generation)
            .bind(label)
            .bind(&list)
            .bind(SCOPE)
            .bind(enabled)
            .execute(tx.conn())
            .await
            .unwrap();
        let subject = SubjectRef::new("core/account", owner.account_id().unwrap().uuid());
        let tuple = TupleKey::new(ObjectRef::new("workflows/rule", id), "owner", subject);
        let engine = &self.engine;
        engine
            .write(&mut tx, owner, &[TupleWrite::permanent(tuple)], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Rule {
            id,
            global: GlobalId::from_parts(MODULE, "rule", id).unwrap(),
            label: label.to_owned(),
            binding: binding.to_string(),
        }
    }

    async fn count(&self, household: HouseholdId) -> i64 {
        let scope = TxScope::for_job(household, "workflows.test");
        let mut tx = self.begin(&scope).await;
        let sql = "SELECT count(*) FROM m_workflows.rules WHERE household_id = $1";
        let query = sqlx::query_scalar::<_, i64>(sql).bind(household);
        let count: i64 = query.fetch_one(tx.conn()).await.unwrap();
        tx.rollback().await.unwrap();
        count
    }

    async fn manage(&self, who: &Principal, rule: &Rule) -> Access {
        let scope = TxScope::from_principal(who).unwrap();
        let mut tx = self.begin(&scope).await;
        let object = ObjectRef::new("workflows/rule", rule.id);
        let access = self.engine.access(&mut tx, who, "manage", &object);
        let access = access.await.unwrap();
        tx.rollback().await.unwrap();
        access
    }
}

async fn export_archive(h: &Harness, household: HouseholdId, target: ExportTarget) -> Archive {
    let (_, exporter) = h
        .contributions
        .get::<Box<dyn Exporter>>()
        .find(|(owner, _)| *owner == MODULE)
        .unwrap();
    let scope = TxScope::for_job(household, "core.export");
    let mut archive = Archive(BTreeMap::new());
    let export = exporter.export(&h.ctx, &scope, target, &mut archive);
    export.await.unwrap();
    archive
}

async fn export_text(h: &Harness, household: HouseholdId, account: AccountId) -> String {
    let archive = export_archive(h, household, ExportTarget::Account(account)).await;
    let mut all = String::new();
    for (path, bytes) in archive.0 {
        let text = String::from_utf8(bytes).unwrap();
        assert!(path.starts_with("workflows/"), "{path}");
        assert!(
            Path::new(&path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
            "{path}"
        );
        let _: Value = serde_json::from_str(&text).unwrap();
        all.push_str(&text);
    }
    all
}

fn action_call(actor: Principal) -> ActionCall {
    ActionCall::new(
        actor,
        "run-1",
        "tasks.add-shopping-item",
        json!({"label": "Milk"}),
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn action_transaction_is_single_use() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    let parent = Uuid::now_v7();

    // Ordinary action calls keep no transaction and may ask more than once.
    let ordinary = action_call(actor.clone());
    assert!(ordinary.take_transaction().unwrap().is_none());
    assert!(ordinary.take_transaction().unwrap().is_none());

    // A bound call carries the original parent-stamped transaction.
    let scope = TxScope::for_job(home, "workflows.purchase");
    let mut tx = h.begin(&scope).await;
    tx.set_automation_parent(Some(parent));
    let bound = action_call(actor.clone()).with_transaction(tx).unwrap();
    let clone = bound.clone();
    let debug = format!("{bound:?}");
    assert!(debug.contains("tasks.add-shopping-item"), "{debug}");
    assert!(!debug.contains(&parent.to_string()), "{debug}");
    assert!(
        !debug.contains(&actor.account_id().unwrap().to_string()),
        "{debug}"
    );
    assert!(
        !debug.contains("run-1") && !debug.contains("Milk"),
        "{debug}"
    );

    // An already bound call clone cannot be rebound to a fresh transaction.
    let mut rebound_tx = h.begin(&scope).await;
    rebound_tx.set_automation_parent(Some(parent));
    assert!(bound.clone().with_transaction(rebound_tx).is_err());

    let mut taken = clone.take_transaction().unwrap().unwrap();
    assert_eq!(taken.household(), home);
    assert_eq!(taken.automation_parent(), Some(parent));
    // A second attempt on any clone fails and never falls back to a fresh transaction.
    assert!(bound.take_transaction().is_err());
    assert!(clone.take_transaction().is_err());
    taken.rollback().await.unwrap();

    // A parent-stamped transaction bound to another household is rejected.
    let foreign_scope = TxScope::for_job(h.f.other, "workflows.purchase");
    let mut foreign_tx = h.begin(&foreign_scope).await;
    foreign_tx.set_automation_parent(Some(parent));
    assert!(
        action_call(actor.clone())
            .with_transaction(foreign_tx)
            .is_err()
    );

    // A same-household transaction without the parent stamp is rejected.
    let unstamped_tx = h.begin(&scope).await;
    assert!(action_call(actor).with_transaction(unstamped_tx).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_owner_can_manage_rule() {
    let h = harness().await;
    let owner = h.seed_rule(&h.principals[0], "Owner pantry").await;
    let member = h.seed_rule(&h.principals[1], "Member pantry").await;
    let foreign = h.seed_rule(&h.principals[2], "Foreign pantry").await;

    let authz: Arc<dyn Authz> = h.engine.clone();
    let api = stube::objects::Api::new(
        Arc::clone(&h.contributions),
        Arc::new(AllEnabled),
        authz,
        h.f.db().clone(),
    );
    api.register(&h.ctx);

    let ids = [&owner, &member, &foreign].map(|rule| rule.global.clone());
    for (who, own, hidden) in [
        (&h.principals[0], &owner, [&member, &foreign]),
        (&h.principals[1], &member, [&owner, &foreign]),
        (&h.principals[2], &foreign, [&owner, &member]),
    ] {
        let result = api.resolve(who, &ids).await.unwrap();
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].id, own.global.to_string());
        assert_eq!(result.items[0].type_name, "workflows/rule");
        assert!(result.items[0].title.contains(&own.label));
        assert_eq!(result.not_found, hidden.map(|rule| rule.global.to_string()));
    }

    let unknown = GlobalId::from_parts(MODULE, "rule", Uuid::now_v7()).unwrap();
    let ids = [owner.global.clone(), unknown.clone()];
    let hidden = api.resolve(&h.principals[1], &ids).await.unwrap();
    assert_eq!(hidden.items.len(), 0);
    assert_eq!(hidden.not_found, ids.map(|id| id.to_string()));

    let no_read = Principal::mint(
        User,
        Jti::new("workflows"),
        Scopes::from_iter(["core:read", SCOPE]),
    )
    .with_account_id(h.principals[0].account_id().unwrap())
    .with_household_id(h.f.home)
    .with_membership_role(Role::Member);
    let denied = api
        .resolve(&no_read, std::slice::from_ref(&owner.global))
        .await
        .unwrap();
    assert_eq!(denied.items.len(), 0);
    assert_eq!(denied.not_found, [owner.global.to_string()]);

    assert_eq!(h.manage(&h.principals[0], &owner).await, Access::Allowed);
    assert_eq!(h.manage(&h.principals[0], &member).await, Access::NotFound);
    assert_eq!(h.manage(&h.principals[1], &owner).await, Access::NotFound);
    assert_eq!(h.manage(&h.principals[1], &member).await, Access::Allowed);
    assert_eq!(h.manage(&h.principals[2], &owner).await, Access::NotFound);
    assert_eq!(h.manage(&h.principals[2], &foreign).await, Access::Allowed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workflow_export_and_purge_isolated() {
    let h = harness().await;
    let owner = h.seed_rule(&h.principals[0], "Ownér pantry — größe").await;
    let member = h.seed_rule(&h.principals[1], "Member pantry").await;
    let foreign = h.seed_rule(&h.principals[2], "Foreign pantry").await;

    let all = export_text(&h, h.f.home, h.f.account).await;
    assert!(all.contains(&owner.id.to_string()) && all.contains(&owner.label));
    for bad in ["binding_id", "approved_scopes"] {
        assert!(!all.contains(bad), "{bad} leaked in export: {all}");
    }
    assert!(!all.contains(&owner.binding) && !all.contains(SCOPE));
    assert!(!all.contains(&member.id.to_string()) && !all.contains(&member.label));
    assert!(!all.contains(&foreign.id.to_string()) && !all.contains(&foreign.label));

    let household = export_archive(&h, h.f.home, ExportTarget::Household).await;
    let household_text: String = household
        .0
        .values()
        .map(|bytes| String::from_utf8(bytes.clone()).unwrap())
        .collect();
    for bad in [
        owner.label.clone(),
        member.label.clone(),
        owner.binding.clone(),
        member.binding.clone(),
        owner.id.to_string(),
        member.id.to_string(),
        "core:read".to_owned(),
        "workflows:read".to_owned(),
        SCOPE.to_owned(),
    ] {
        assert!(
            !household_text.contains(&bad),
            "{bad} leaked in household export: {household_text}"
        );
    }

    let text = export_text(&h, h.f.home, h.principals[1].account_id().unwrap()).await;
    assert!(text.contains(&member.id.to_string()) && text.contains(&member.label));
    assert!(!text.contains(&owner.id.to_string()) && !text.contains(&foreign.id.to_string()));

    assert_eq!((h.count(h.f.home).await, h.count(h.f.other).await), (2, 1));
    let scope = TxScope::for_job(h.f.home, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let purge = stube::module_purge::purge_data(&mut tx, MODULE, None);
    purge.await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!((h.count(h.f.home).await, h.count(h.f.other).await), (0, 1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workflow_export_pages_past_max_batch() {
    let h = harness().await;
    let owner = h.seed_rule(&h.principals[0], "Real owner rule").await;
    let filler = "Filler pantry";
    let scope = TxScope::from_principal(&h.principals[0]).unwrap();
    let mut tx = h.begin(&scope).await;
    let insert = concat!(
        "INSERT INTO m_workflows.rules ",
        "(household_id, id, owner_account_id, binding_id, generation, label, list_id, ",
        "approved_scopes, enabled, revision) ",
        "SELECT $1, ('00000000-0000-0000-0000-' || lpad(n::text, 12, '0'))::uuid, $2, ",
        "gen_random_uuid(), 1, $3, 'stube:tasks:list:' || gen_random_uuid(), ARRAY[$4], true, 1 ",
        "FROM generate_series(1, $5::bigint) AS n"
    );
    let batch_limit = i64::try_from(MAX_BATCH).unwrap();
    sqlx::query(insert)
        .bind(h.f.home)
        .bind(h.principals[0].account_id().unwrap())
        .bind(filler)
        .bind(SCOPE)
        .bind(batch_limit)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let text = export_text(&h, h.f.home, h.f.account).await;
    assert!(text.contains(&owner.id.to_string()) && text.contains(&owner.label));
    assert!(!text.contains(filler), "filler label leaked: {text}");
}
