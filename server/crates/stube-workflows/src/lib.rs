//! Owner-only personal workflow rules for household actions.

mod rules;
mod runs;

use std::sync::{Arc, OnceLock};

use stube_sdk::{
    Actor, BoxFuture, Capability, Contributions, DeliveryTx, EnqueueRequest, ErrorCode,
    EventEnvelope, EventHandler, EventSubscriber, ExportFormat, ExportSink, ExportTarget, Exporter,
    GlobalId, HouseholdId, JobCtx, JobError, JobHandler, JobKind, JobOutcome, Manifest, Migration,
    Module, ModuleCtx, ModuleError, ObjectResolver, ObjectSummary, Problem, TxScope,
    actions::ActionError,
    authz::{AuthzTypeDef, ObjectRef, SubjectType as S},
    db::sqlx::{self, AssertSqlSafe},
    mcp::ToolCallCtx,
    settings::SettingsSchema,
    surface::{ClientSurface, NavEntry},
};
use uuid::Uuid;

const MODULE: &str = "workflows";
const READ_SCOPE: &str = "workflows:read";
const FORMATS: &[ExportFormat] = &[ExportFormat::new("json", "RFC 8259", "json")];
const NOTE: &str = "Workflow rules are private to their owner and are not part of a household \
export. Each member can export their own under their account.\n";
const UPDATED: &str = "dev.stube.records.record.updated";
const ACCOUNT_DELETED: &str = "dev.stube.core.account.deleted";
const DEPARTED: &str = "workflows.departed";
const PANTRY: &str = "workflows.pantry";
const PURCHASE: &str = "workflows.purchase";
const ACTION: &str = "tasks.add-shopping-item";
const PURCHASE_ATTEMPTS: u32 = 5;

/// The personal Workflows module.
#[derive(Debug, Default, Clone)]
pub struct Workflows(Arc<OnceLock<ModuleCtx>>);

fn code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

fn rule_type() -> AuthzTypeDef {
    AuthzTypeDef::new("rule")
        .relation("owner", [S::ACCOUNT])
        .permission("view", ["owner"])
        .permission("manage", ["owner"])
        .visibility("view")
}

impl Module for Workflows {
    fn manifest(&self) -> Manifest {
        Manifest::new(MODULE, env!("CARGO_PKG_VERSION"))
            .contract("^1.64")
            .default_enabled(false)
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Events,
                Capability::Jobs,
                Capability::Mcp,
                Capability::RecordComparisons,
            ])
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.0
                .set(ctx)
                .map_err(|_| ModuleError("Workflows already started".into()))
        })
    }

    fn worker_context_ready(&self, ctx: ModuleCtx) -> Result<(), ModuleError> {
        let _ = self.0.set(ctx);
        Ok(())
    }

    fn migrations(&self) -> &'static [Migration] {
        &[
            Migration {
                version: 1,
                name: "rules",
                sql: include_str!("../migrations/0001_rules.sql"),
            },
            Migration {
                version: 2,
                name: "runs",
                sql: include_str!("../migrations/0002_runs.sql"),
            },
            Migration {
                version: 3,
                name: "run_uncertain",
                sql: include_str!("../migrations/0003_run_uncertain.sql"),
            },
            Migration {
                version: 4,
                name: "rule_sources",
                sql: include_str!("../migrations/0004_rule_sources.sql"),
            },
            Migration {
                version: 5,
                name: "run_sources",
                sql: include_str!("../migrations/0005_run_sources.sql"),
            },
            Migration {
                version: 6,
                name: "run_retries",
                sql: include_str!("../migrations/0006_run_retries.sql"),
            },
        ]
    }

    fn call_tool<'a>(
        &'a self,
        call: &'a dyn ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            let ctx = self
                .0
                .get()
                .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::Internal))?;
            match action {
                "list_runs" | "get_run" | "retry_run" => runs::call(ctx, call, action, args).await,
                _ => rules::call(ctx, call, action, args).await,
            }
        })
    }

    fn call_target<'a>(
        &'a self,
        _call: &'a dyn ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            if action != "enable" {
                return None;
            }
            rules::enable_target(args)
        })
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(rule_type());
        out.add::<Box<dyn ObjectResolver>>(Box::new(RuleResolver));
        out.add::<Box<dyn Exporter>>(Box::new(self.clone()));
        out.add(
            EventSubscriber::new(PANTRY, [UPDATED], Arc::new(Pantry(self.0.clone())))
                .record_matches(),
        );
        out.add(EventSubscriber::new(
            DEPARTED,
            [ACCOUNT_DELETED],
            Arc::new(Departed(self.0.clone())),
        ));
        out.add(
            JobKind::new(PURCHASE, Arc::new(Purchase(self.0.clone())))
                .max_attempts(PURCHASE_ATTEMPTS),
        );
        let empty = serde_json::json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        });
        out.add(SettingsSchema::new(empty.clone(), empty));
        out.add(stube_web_embed::bundle!("web/dist"));
        out.add(
            ClientSurface::new()
                .nav_entry(NavEntry::new("Workflows", "play").named("de", "Abläufe"))
                .route("/workflows")
                .route("/workflows/new")
                .route("/workflows/rule/{id}/edit")
                .route("/workflows/rule/{id}/history"),
        );
        rules::contribute(out)?;
        runs::contribute(out)?;
        Ok(())
    }
}

fn event_revision(ev: &EventEnvelope) -> Option<i64> {
    if ev.snapshot
        || ev.type_ != UPDATED
        || ev.module != "records"
        || ev.subject.type_name() != "record"
    {
        return None;
    }
    let revision = ev.data.get("revision")?.as_i64()?;
    (revision > 0 && ev.subject_version == Some(revision)).then_some(revision)
}

struct Pantry(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Pantry {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(home) = delivery.household_scope().map(TxScope::household) else {
                return Ok(());
            };
            if ev.household != home {
                return Ok(());
            }
            let Some(revision) = event_revision(ev) else {
                return Ok(());
            };
            let matches: Vec<_> = delivery
                .record_matches()
                .iter()
                .filter(|m| {
                    m.generation() > 0 && m.revision() == revision && m.row() == &ev.subject
                })
                .cloned()
                .collect();
            if matches.is_empty() {
                return Ok(());
            }
            let ctx = self.0.get().ok_or_else(|| code("unavailable"))?;
            let jobs = ctx.jobs().map_err(|_| code("jobs-unavailable"))?;
            for matched in matches {
                let rule: Option<(Uuid, Option<String>, String)> = sqlx::query_as(
                    "SELECT id, collection_id, list_id FROM m_workflows.rules \
                     WHERE household_id = $1 AND binding_id = $2 \
                       AND generation = $3 AND enabled FOR SHARE",
                )
                .bind(home)
                .bind(matched.binding())
                .bind(matched.generation())
                .fetch_optional(delivery.conn())
                .await
                .map_err(|_| code("handoff-failed"))?;
                let Some((rule_id, collection, list)) = rule else {
                    continue;
                };
                let (collection_id, list_id) = match collection {
                    Some(collection) => (Some(collection), Some(list)),
                    None => (None, None),
                };
                let run_id = Uuid::now_v7();
                let inserted: Option<Uuid> = sqlx::query_scalar(
                    "INSERT INTO m_workflows.runs \
                     (household_id, id, rule_id, generation, row_id, revision, action, \
                      collection_id, list_id) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
                     ON CONFLICT (household_id, rule_id, generation, row_id, revision, action) \
                     DO NOTHING RETURNING id",
                )
                .bind(home)
                .bind(run_id)
                .bind(rule_id)
                .bind(matched.generation())
                .bind(matched.row().uuid())
                .bind(matched.revision())
                .bind(ACTION)
                .bind(collection_id)
                .bind(list_id)
                .fetch_optional(delivery.conn())
                .await
                .map_err(|_| code("handoff-failed"))?;
                if inserted.is_none() {
                    continue;
                }
                let payload = serde_json::json!({"run_id": run_id.to_string()}).to_string();
                match jobs
                    .enqueue_matched(delivery, &matched, EnqueueRequest::new(PURCHASE, payload))
                    .await
                {
                    Ok(job) => {
                        sqlx::query(
                            "UPDATE m_workflows.runs SET job_id = $3 \
                             WHERE household_id = $1 AND id = $2",
                        )
                        .bind(home)
                        .bind(run_id)
                        .bind(job.uuid())
                        .execute(delivery.conn())
                        .await
                        .map_err(|_| code("handoff-failed"))?;
                    }
                    Err(JobError::Forbidden) => {
                        sqlx::query(
                            "DELETE FROM m_workflows.runs \
                             WHERE household_id = $1 AND id = $2",
                        )
                        .bind(home)
                        .bind(run_id)
                        .execute(delivery.conn())
                        .await
                        .map_err(|_| code("handoff-failed"))?;
                    }
                    Err(_) => return Err(code("handoff-failed")),
                }
            }
            Ok(())
        })
    }
}

struct Departed(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Departed {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(scope) = delivery.household_scope().cloned() else {
                return Ok(());
            };
            if ev.household != scope.household() {
                return Ok(());
            }
            let Some(account) = ev
                .data
                .get("account")
                .and_then(serde_json::Value::as_str)
                .and_then(|text| text.parse::<GlobalId>().ok())
                .map(|id| id.uuid())
            else {
                return Err(code("payload-invalid"));
            };
            let ctx = self.0.get().ok_or_else(|| code("unavailable"))?;
            let Some(tx) = delivery.household_tx() else {
                return Err(code("wrong-scope"));
            };
            let authz = ctx.authz().map_err(|_| code("unavailable"))?;
            let rules: Vec<Uuid> = sqlx::query_scalar(
                "DELETE FROM m_workflows.rules \
                 WHERE household_id = $1 AND owner_account_id = $2 RETURNING id",
            )
            .bind(scope.household())
            .bind(account)
            .fetch_all(tx.conn())
            .await
            .map_err(|_| code("purge-failed"))?;
            for rule in rules {
                authz
                    .remove_object_scoped(tx, &scope, &ObjectRef::new("workflows/rule", rule))
                    .await
                    .map_err(|_| code("purge-failed"))?;
            }
            Ok(())
        })
    }
}

fn payload_run_id(payload: &str) -> Option<Uuid> {
    let value: serde_json::Value = serde_json::from_str(payload).ok()?;
    let object = value.as_object()?;
    if object.len() != 1 {
        return None;
    }
    object.get("run_id")?.as_str()?.parse().ok()
}

fn unavailable() -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: code("unavailable"),
    }
}

fn permanent(slug: &'static str) -> JobOutcome {
    JobOutcome::Permanent { code: code(slug) }
}

async fn set_run(
    conn: &mut sqlx::PgConnection,
    household: HouseholdId,
    run_id: Uuid,
    retries: i32,
    status: &'static str,
    uncertain: Option<bool>,
    refused: Option<bool>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE m_workflows.runs SET status = $3, \
                uncertain = CASE WHEN $4::boolean IS NULL THEN uncertain ELSE $4 END, \
                refused = CASE WHEN $5::boolean IS NULL THEN refused ELSE $5 END, \
                updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND retries = $6 \
           AND (status IN ('pending', 'running') OR $3 = 'succeeded')",
    )
    .bind(household)
    .bind(run_id)
    .bind(status)
    .bind(uncertain)
    .bind(refused)
    .bind(retries)
    .execute(conn)
    .await?;
    Ok(())
}

enum Opened {
    Dispatch { retries: i32 },
    Done(JobOutcome),
}

async fn open_run(module: &ModuleCtx, scope: &TxScope, run_id: Uuid) -> Result<Opened, Problem> {
    let home = scope.household();
    let mut tx = module.begin(scope).await?;
    let rule_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT rule_id FROM m_workflows.runs WHERE household_id = $1 AND id = $2",
    )
    .bind(home)
    .bind(run_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(rule_id) = rule_id else {
        return Ok(Opened::Done(permanent("run-not-found")));
    };
    let rule: Option<(bool, i64)> = sqlx::query_as(
        "SELECT enabled, generation FROM m_workflows.rules \
         WHERE household_id = $1 AND id = $2 FOR SHARE",
    )
    .bind(home)
    .bind(rule_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let run: Option<(String, bool, i32, Uuid, i64)> = sqlx::query_as(
        "SELECT status, uncertain, retries, rule_id, generation FROM m_workflows.runs \
         WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(home)
    .bind(run_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((status, stored_uncertain, retries, locked_rule_id, generation)) = run else {
        return Ok(Opened::Done(permanent("run-not-found")));
    };
    if status == "succeeded" {
        return Ok(Opened::Done(JobOutcome::Done));
    }
    if let Some(slug) = match status.as_str() {
        "failed" => Some("failed"),
        "cancelled" => Some("cancelled"),
        "stopped" => Some("stopped"),
        _ => None,
    } {
        return Ok(Opened::Done(permanent(slug)));
    }
    let prior_started = status == "running";
    let kept_uncertain = stored_uncertain || prior_started;
    let cancelled = rule.is_none_or(|(enabled, rule_generation)| {
        !enabled || rule_generation != generation || locked_rule_id != rule_id
    });
    if cancelled {
        set_run(
            tx.conn(),
            home,
            run_id,
            retries,
            "cancelled",
            Some(kept_uncertain),
            None,
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        return Ok(Opened::Done(permanent("cancelled")));
    }
    // A retry can only start this Job after it ends, so a newer retry count
    // cannot appear while this transaction holds the run row. The remaining gap
    // is an attempt that stalled between its claim and this read: it sees the
    // new number. The worst result is a run shown as failed that can be retried
    // again, never a second item.
    set_run(
        tx.conn(),
        home,
        run_id,
        retries,
        "running",
        Some(kept_uncertain),
        None,
    )
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(Opened::Dispatch { retries })
}

async fn save_run(
    module: &ModuleCtx,
    scope: &TxScope,
    run_id: Uuid,
    retries: i32,
    status: &'static str,
    uncertain: Option<bool>,
    refused: Option<bool>,
) -> Result<(), Problem> {
    let mut tx = module.begin(scope).await?;
    set_run(
        tx.conn(),
        scope.household(),
        run_id,
        retries,
        status,
        uncertain,
        refused,
    )
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await
}

async fn settle(
    module: &ModuleCtx,
    scope: &TxScope,
    run_id: Uuid,
    retries: i32,
    attempt: u32,
    answer: Result<(), ActionError>,
) -> Result<JobOutcome, Problem> {
    let (status, uncertain, refused, outcome) = match answer {
        Ok(()) => ("succeeded", Some(false), Some(false), JobOutcome::Done),
        Err(ActionError::Unavailable) if attempt >= PURCHASE_ATTEMPTS => {
            ("failed", Some(true), Some(false), permanent("unavailable"))
        }
        Err(ActionError::Unavailable) => return Ok(unavailable()),
        Err(error @ (ActionError::Stopped | ActionError::Forbidden | ActionError::NotFound)) => {
            ("stopped", None, Some(true), permanent(error.code()))
        }
        Err(ActionError::InvalidInput) => ("failed", None, Some(true), permanent("invalid-input")),
        Err(_) => ("failed", None, Some(true), permanent("failed")),
    };
    let saved = save_run(module, scope, run_id, retries, status, uncertain, refused).await;
    match saved {
        Ok(()) => Ok(outcome),
        Err(error) if matches!(&outcome, JobOutcome::Permanent { .. }) => {
            tracing::warn!(
                run.id = %run_id,
                status,
                problem = %error.type_uri(),
                "saving the workflow run outcome failed"
            );
            Ok(outcome)
        }
        Err(error) => Err(error),
    }
}

struct Purchase(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for Purchase {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let module = self.0.clone();
        Box::pin(async move {
            let Some(run_id) = payload_run_id(&payload) else {
                return permanent("payload-invalid");
            };
            let Some(scope) = ctx.scope() else {
                return permanent("forbidden");
            };
            let Some(module) = module.get().cloned() else {
                return unavailable();
            };
            let outcome = match open_run(&module, &scope, run_id).await {
                Ok(Opened::Done(outcome)) => Ok(outcome),
                Ok(Opened::Dispatch { retries }) => {
                    let answer = ctx.dispatch_action().await;
                    settle(&module, &scope, run_id, retries, ctx.attempt(), answer).await
                }
                Err(error) => Err(error),
            };
            match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
                    tracing::warn!(
                        job.id = %ctx.job_id(),
                        status = error.status().as_u16(),
                        problem = %error.type_uri(),
                        "workflow purchase attempt failed transiently"
                    );
                    unavailable()
                }
            }
        })
    }
}

struct RuleResolver;

impl ObjectResolver for RuleResolver {
    fn object_type(&self) -> &'static str {
        "workflows/rule"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let Actor::Principal(caller) = scope.actor() else {
                return Ok(Vec::new());
            };
            if !caller.scopes().has(READ_SCOPE) {
                return Ok(Vec::new());
            }
            let Some(account) = caller.account_id() else {
                return Ok(Vec::new());
            };
            let wanted: Vec<Uuid> = ids
                .iter()
                .filter(|id| id.module() == MODULE && id.type_name() == "rule")
                .map(GlobalId::uuid)
                .collect();
            if wanted.is_empty() {
                return Ok(Vec::new());
            }
            let enabled = ctx
                .household_modules()
                .enabled_set(scope.household())
                .await?;
            let mut tx = ctx.begin(scope).await?;
            let query = format!(
                "SELECT {} FROM rules \
                 WHERE id = ANY($1) AND owner_account_id = $2 ORDER BY id",
                rules::RULE_COLUMNS
            );
            let rows: Vec<rules::RuleRow> = sqlx::query_as(AssertSqlSafe(query))
                .bind(&wanted)
                .bind(account.uuid())
                .fetch_all(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
            if rows.is_empty() {
                tx.commit().await?;
                return Ok(Vec::new());
            }
            let objects: Vec<ObjectRef> = rows
                .iter()
                .map(|row| ObjectRef::new("workflows/rule", row.id))
                .collect();
            let owned = ctx
                .authz()?
                .check_batch(&mut tx, caller, "manage", &objects)
                .await?;
            let kept: Vec<rules::RuleRow> = rows
                .into_iter()
                .zip(owned)
                .filter_map(|(row, owned)| owned.then_some(row))
                .collect();
            let available =
                rules::availability(ctx, &mut tx, rules::Viewer::Actor(caller), &enabled, &kept)
                    .await?;
            tx.commit().await?;
            kept.into_iter()
                .zip(available)
                .map(|(row, available)| {
                    let global = GlobalId::from_parts(MODULE, "rule", row.id)
                        .map_err(|error| Problem::internal(&error))?;
                    let title = if available {
                        row.label
                    } else {
                        "Workflow rule".to_owned()
                    };
                    Ok(ObjectSummary::new(
                        global,
                        "workflows/rule",
                        title,
                        "list",
                        row.updated_at,
                        "/workflows",
                    ))
                })
                .collect()
        })
    }
}

impl Exporter for Workflows {
    fn formats(&self) -> &'static [ExportFormat] {
        FORMATS
    }

    fn export<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        target: ExportTarget,
        out: &'a mut dyn ExportSink,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            match target {
                ExportTarget::Household => {
                    out.file("workflows/private.txt")
                        .await?
                        .write_all(NOTE.as_bytes())?;
                }
                ExportTarget::Account(account) => {
                    rules::export_account(ctx, scope, account, out).await?;
                }
                _ => {}
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stube_sdk::ctx::{MissingService, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::{CoreProblem, HouseholdTx, Module, TxSource};
    use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};

    struct FailingTx;

    impl TxSource for FailingTx {
        fn begin<'a>(&'a self, _: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) })
        }
    }

    fn failing_context() -> Result<ModuleCtx, MissingService> {
        let manifest = Workflows::default().manifest();
        ModuleCtxBuilder::new(
            &manifest,
            serde_json::json!({}),
            ModuleMetrics::new(MODULE, Arc::new(SharedMetrics::default())),
        )
        .tx_source(Arc::new(FailingTx))
        .service::<()>(Capability::Authz, Arc::new(()))
        .service::<()>(Capability::Events, Arc::new(()))
        .service::<()>(Capability::Jobs, Arc::new(()))
        .service::<()>(Capability::Mcp, Arc::new(()))
        .service::<()>(Capability::RecordComparisons, Arc::new(()))
        .sealer(Arc::new(NoSealer))
        .household_modules(Arc::new(AllModulesOn))
        .cursors(Arc::new(NoCursors))
        .build()
    }

    #[tokio::test]
    async fn refused_run_stays_permanent_when_saving_cannot_open_the_transaction()
    -> Result<(), MissingService> {
        let ctx = failing_context()?;
        let scope = TxScope::for_job(HouseholdId::new(), "workflows.purchase");
        let outcome = settle(
            &ctx,
            &scope,
            Uuid::now_v7(),
            0,
            1,
            Err(ActionError::Stopped),
        )
        .await;
        assert_eq!(outcome.ok(), Some(permanent("stopped")));
        Ok(())
    }
}
