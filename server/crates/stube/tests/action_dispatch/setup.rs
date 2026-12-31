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
use stube_sdk::actions::{ActionCall, ActionDescriptor, ActionError, ActionHandler};
use stube_sdk::db::sqlx::{self, PgConnection};
use stube_sdk::events::{DeliveryTx, EventId, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobHandler, JobId, JobKind, JobOutcome, Jobs as _};
use stube_sdk::records::{ComparisonApproval, ComparisonSource, FieldKind, Records as _};
use stube_sdk::records::{Role as Grant, SchemaChange, Value};
use stube_sdk::time::{Duration as Span, OffsetDateTime};
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, GlobalId, HouseholdId, HouseholdTx, Jti,
    Manifest, Module, ModuleCtx, ModuleError, Principal, PrincipalKind, Role, Scopes, TxScope,
    TxSource as _,
};
use stube_testkit::fakes::NoSealer;
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use crate::parity::Fixture;

const MODULE: &str = "pantry";
const CONSUMER: &str = "pantry.stock";
const KIND: &str = "pantry.purchase";
const SLOW_KIND: &str = "pantry.slow-purchase";
const QUEUE: &str = "pantry";
pub(crate) const ACTION: &str = "tasks.add-shopping-item";
/// Refuses any label in its schema; its handler checks nothing.
pub(crate) const STRICT: &str = "pantry.strict";
pub(crate) const LABEL: &str = "Oat milk";
pub(crate) const PATIENCE: Duration = Duration::from_secs(15);

const WORKER_ONLY: (&str, &str) = ("STUBE_JOBS__QUEUES__PANTRY__RUN_IN", "worker");

type Ran = Result<(), ActionError>;

/// A consumer whose job only asks the host to run its action, and reports the answer.
struct Pantry(mpsc::UnboundedSender<Ran>);

impl Module for Pantry {
    fn manifest(&self) -> Manifest {
        Manifest::new(MODULE, "0.1.0")
            .contract("^1")
            .capabilities(&[
                Capability::Jobs,
                Capability::RecordComparisons,
                Capability::Actions,
                Capability::Db,
            ])
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        for kind in kinds(&self.0) {
            out.add(kind);
        }
        out.add::<Box<dyn ActionHandler>>(Box::new(Strict(ActionDescriptor::new(
            STRICT,
            "Strict",
            "Accepts only a list.",
            r#"{"type":"object","additionalProperties":false,"properties":{"list_id":{}}}"#,
        ))));
        Ok(())
    }
}

struct Strict(ActionDescriptor);

impl ActionHandler for Strict {
    fn descriptor(&self) -> &ActionDescriptor {
        &self.0
    }

    fn invoke<'a>(
        &'a self,
        _: &'a ModuleCtx,
        call: &'a ActionCall,
    ) -> BoxFuture<'a, Result<String, ActionError>> {
        Box::pin(async move {
            let tx = call.take_transaction()?.ok_or(ActionError::Internal)?;
            tx.commit().await.map_err(|_| ActionError::Internal)?;
            Ok("{}".to_owned())
        })
    }
}

/// One with the shortest lease, so a dispatch that kept heartbeats waiting would lose its
/// claim, and one whose heartbeat does not come up during a test.
fn kinds(sent: &mpsc::UnboundedSender<Ran>) -> [JobKind; 2] {
    [(KIND, 1), (SLOW_KIND, 120)].map(|(name, lease)| {
        JobKind::new(name, Arc::new(Purchase(sent.clone())))
            .queue(QUEUE)
            .lease(Duration::from_secs(lease))
    })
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
    pub(crate) records: Arc<RecordStore>,
    pub(crate) owner: Principal,
    pub(crate) member: Principal,
    pub(crate) source: ComparisonSource,
    pub(crate) binding: Uuid,
    pub(crate) list: Uuid,
    pub(crate) table_revision: i64,
    pub(crate) event: Uuid,
    pub(crate) approval: Uuid,
    sent: mpsc::UnboundedSender<Ran>,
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
    revision: i64,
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
    let revision = records
        .grant(
            owner,
            None,
            table.id,
            revision,
            account,
            Some(Grant::Reader),
        )
        .await
        .unwrap()
        .revision;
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
        revision,
        binding,
    }
}

impl Case {
    pub(crate) async fn new() -> Self {
        Self::approving(ACTION, &["tasks:write"]).await
    }

    /// A server that leaves the job to [`Self::worked`].
    pub(crate) async fn without_worker() -> Self {
        Self::built(ACTION, &["tasks:write"], &[WORKER_ONLY]).await
    }

    /// The member approved `action` under exactly `scopes`; one crossing then committed.
    pub(crate) async fn approving(action: &str, scopes: &[&str]) -> Self {
        Self::built(action, scopes, &[]).await
    }

    /// Runs `during` beside a `stube worker` for the consumer's queue alone.
    pub(crate) async fn worked(&self, during: impl Future<Output = ()>) {
        let mut env = self.f.env();
        env.push((WORKER_ONLY.0, WORKER_ONLY.1.to_owned()));
        let sources = crate::inprocess::sources(&env, self.f.dir());
        let loaded = stube::server::load(&sources, modules(&self.sent)).unwrap();
        let worker = stube::worker::Worker {
            queues: vec![QUEUE.into()],
            concurrency: None,
        };
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let serving = stube::worker::serve(loaded, &worker, async move {
            let _ = stopped.await;
        });
        let (served, ()) = tokio::join!(Box::pin(serving), async {
            during.await;
            let _ = stop.send(());
        });
        served.unwrap();
    }

    async fn built(action: &str, scopes: &[&str], env: &[(&str, &str)]) -> Self {
        let (sent, results) = mpsc::unbounded_channel();
        let f = Fixture::with_modules_and_env(modules(&sent), env).await;
        for household in [f.home, f.other] {
            choose(&f, household, "tables", true).await;
        }
        let owner = principal(f.new_member().await, f.home, &[]);
        let mut tx = f.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.memberships SET role = 'owner' WHERE account_id = $1")
            .bind(owner.account_id().unwrap())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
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
            records: Arc::new(made.records),
            owner,
            member,
            source: made.source,
            binding: made.binding,
            list,
            table_revision: made.revision,
            event,
            approval,
            sent,
            results: Mutex::new(results),
        }
    }

    /// Hands the crossing to a job that no worker claims before [`Self::release`].
    pub(crate) async fn enqueue(&self, payload: &str) -> JobId {
        self.enqueue_at(self.event, self.approval, 2, payload).await
    }

    /// Commits a fresh crossing on the bound row and hands it to an unreleased job.
    pub(crate) async fn enqueue_next_crossing(&self) -> JobId {
        let edit = |value: &str| {
            BTreeMap::from([(self.source.stock.uuid(), Some(Value::Decimal(value.into())))])
        };
        let (table, row) = (self.source.collection.uuid(), self.source.row.uuid());
        let current = self.records.get(&self.owner, table, row).await.unwrap();
        let raised = self
            .records
            .patch(&self.owner, None, table, row, current.revision, edit("3"))
            .await
            .unwrap();
        let lowered = self
            .records
            .patch(&self.owner, None, table, row, raised.revision, edit("2"))
            .await
            .unwrap();
        let mut tx = begin(&self.f, self.f.home).await;
        let (event, approval): (Uuid, Option<Uuid>) = sqlx::query_as(
            "SELECT event_id, approval_id FROM core.record_crossings \
             WHERE household_id = $1 AND binding_id = $2 AND revision = $3",
        )
        .bind(self.f.home)
        .bind(self.binding)
        .bind(lowered.revision)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        self.enqueue_at(event, approval.unwrap(), lowered.revision, "{}")
            .await
    }

    async fn enqueue_at(&self, event: Uuid, approval: Uuid, revision: i64, payload: &str) -> JobId {
        let id = EventId::from_uuid(event).unwrap();
        let origin = (self.f.home, event, CONSUMER, Some(approval));
        let row = self.source.row.clone();
        let matched = RecordMatch::mint_with_origin(self.binding, 1, row, revision, origin);
        let scope = TxScope::for_event(self.f.home, id.to_string());
        let mut delivery = DeliveryTx::household(begin(&self.f, self.f.home).await, scope);
        delivery.set_automation_parent(Some(event));
        assert!(delivery.attach_record_matches(vec![matched.clone()]));
        let job = service()
            .enqueue_matched(&mut delivery, &matched, later(payload))
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();
        job
    }

    /// An ordinary job of the same kind and parent in `household`, with no execution.
    pub(crate) async fn enqueue_ordinary(&self, household: HouseholdId) -> JobId {
        let mut tx = begin(&self.f, household).await;
        tx.set_automation_parent(Some(self.event));
        let job = service().enqueue(&mut tx, later("{}")).await.unwrap();
        tx.commit().await.unwrap();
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

    /// Holds the lock the action takes after every host check, so a dispatch stops there
    /// with all of them held and its write still to come.
    pub(crate) async fn stop_before_write(&self) -> (HouseholdTx, i32) {
        let key = self.key().await;
        let mut guard = begin(&self.f, self.f.home).await;
        sqlx::query(
            "SELECT pg_advisory_xact_lock( \
               hashtextextended('tasks/action/' || $1::text || ':' || $2, 0))",
        )
        .bind(self.f.home)
        .bind(key)
        .execute(guard.conn())
        .await
        .unwrap();
        let pid = pid(guard.conn()).await;
        (guard, pid)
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
    for kind in self::kinds(&sent) {
        kinds.register(MODULE, kind);
    }
    ModuleJobs::new(MODULE, Arc::new(kinds))
}

fn later(payload: &str) -> EnqueueRequest {
    let kind = if payload.contains("slow") {
        SLOW_KIND
    } else {
        KIND
    };
    EnqueueRequest::new(kind, payload).run_at(OffsetDateTime::now_utc() + Span::hours(1))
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

pub(crate) async fn pid(conn: &mut PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
        .unwrap()
}

/// Waits until `expected` backends wait, directly or not, for `blocker`.
pub(crate) async fn wait_until_blocked(
    conn: &mut PgConnection,
    blocker: i32,
    expected: usize,
) -> Vec<i32> {
    let wait = async {
        loop {
            let waiting: Vec<i32> = sqlx::query_scalar(
                "WITH RECURSIVE blocked(pid) AS ( \
                 SELECT $1::int UNION SELECT l.pid FROM pg_locks l \
                 JOIN blocked b ON b.pid = ANY(pg_blocking_pids(l.pid)) \
                 WHERE NOT l.granted) SELECT pid FROM blocked WHERE pid <> $1 ORDER BY pid",
            )
            .bind(blocker)
            .fetch_all(&mut *conn)
            .await
            .unwrap();
            if waiting.len() == expected {
                return waiting;
            }
            assert!(waiting.len() < expected, "unexpected blocked: {waiting:?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let waited = tokio::time::timeout(PATIENCE, wait).await;
    waited.unwrap()
}
