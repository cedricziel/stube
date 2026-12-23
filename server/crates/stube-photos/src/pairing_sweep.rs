//! `photos.pair-sweep`: hands clips that still have an unpaired photo to `photos.pair` (design
//! D3, "Lifecycle").
//!
//! It runs every hour per household and writes nothing itself. It pairs the library that was
//! there before `live_photos_pairing` was turned on, and a group that was once too big to plan.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::{BoxFuture, Contributions, HouseholdTx, ModuleCtx};
use uuid::Uuid;

use crate::PhotosConfig;
use crate::extract::{permanent, retry};
use crate::pairing_job::{classify, enqueue_pair};

const SWEEP_KIND: &str = "photos.pair-sweep";

/// The most clips one job hands on; a longer list continues in another job.
const PAGE: usize = 1024;

#[derive(Debug, Default, Serialize, Deserialize)]
struct SweepPayload {
    /// The last clip of the page before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Uuid>,
}

impl JobPayload for SweepPayload {
    const KIND: &'static str = SWEEP_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(
            SWEEP_KIND,
            Arc::new(SweepJob {
                context,
                page: PAGE,
            }),
        )
        .queue("photos")
        .priority(-1)
        .lease(Duration::from_secs(60))
        .max_attempts(3),
    );
    contributions.add(RecurringJob::new(SWEEP_KIND, SWEEP_KIND, "23 * * * *").per_household());
}

struct SweepJob {
    context: Arc<OnceLock<ModuleCtx>>,
    page: usize,
}

impl JobHandler for SweepJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.context.clone();
        let page = self.page;
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<SweepPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Ok(config) = ctx.config::<PhotosConfig>() else {
                return retry("config-unavailable");
            };
            if !config.live_photos_pairing {
                return JobOutcome::Done;
            }
            match sweep(ctx, &job, payload.after, page).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

async fn sweep(
    ctx: &ModuleCtx,
    job: &JobCtx,
    after: Option<Uuid>,
    page: usize,
) -> Result<(), JobOutcome> {
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let clips = unpaired_clips(&mut tx, after, page)
        .await
        .map_err(|error| classify(&error))?;
    enqueue_pair(ctx, &mut tx, &clips)
        .await
        .map_err(|_| retry("pair-enqueue"))?;
    if clips.len() == page {
        let next = EnqueueRequest::typed(&SweepPayload {
            after: clips.last().copied(),
        })
        .map_err(|_| permanent("payload"))?;
        ctx.jobs()
            .map_err(|_| retry("jobs-unavailable"))?
            .enqueue(&mut tx, next)
            .await
            .map_err(|_| retry("sweep-enqueue"))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))
}

/// Up to `page` unpaired clips after `after`, by id, that share a space and folder and either
/// the identifier or the stem and capture time with a photo that has no clip. `photos.pair`
/// decides: this only has to find everything [`crate::pairing::eligible`] would accept.
async fn unpaired_clips(
    tx: &mut HouseholdTx,
    after: Option<Uuid>,
    page: usize,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "WITH clips AS ( \
           SELECT id, space_id, folder_path, content_identifier, taken_at, duration_ms, \
                  lower(regexp_replace(file_name, '\\.[^.]*$', '')) AS stem \
           FROM m_photos.assets \
           WHERE household_id = $1 AND ($2::uuid IS NULL OR id > $2) \
             AND kind = 'video' AND state = 'ready' AND trashed_at IS NULL \
             AND space_id IS NOT NULL AND file_etag IS NOT NULL AND motion_of IS NULL \
         ), stills AS ( \
           SELECT p.space_id, p.folder_path, p.content_identifier, p.taken_at, \
                  lower(regexp_replace(p.file_name, '\\.[^.]*$', '')) AS stem \
           FROM m_photos.assets p \
           WHERE p.household_id = $1 AND p.kind = 'photo' AND p.state = 'ready' \
             AND p.trashed_at IS NULL \
             AND NOT EXISTS (SELECT 1 FROM m_photos.assets c \
                             WHERE c.household_id = $1 AND c.motion_of = p.id) \
         ) \
         SELECT c.id FROM clips c JOIN stills p USING (space_id, folder_path, content_identifier) \
         UNION \
         SELECT c.id FROM clips c JOIN stills p USING (space_id, folder_path, stem) \
         WHERE c.duration_ms <= 5000 \
           AND abs(extract(epoch FROM c.taken_at - p.taken_at)) < 2.001 \
         ORDER BY 1 LIMIT $3",
    )
    .bind(tx.household())
    .bind(after)
    .bind(i64::try_from(page).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_sdk::HouseholdId;
    use stube_sdk::contributions::collect;
    use stube_sdk::jobs::JobId;

    use super::*;
    use crate::extract::tests::{JobControl, JobsRecorder};
    use crate::pairing_job::tests::context;
    use crate::pairing_plan::tests::{Spec, clip, insert, pair, photo};
    use crate::test_support::{begin, household, migrated};

    async fn run(
        db: &stube_db::Db,
        home: HouseholdId,
        config: serde_json::Value,
        page: usize,
        payload: String,
    ) -> Vec<(String, serde_json::Value)> {
        let jobs = Arc::new(JobsRecorder::default());
        let handler = SweepJob {
            context: context(db, config, jobs.clone()),
            page,
        };
        let job = JobCtx::new(
            JobId::new(),
            SWEEP_KIND,
            Some(home),
            1,
            Arc::new(JobControl),
        );
        assert!(matches!(handler.run(job, payload).await, JobOutcome::Done));
        let queued = jobs.0.lock().unwrap();
        queued
            .iter()
            .map(|request| {
                let payload = serde_json::from_str(&request.payload).unwrap();
                (request.kind.clone(), payload)
            })
            .collect()
    }

    fn on() -> serde_json::Value {
        json!({"live_photos_pairing": true})
    }

    #[test]
    fn pair_sweep_runs_every_hour_for_each_household() {
        let mut registry = stube_sdk::Registry::default();
        for capability in crate::manifest::manifest().capabilities {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(crate::Photos::default()))
            .unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let collected = collect(&order, &crate::test_support::unchecked_validators()).unwrap();

        let schedules: Vec<_> = collected
            .contributions
            .get::<RecurringJob>()
            .map(|(_, job)| (job.kind.as_str(), job.cron.as_str(), job.per_household))
            .filter(|(kind, ..)| *kind == SWEEP_KIND)
            .collect();
        assert_eq!(schedules, [(SWEEP_KIND, "23 * * * *", true)]);
    }

    #[tokio::test]
    async fn pair_sweep_queues_the_clips_of_a_library_from_before_activation() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let other = household(db, "B").await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let by_stem = insert(&mut tx, &clip("img_1.MOV", space)).await;
        let named = |spec| Spec {
            identifier: Some("ID-1"),
            ..spec
        };
        insert(&mut tx, &named(photo("A.HEIC", space))).await;
        let long = Spec {
            duration_ms: Some(9000),
            ..clip("B.MOV", space)
        };
        let by_identifier = insert(&mut tx, &named(long)).await;
        tx.commit().await.unwrap();

        let mut expected = vec![by_stem, by_identifier];
        expected.sort();
        assert_eq!(
            run(db, home, on(), PAGE, "{}".to_owned()).await,
            [("photos.pair".to_owned(), json!({ "seeds": expected }))]
        );
        assert_eq!(run(db, home, json!({}), PAGE, "{}".to_owned()).await, []);
        assert_eq!(run(db, other, on(), PAGE, "{}".to_owned()).await, []);
    }

    #[tokio::test]
    async fn pair_sweep_leaves_clips_that_cannot_pair_alone() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        for name in [
            "LONG", "LATE", "FOLDER", "SPACE", "TRASH", "PENDING", "ETAG",
        ] {
            let name: &'static str = Box::leak(format!("{name}.HEIC").into_boxed_str());
            insert(&mut tx, &photo(name, space)).await;
        }
        for spec in [
            clip("ALONE.MOV", space),
            Spec {
                duration_ms: Some(5001),
                ..clip("LONG.MOV", space)
            },
            Spec {
                taken_offset_s: 3,
                ..clip("LATE.MOV", space)
            },
            Spec {
                folder: "Elsewhere",
                ..clip("FOLDER.MOV", space)
            },
            clip("SPACE.MOV", Uuid::now_v7()),
            Spec {
                trashed: true,
                ..clip("TRASH.MOV", space)
            },
            Spec {
                state: "pending",
                ..clip("PENDING.MOV", space)
            },
            Spec {
                etag: false,
                ..clip("ETAG.MOV", space)
            },
        ] {
            insert(&mut tx, &spec).await;
        }
        let still = insert(&mut tx, &photo("DONE.HEIC", space)).await;
        let paired = insert(&mut tx, &clip("DONE.MOV", space)).await;
        pair(&mut tx, still, paired).await;
        insert(&mut tx, &clip("DONE.MP4", space)).await;
        tx.commit().await.unwrap();

        assert_eq!(run(db, home, on(), PAGE, "{}".to_owned()).await, []);
    }

    #[tokio::test]
    async fn pair_sweep_continues_after_a_full_page() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        let mut clips = Vec::new();
        for (still, video) in [
            ("1.HEIC", "1.MOV"),
            ("2.HEIC", "2.MOV"),
            ("3.HEIC", "3.MOV"),
        ] {
            insert(&mut tx, &photo(still, space)).await;
            clips.push(insert(&mut tx, &clip(video, space)).await);
        }
        tx.commit().await.unwrap();
        clips.sort();

        let first = run(db, home, on(), 2, "{}".to_owned()).await;
        assert_eq!(
            first,
            [
                ("photos.pair".to_owned(), json!({ "seeds": clips[..2] })),
                (SWEEP_KIND.to_owned(), json!({ "after": clips[1] })),
            ]
        );
        assert_eq!(
            run(db, home, on(), 2, first[1].1.to_string()).await,
            [("photos.pair".to_owned(), json!({ "seeds": clips[2..] }))]
        );
    }
}
