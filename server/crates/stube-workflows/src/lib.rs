//! Owner-only personal workflow rules for household actions.

use std::sync::{Arc, OnceLock};

use stube_sdk::{
    Actor, BoxFuture, Capability, Contributions, DeliveryTx, EnqueueRequest, ErrorCode,
    EventEnvelope, EventHandler, EventSubscriber, ExportFormat, ExportSink, ExportTarget, Exporter,
    GlobalId, HouseholdId, JobCtx, JobError, JobHandler, JobKind, JobOutcome, Manifest, Migration,
    Module, ModuleCtx, ModuleError, ObjectResolver, ObjectSummary, Problem, TxScope,
    actions::ActionError,
    authz::{AuthzTypeDef, MAX_BATCH, ObjectRef, SubjectType as S},
    db::sqlx,
    settings::SettingsSchema,
    time::OffsetDateTime,
};
use uuid::Uuid;

const MODULE: &str = "workflows";
const READ_SCOPE: &str = "workflows:read";
const FORMATS: &[ExportFormat] = &[ExportFormat::new("json", "RFC 8259", "json")];
const NOTE: &str = "Workflow rules are private to their owner and are not part of a household \
export. Each member can export their own under their account.\n";
const UPDATED: &str = "dev.stube.records.record.updated";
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
            .contract("^1.57")
            .default_enabled(false)
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Events,
                Capability::Jobs,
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
        ]
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(rule_type());
        out.add::<Box<dyn ObjectResolver>>(Box::new(RuleResolver));
        out.add::<Box<dyn Exporter>>(Box::new(self.clone()));
        out.add(
            EventSubscriber::new(PANTRY, [UPDATED], Arc::new(Pantry(self.0.clone())))
                .record_matches(),
        );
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
                let rule: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM m_workflows.rules \
                     WHERE household_id = $1 AND binding_id = $2 \
                       AND generation = $3 AND enabled FOR SHARE",
                )
                .bind(home)
                .bind(matched.binding())
                .bind(matched.generation())
                .fetch_optional(delivery.conn())
                .await
                .map_err(|_| code("handoff-failed"))?;
                let Some(rule_id) = rule else {
                    continue;
                };
                let run_id = Uuid::now_v7();
                let inserted: Option<Uuid> = sqlx::query_scalar(
                    "INSERT INTO m_workflows.runs \
                     (household_id, id, rule_id, generation, row_id, revision, action) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7) \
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
                    Ok(_) => {}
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
    status: &'static str,
    uncertain: Option<bool>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE m_workflows.runs SET status = $3, \
                uncertain = CASE WHEN $4::boolean IS NULL THEN uncertain ELSE $4 END, \
                updated_at = now() \
         WHERE household_id = $1 AND id = $2 \
           AND (status IN ('pending', 'running') OR $3 = 'succeeded')",
    )
    .bind(household)
    .bind(run_id)
    .bind(status)
    .bind(uncertain)
    .execute(conn)
    .await?;
    Ok(())
}

enum Opened {
    Dispatch,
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
    let run: Option<(String, Uuid, i64)> = sqlx::query_as(
        "SELECT status, rule_id, generation FROM m_workflows.runs \
         WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(home)
    .bind(run_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((status, locked_rule_id, generation)) = run else {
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
    let cancelled = rule.is_none_or(|(enabled, rule_generation)| {
        !enabled || rule_generation != generation || locked_rule_id != rule_id
    });
    if cancelled {
        set_run(tx.conn(), home, run_id, "cancelled", Some(prior_started))
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        return Ok(Opened::Done(permanent("cancelled")));
    }
    set_run(tx.conn(), home, run_id, "running", Some(prior_started))
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(Opened::Dispatch)
}

async fn save_run(
    module: &ModuleCtx,
    scope: &TxScope,
    run_id: Uuid,
    status: &'static str,
    uncertain: Option<bool>,
) -> Result<(), Problem> {
    let mut tx = module.begin(scope).await?;
    set_run(tx.conn(), scope.household(), run_id, status, uncertain)
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await
}

async fn settle(
    module: &ModuleCtx,
    scope: &TxScope,
    run_id: Uuid,
    attempt: u32,
    answer: Result<(), ActionError>,
) -> Result<JobOutcome, Problem> {
    let (status, uncertain, outcome) = match answer {
        Ok(()) => ("succeeded", Some(false), JobOutcome::Done),
        Err(ActionError::Unavailable) if attempt >= PURCHASE_ATTEMPTS => {
            ("failed", Some(true), permanent("unavailable"))
        }
        Err(ActionError::Unavailable) => return Ok(unavailable()),
        Err(error @ (ActionError::Stopped | ActionError::Forbidden | ActionError::NotFound)) => {
            ("stopped", None, permanent(error.code()))
        }
        Err(ActionError::InvalidInput) => ("failed", None, permanent("invalid-input")),
        Err(_) => ("failed", None, permanent("failed")),
    };
    let saved = save_run(module, scope, run_id, status, uncertain).await;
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
                Ok(Opened::Dispatch) => {
                    let answer = ctx.dispatch_action().await;
                    settle(&module, &scope, run_id, ctx.attempt(), answer).await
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
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
                "SELECT id, label, updated_at FROM rules \
                 WHERE id = ANY($1) AND owner_account_id = $2 ORDER BY id",
            )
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
                .map(|(id, _, _)| ObjectRef::new("workflows/rule", *id))
                .collect();
            let owned = ctx
                .authz()?
                .check_batch(&mut tx, caller, "manage", &objects)
                .await?;
            tx.commit().await?;
            rows.into_iter()
                .zip(owned)
                .filter(|(_, owned)| *owned)
                .map(|((id, label, updated_at), _)| {
                    let global = GlobalId::from_parts(MODULE, "rule", id)
                        .map_err(|error| Problem::internal(&error))?;
                    Ok(ObjectSummary::new(
                        global,
                        "workflows/rule",
                        label,
                        "list",
                        updated_at,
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
                    let limit =
                        i64::try_from(MAX_BATCH).map_err(|error| Problem::internal(&error))?;
                    let mut after: Option<Uuid> = None;
                    loop {
                        let mut tx = ctx.begin(scope).await?;
                        let rows: Vec<(Uuid, String, String, bool, i64)> = sqlx::query_as(
                            "SELECT id, label, list_id, enabled, revision FROM rules \
                             WHERE owner_account_id = $1 \
                             AND ($2::uuid IS NULL OR id > $2) \
                             ORDER BY id LIMIT $3",
                        )
                        .bind(account.uuid())
                        .bind(after)
                        .bind(limit)
                        .fetch_all(tx.conn())
                        .await
                        .map_err(|error| Problem::internal(&error))?;
                        let Some(last_id) = rows.last().map(|(id, ..)| *id) else {
                            tx.commit().await?;
                            break;
                        };
                        let objects: Vec<ObjectRef> = rows
                            .iter()
                            .map(|(id, ..)| ObjectRef::new("workflows/rule", *id))
                            .collect();
                        let owned = ctx
                            .authz()?
                            .check_batch_as(&mut tx, account, "manage", &objects)
                            .await?;
                        tx.commit().await?;
                        after = Some(last_id);
                        for ((id, label, list_id, enabled, revision), _) in
                            rows.into_iter().zip(owned).filter(|(_, owned)| *owned)
                        {
                            let rule = serde_json::json!({
                                "id": id.to_string(),
                                "label": label,
                                "list_id": list_id,
                                "enabled": enabled,
                                "revision": revision,
                            });
                            let bytes = serde_json::to_vec_pretty(&rule)
                                .map_err(|error| Problem::internal(&error))?;
                            out.file(&format!("workflows/rules/{id}.json"))
                                .await?
                                .write_all(&bytes)?;
                        }
                    }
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
        let outcome = settle(&ctx, &scope, Uuid::now_v7(), 1, Err(ActionError::Stopped)).await;
        assert_eq!(outcome.ok(), Some(permanent("stopped")));
        Ok(())
    }
}
