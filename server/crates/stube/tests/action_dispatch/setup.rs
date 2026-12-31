//! One approved crossing whose job waits, unreleased, in a running server.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use stube_db::ModuleTxSource;
use stube_db::records::RecordStore;
use stube_gateway::{PgChanges, SealedCursors, ZeroEpoch};
use stube_jobs::events::ModuleEvents;
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::actions::ActionError;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventId, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobHandler, JobId, JobKind, JobOutcome, Jobs as _};
use stube_sdk::records::{ComparisonApproval, ComparisonSource, FieldKind, Records as _};
use stube_sdk::records::{Role as Grant, SchemaChange, Value};
use stube_sdk::time::{Duration as Span, OffsetDateTime};
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, GlobalId, HouseholdId, HouseholdTx, Jti,
    Manifest, Module, ModuleError, Principal, PrincipalKind, Role, Scopes, TxScope, TxSource as _,
};
use stube_testkit::fakes::NoSealer;
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use crate::parity::Fixture;

const MODULE: &str = "pantry";
const CONSUMER: &str = "pantry.stock";
const KIND: &str = "pantry.purchase";
const QUEUE: &str = "pantry";
pub(crate) const ACTION: &str = "tasks.add-shopping-item";
pub(crate) const LABEL: &str = "Oat milk";
pub(crate) const PATIENCE: Duration = Duration::from_secs(15);

type Ran = Result<(), ActionError>;

/// A consumer whose job only asks the host to run its action, and reports the answer.
struct Pantry(mpsc::UnboundedSender<Ran>);

impl Module for Pantry {
    fn manifest(&self) -> Manifest {
        Manifest::new(MODULE, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Jobs, Capability::RecordComparisons])
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(kind(Arc::new(Purchase(self.0.clone()))));
        Ok(())
    }
}

/// The shortest lease, so a dispatch that kept heartbeats waiting would lose its claim.
fn kind(handler: Arc<dyn JobHandler>) -> JobKind {
    JobKind::new(KIND, handler)
        .queue(QUEUE)
        .lease(Duration::from_secs(1))
}

struct Purchase(mpsc::UnboundedSender<Ran>);

impl JobHandler for Purchase {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let sent = self.0.clone();
        Box::pin(async move {
            if payload.contains("twice") {
                sent.send(ctx.dispatch_action().await).unwrap();
            }
            let ran = ctx.dispatch_action().await;
            sent.send(ran).unwrap();
            match ran {
                Ok(()) => JobOutcome::Done,
                Err(ActionError::Unavailable) => JobOutcome::Retry {
                    after: Some(Duration::ZERO),
                    code: stube_sdk::jobs::ErrorCode::new("unavailable").unwrap(),
                },
                Err(_) => JobOutcome::Permanent {
                    code: stube_sdk::jobs::ErrorCode::new("refused").unwrap(),
                },
            }
        })
    }
}

pub(crate) struct Case {
    pub(crate) f: Fixture,
    pub(crate) source: ComparisonSource,
    pub(crate) binding: Uuid,
    pub(crate) list: Uuid,
    pub(crate) event: Uuid,
    pub(crate) approval: Uuid,
    results: Mutex<mpsc::UnboundedReceiver<Ran>>,
}

fn modules(sent: &mpsc::UnboundedSender<Ran>) -> Vec<Box<dyn Module>> {
    vec![
        Box::new(stube_tables::Tables::default()),
        Box::new(stube_tasks::Tasks::default()),
        Box::new(Pantry(sent.clone())),
    ]
}

fn principal(account: AccountId, household: HouseholdId, scopes: &[&str]) -> Principal {
    let scopes = Scopes::from_iter(scopes.iter().copied());
    Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

fn store(f: &Fixture) -> RecordStore {
    let core = stube_authz::builtins::builtins();
    let collection = stube_sdk::records::collection_type();
    let record = stube_sdk::records::record_type("tables");
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|definition| (stube_sdk::CORE_ID, definition))
            .chain([("tables", &collection), ("tables", &record)]),
    )
    .unwrap();
    RecordStore::new(
        f.db().clone(),
        "tables",
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
        Arc::new(PgChanges::new(Arc::new(NoSealer), Arc::new(ZeroEpoch))),
        Arc::new(ModuleEvents::records()),
        Arc::new(SealedCursors::new(Arc::new(NoSealer))),
    )
    .unwrap()
    .with_comparisons()
}

fn gid(module: &str, kind: &str, id: Uuid) -> GlobalId {
    GlobalId::from_parts(module, kind, id).unwrap()
}

/// A shared table bound at stock 3 of 3 for a reader, with the shopping list it feeds.
struct Bound {
    records: RecordStore,
    source: ComparisonSource,
    binding: Uuid,
}

async fn bound(f: &Fixture, owner: &Principal, member: &Principal) -> Bound {
    let records = store(f);
    let mut table = records.create(owner, None, "Pantry").await.unwrap();
    for name in ["Stock", "Minimum"] {
        let (name, kind) = (name.to_owned(), FieldKind::Decimal);
        let change = SchemaChange::Add { name, kind };
        table = records
            .alter(owner, None, table.id, table.revision, change)
            .await
            .unwrap();
    }
    let (stock, minimum) = (table.fields[0].id, table.fields[1].id);
    let cells = [stock, minimum].map(|field| (field, Value::Decimal("3".into())));
    let row = records
        .insert(owner, None, table.id, BTreeMap::from(cells))
        .await
        .unwrap();
    let account = member.account_id().unwrap();
    let revision = records
        .list(owner)
        .await
        .unwrap()
        .iter()
        .find(|listed| listed.id == table.id)
        .unwrap()
        .revision;
    records
        .grant(
            owner,
            None,
            table.id,
            revision,
            account,
            Some(Grant::Reader),
        )
        .await
        .unwrap();
    let source = ComparisonSource {
        collection: gid("tables", "collection", table.id),
        row: gid("tables", "record", row.id),
        stock: gid("tables", "field", stock),
        minimum: gid("tables", "field", minimum),
    };
    let binding = Uuid::now_v7();
    records
        .bind_comparison(member, &source, binding, 1, CONSUMER)
        .await
        .unwrap();
    Bound {
        records,
        source,
        binding,
    }
}

impl Case {
    pub(crate) async fn new() -> Self {
        Self::approving(ACTION, &["tasks:write"]).await
    }

    /// The member approved `action` under exactly `scopes`; one crossing then committed.
    pub(crate) async fn approving(action: &str, scopes: &[&str]) -> Self {
        let (sent, results) = mpsc::unbounded_channel();
        let f = Fixture::with_modules(modules(&sent)).await;
        for household in [f.home, f.other] {
            choose(&f, household, "tables", true).await;
        }
        let owner = principal(f.new_member().await, f.home, &[]);
        let member = principal(f.account, f.home, scopes);
        let token = f.token("user", "core:read tasks:read tasks:write", "/api", f.home);
        let made = f.rest(
            &token,
            "POST",
            "/api/tasks/v1/lists",
            Some(json!({"name":"Pantry"})),
        );
        assert_eq!(made.status, 201, "{}", made.text);
        let list = made.body["id"].as_str().unwrap();
        let list = list.rsplit(':').next().unwrap().parse().unwrap();

        let made = bound(&f, &owner, &member).await;
        let target = gid("tasks", "list", list);
        let approval = ComparisonApproval {
            rule: gid(MODULE, "rule", Uuid::now_v7()),
            generation: 1,
            binding: made.binding,
            consumer: CONSUMER.into(),
            source: made.source.clone(),
            action: action.into(),
            input: json!({"list_id": target.to_string(), "label": LABEL}),
            target,
        };
        let mut tx = begin(&f, f.home).await;
        made.records
            .confirm_comparison_in(&mut tx, &member, &approval, scopes)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let edit = BTreeMap::from([(made.source.stock.uuid(), Some(Value::Decimal("2".into())))]);
        let (table, row) = (made.source.collection.uuid(), made.source.row.uuid());
        made.records
            .patch(&owner, None, table, row, 1, edit)
            .await
            .unwrap();
        let mut tx = begin(&f, f.home).await;
        let (event, approval) =
            sqlx::query_as("SELECT event_id, approval_id FROM core.record_crossings")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        Self {
            f,
            source: made.source,
            binding: made.binding,
            list,
            event,
            approval,
            results: Mutex::new(results),
        }
    }

    /// Hands the crossing to a job that no worker claims before [`Self::release`].
    pub(crate) async fn enqueue(&self, payload: &str) -> JobId {
        let event = EventId::from_uuid(self.event).unwrap();
        let origin = (self.f.home, self.event, CONSUMER, Some(self.approval));
        let row = self.source.row.clone();
        let matched = RecordMatch::mint_with_origin(self.binding, 1, row, 2, origin);
        let scope = TxScope::for_event(self.f.home, event.to_string());
        let mut delivery = DeliveryTx::household(begin(&self.f, self.f.home).await, scope);
        delivery.set_automation_parent(Some(self.event));
        assert!(delivery.attach_record_matches(vec![matched.clone()]));
        let job = service()
            .enqueue_matched(&mut delivery, &matched, later(payload))
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();
        job
    }

    pub(crate) async fn release(&self, job: JobId) {
        let mut tx = self.f.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.jobs SET run_at = now() WHERE id = $1")
            .bind(job)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// The next answer a job got from the host.
    pub(crate) async fn answer(&self) -> Ran {
        let mut results = self.results.lock().await;
        let next = tokio::time::timeout(PATIENCE, results.recv()).await;
        next.unwrap().unwrap()
    }

    /// The labels on the shopping list and the keys of the action receipts.
    pub(crate) async fn written(&self) -> (Vec<String>, Vec<String>) {
        let mut tx = begin(&self.f, self.f.home).await;
        let items =
            sqlx::query_scalar("SELECT label FROM m_tasks.shopping_items WHERE list_id = $1")
                .bind(self.list)
                .fetch_all(tx.conn())
                .await
                .unwrap();
        let keys = sqlx::query_scalar("SELECT execution_key FROM m_tasks.action_receipts")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        (items, keys)
    }

    pub(crate) async fn nothing_written(&self) {
        assert_eq!(self.written().await, (Vec::new(), Vec::new()));
    }

    pub(crate) async fn key(&self) -> String {
        let mut tx = begin(&self.f, self.f.home).await;
        let key: Uuid = sqlx::query_scalar("SELECT execution_key FROM core.record_executions")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        key.to_string()
    }

    pub(crate) async fn job(&self, job: JobId) -> (String, i32) {
        let mut tx = self.f.db().instance_tx().await.unwrap();
        let row = sqlx::query_as("SELECT state::text, attempt FROM core.jobs WHERE id = $1")
            .bind(job)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        row
    }

    pub(crate) async fn job_reaches(&self, job: JobId, state: &str) {
        let wait = async {
            while self.job(job).await.0 != state {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let done = tokio::time::timeout(PATIENCE, wait).await;
        assert!(done.is_ok(), "job stayed {:?}", self.job(job).await);
    }
}

fn service() -> ModuleJobs {
    let mut kinds = KindRegistry::default();
    let (sent, _) = mpsc::unbounded_channel();
    kinds.register(MODULE, kind(Arc::new(Purchase(sent))));
    ModuleJobs::new(MODULE, Arc::new(kinds))
}

fn later(payload: &str) -> EnqueueRequest {
    EnqueueRequest::new(KIND, payload).run_at(OffsetDateTime::now_utc() + Span::hours(1))
}

pub(crate) async fn begin(f: &Fixture, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

pub(crate) async fn choose(f: &Fixture, household: HouseholdId, module: &str, enabled: bool) {
    let mut tx = begin(f, household).await;
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (household_id, module_id) DO UPDATE SET enabled = EXCLUDED.enabled",
    )
    .bind(household)
    .bind(module)
    .bind(enabled)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
