//! Releasing the blob references of a purged module (blob-storage design 11, task 15.3).
//!
//! The delivery of `dev.stube.core.module.purged` only enqueues; the instance job
//! releases in batches. It releases only what was written up to the purge: the owner may
//! turn the module on again before the job runs.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_blobs::api::BlobsApiHandle;
use stube_jobs::{KindRegistry, enqueue_instance_in};
use stube_sdk::db::sqlx;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, SubscriberScope,
};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::{BoxFuture, CORE_ID, Contributions, HouseholdId, ModuleError, Problem, TxScope};
use time::OffsetDateTime;

/// The instance job that releases blob references.
pub const BLOB_PURGE_JOB: &str = "core.blobs.purge-household";
/// The subscriber that enqueues it for a purged module.
pub const SUBSCRIBER: &str = "core.blobs-module-purged";

#[derive(Serialize, Deserialize)]
struct Payload {
    household: HouseholdId,
    module: String,
    #[serde(with = "time::serde::rfc3339")]
    before: OffsetDateTime,
}

/// Contributes the subscriber and the job, releasing through `blobs`.
pub fn contribute(
    blobs: &BlobsApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let blobs = blobs.clone();
    move |contributions| {
        // Never dead-lettered (R69): what it leaves behind would stay for good.
        let job = JobKind::new(BLOB_PURGE_JOB, Arc::new(Release(blobs.clone())))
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
            // The database's time of the purge, the clock that stamps the references.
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
            // Per event: a later purge has a later cutoff and needs its own job.
            let key = format!(
                "blobs-purge:{}:{module}:{}",
                event.household,
                event.id.uuid()
            );
            enqueue_instance_in(
                tx.conn(),
                &self.0,
                EnqueueRequest::new(BLOB_PURGE_JOB, payload).dedup_key(key),
            )
            .await
            .map(|_| ())
            .map_err(|_| code("enqueue-failed"))
        })
    }
}

struct Release(BlobsApiHandle);

impl Release {
    async fn run(&self, payload: &Payload) -> Result<(), Problem> {
        let scope = TxScope::for_job(payload.household, BLOB_PURGE_JOB);
        while self
            .0
            .release_module_batch(&scope, &payload.module, payload.before)
            .await?
            > 0
        {}
        Ok(())
    }
}

impl JobHandler for Release {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let release = Self(self.0.clone());
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<Payload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            // Only the core's delivery enqueues this, as an instance job.
            if job.scope().is_some() {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            }
            match release.run(&payload).await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(
                        module = payload.module,
                        problem = %problem.type_uri(),
                        "releasing a purged module's blobs failed"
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
