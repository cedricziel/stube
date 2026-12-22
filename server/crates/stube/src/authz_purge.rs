//! Removing the authorization data of a purged module (authorization D17, task 14.1).
//!
//! The delivery of `dev.stube.core.module.purged` only enqueues; the instance job removes
//! in batches. It removes only what was written up to the purge: the owner may turn the
//! module on again before the job runs.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_authz::http::ApiHandle;
use stube_jobs::{KindRegistry, enqueue_instance_in};
use stube_sdk::db::sqlx;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, SubscriberScope,
};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::{BoxFuture, CORE_ID, Contributions, HouseholdId, ModuleError, Problem, TxScope};
use time::OffsetDateTime;

/// The instance job that removes a purged module's authorization data.
pub const KIND: &str = "core.authz-module-purge";
/// The subscriber that enqueues it.
pub const SUBSCRIBER: &str = "core.authz-module-purge";

#[derive(Serialize, Deserialize)]
struct Payload {
    household: HouseholdId,
    module: String,
    #[serde(with = "time::serde::rfc3339")]
    before: OffsetDateTime,
}

/// Contributes the subscriber and the job, removing through `authz`.
pub fn contribute(
    authz: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let authz = authz.clone();
    move |contributions| {
        // Never dead-lettered (R69): what it leaves behind would stay for good.
        let job = JobKind::new(KIND, Arc::new(Remove(authz.clone())))
            .lease(Duration::from_secs(300))
            .max_attempts(i32::MAX.unsigned_abs());
        // What the delivery enqueues by: the kind alone.
        let mut kinds = KindRegistry::default();
        kinds.register(CORE_ID, job.clone());
        contributions.add(job);
        contributions.add(
            EventSubscriber::new(
                SUBSCRIBER,
                ["dev.stube.core.module.purged"],
                Arc::new(Enqueue(kinds)),
            )
            .scope(SubscriberScope::Instance),
        );
        Ok(())
    }
}

struct Enqueue(KindRegistry);

impl std::fmt::Debug for Enqueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enqueue").finish_non_exhaustive()
    }
}

impl EventHandler for Enqueue {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(module) = event.data.get("module").and_then(|module| module.as_str()) else {
                return Err(code("payload-invalid"));
            };
            // The database's time of the purge, the clock that stamps the tuples.
            let before: OffsetDateTime =
                sqlx::query_scalar("SELECT created_at FROM core.events WHERE id = $1")
                    .bind(event.id.uuid())
                    .fetch_one(tx.conn())
                    .await
                    .map_err(|_| code("database-error"))?;
            let payload = serde_json::to_string(&Payload {
                household: event.household,
                module: module.to_owned(),
                before,
            })
            .map_err(|_| code("payload-invalid"))?;
            // Per module and event: each purge has its own cutoff and needs its own job.
            let key = format!(
                "authz-purge:{}:{module}:{}",
                event.household,
                event.id.uuid()
            );
            enqueue_instance_in(
                tx.conn(),
                &self.0,
                EnqueueRequest::new(KIND, payload).dedup_key(key),
            )
            .await
            .map(|_| ())
            .map_err(|_| code("enqueue-failed"))
        })
    }
}

struct Remove(ApiHandle);

impl Remove {
    async fn run(&self, payload: &Payload) -> Result<(), Problem> {
        let scope = TxScope::for_job(payload.household, KIND);
        while self
            .0
            .purge_module_batch(&scope, &payload.module, payload.before)
            .await?
            > 0
        {}
        Ok(())
    }
}

impl JobHandler for Remove {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let remove = Self(self.0.clone());
        Box::pin(async move {
            // Only the core's delivery enqueues this, as an instance job.
            let payload = serde_json::from_str::<Payload>(&payload);
            let (Ok(payload), None) = (payload, job.scope()) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            match remove.run(&payload).await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(
                        module = payload.module,
                        problem = %problem.type_uri(),
                        "removing a purged module's tuples failed"
                    );
                    JobOutcome::Retry {
                        after: None,
                        code: code("purge-failed"),
                    }
                }
            }
        })
    }
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}
