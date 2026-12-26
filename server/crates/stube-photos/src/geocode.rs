//! `photos.geocode-backfill`: finds the place of photos that have coordinates and a place of an
//! older version of the data and rules (or none yet), from the coordinates alone
//! (`photos-search-places`).
//!
//! It runs every hour per household and works through its photos [`PAGE`] at a time, each page
//! in one transaction, then the next page [`PAUSE`] later, until none is left. Nothing is
//! read from a file and no cursor is kept: a photo it has done carries the version it was done
//! with, so a restart simply continues, a photo that qualified for no place is not looked at
//! again, and a release that raises the version finds the places again.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::{BoxFuture, Contributions, HouseholdTx, ModuleCtx};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::extract::{permanent, retry};
use crate::place;

const KIND: &str = "photos.geocode-backfill";

/// The most photos one job fills.
const PAGE: usize = 200;

/// How long the next page waits: an idle server is asked for, never a busy one.
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Payload {}

impl JobPayload for Payload {
    const KIND: &'static str = KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(
            KIND,
            Arc::new(Backfill {
                context,
                page: PAGE,
                pause: PAUSE,
            }),
        )
        .queue("photos")
        .priority(-1)
        .lease(Duration::from_secs(60))
        .max_attempts(3),
    );
    contributions.add(RecurringJob::new(KIND, KIND, "41 * * * *").per_household());
}

struct Backfill {
    context: Arc<OnceLock<ModuleCtx>>,
    page: usize,
    pause: Duration,
}

impl JobHandler for Backfill {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.context.clone();
        let (page, pause) = (self.page, self.pause);
        Box::pin(async move {
            if serde_json::from_str::<Payload>(&payload).is_err() {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            }
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            match fill(ctx, &job, page, pause).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Fills up to `page` photos in one transaction; with a full page, queues the next after
/// `pause`. A key keeps the chain a single one when the hourly run starts another.
async fn fill(
    ctx: &ModuleCtx,
    job: &JobCtx,
    page: usize,
    pause: Duration,
) -> Result<(), JobOutcome> {
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let photos = pending(&mut tx, page)
        .await
        .map_err(|_| retry("database"))?;
    let searchable = store(&mut tx, &photos)
        .await
        .map_err(|_| retry("database"))?;
    crate::search::settle(ctx, &mut tx, &searchable)
        .await
        .map_err(|_| retry(crate::search::INDEX_FAILED))?;
    if photos.len() == page {
        let next = EnqueueRequest::typed(&Payload {})
            .map_err(|_| permanent("payload"))?
            .dedup_key(KIND)
            .run_at(OffsetDateTime::now_utc() + pause);
        ctx.jobs()
            .map_err(|_| retry("jobs-unavailable"))?
            .enqueue(&mut tx, next)
            .await
            .map_err(|_| retry("backfill-enqueue"))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))
}

/// Up to `page` photos with coordinates whose place was found with an older version, oldest
/// version first, by id.
async fn pending(tx: &mut HouseholdTx, page: usize) -> Result<Vec<(Uuid, f64, f64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, latitude, longitude FROM m_photos.assets \
         WHERE household_id = $1 AND latitude IS NOT NULL AND longitude IS NOT NULL \
           AND place_version < $2 \
         ORDER BY place_version, id LIMIT $3",
    )
    .bind(tx.household())
    .bind(place::VERSION)
    .bind(i64::try_from(page).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
}

/// Stores the place of each of `photos` with the version it was found with, and raises its
/// revision, as any change of what the detail shows does. A photo whose place was found with
/// this version meanwhile (a new extraction) is left as it is. Returns the photos filled that
/// search holds a document of, which the caller settles so they are found by their place.
async fn store(
    tx: &mut HouseholdTx,
    photos: &[(Uuid, f64, f64)],
) -> Result<Vec<Uuid>, sqlx::Error> {
    if photos.is_empty() {
        return Ok(Vec::new());
    }
    let found: Vec<place::Stored> = photos
        .iter()
        .map(|&(_, latitude, longitude)| place::find(latitude, longitude))
        .collect();
    let filled: Vec<(Uuid, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE m_photos.assets a SET place_city = p.city, place_region = p.region, \
                place_country = p.country, place_geoname = p.geoname, place_version = $2, \
                revision = a.revision + 1 \
         FROM unnest($3::uuid[], $4::text[], $5::text[], $6::text[], $7::int[]) \
              AS p(id, city, region, country, geoname) \
         WHERE a.household_id = $1 AND a.id = p.id AND a.place_version < $2 \
         RETURNING a.id, ({}) AS searchable",
        crate::search::ELIGIBLE
    )))
    .bind(tx.household())
    .bind(place::VERSION)
    .bind(photos.iter().map(|photo| photo.0).collect::<Vec<_>>())
    .bind(found.iter().map(|p| p.city.clone()).collect::<Vec<_>>())
    .bind(found.iter().map(|p| p.region.clone()).collect::<Vec<_>>())
    .bind(found.iter().map(|p| p.country.clone()).collect::<Vec<_>>())
    .bind(found.iter().map(|p| p.geoname).collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await?;
    Ok(filled
        .into_iter()
        .filter_map(|(id, searchable)| searchable.then_some(id))
        .collect())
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
    use crate::test_support::{begin, household, migrated};

    const MUNICH: (f64, f64) = (48.1374, 11.5755);
    const ROME: (f64, f64) = (41.9028, 12.4964);
    const SEA: (f64, f64) = (56.0, 3.0);

    async fn photo(
        tx: &mut HouseholdTx,
        coordinates: Option<(f64, f64)>,
        version: i16,
        city: Option<&str>,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source, latitude, longitude, place_version, place_city) \
             VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', 'image/jpeg', 4, \
             'a.jpg', 'Trips', 'ready', now(), now(), 'mtime', $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(Uuid::now_v7())
        .bind(coordinates.map(|c| c.0))
        .bind(coordinates.map(|c| c.1))
        .bind(version)
        .bind(city)
        .execute(tx.conn())
        .await
        .unwrap();
        id
    }

    async fn run(
        db: &stube_db::Db,
        home: HouseholdId,
        page: usize,
    ) -> (JobOutcome, Vec<EnqueueRequest>) {
        let jobs = Arc::new(JobsRecorder::default());
        let handler = Backfill {
            context: context(db, json!({}), jobs.clone()),
            page,
            pause: Duration::from_secs(30),
        };
        let job = JobCtx::new(JobId::new(), KIND, Some(home), 1, Arc::new(JobControl));
        let outcome = handler.run(job, "{}".to_owned()).await;
        let queued = jobs.0.lock().unwrap().clone();
        (outcome, queued)
    }

    type Row = (Option<String>, Option<String>, Option<String>, i16, i64);

    async fn row(db: &stube_db::Db, home: HouseholdId, id: Uuid) -> Row {
        let mut tx = begin(db, home).await;
        let row = sqlx::query_as(
            "SELECT place_city, place_region, place_country, place_version, revision \
             FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    #[test]
    fn the_backfill_runs_every_hour_for_each_household() {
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
            .filter(|(kind, ..)| *kind == KIND)
            .collect();
        assert_eq!(schedules, [(KIND, "41 * * * *", true)]);
    }

    #[tokio::test]
    async fn the_backfill_fills_only_what_is_missing_and_is_resumable() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let munich = photo(&mut tx, Some(MUNICH), 0, None).await;
        let rome = photo(&mut tx, Some(ROME), 0, None).await;
        let sea = photo(&mut tx, Some(SEA), 0, None).await;
        let without = photo(&mut tx, None, 0, None).await;
        let current = photo(&mut tx, Some(MUNICH), place::VERSION, Some("Kept")).await;
        tx.commit().await.unwrap();

        // A page of two: two photos, and the next page queued, once, a little later.
        let (outcome, queued) = run(db, home, 2).await;
        assert!(matches!(outcome, JobOutcome::Done));
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].kind, KIND);
        assert_eq!(queued[0].dedup_key.as_deref(), Some(KIND));
        assert!(queued[0].run_at.unwrap() > OffsetDateTime::now_utc() + Duration::from_secs(20));
        assert_eq!(
            row(db, home, munich).await,
            (
                Some("Munich".to_owned()),
                Some("Bavaria".to_owned()),
                Some("DE".to_owned()),
                place::VERSION,
                2
            )
        );
        assert_eq!(
            row(db, home, rome).await,
            (
                Some("Rome".to_owned()),
                Some("Lazio".to_owned()),
                Some("IT".to_owned()),
                place::VERSION,
                2
            )
        );
        assert_eq!(row(db, home, sea).await.3, 0);

        // The restart picks up the rest; a photo with no place is stamped, not tried again.
        let (_, queued) = run(db, home, 2).await;
        assert_eq!(queued.len(), 0);
        assert_eq!(
            row(db, home, sea).await,
            (None, None, None, place::VERSION, 2)
        );
        let (_, queued) = run(db, home, 2).await;
        assert_eq!(queued.len(), 0);
        assert_eq!(row(db, home, sea).await.4, 2);

        // No coordinates, no place; the photo that had its place is untouched.
        assert_eq!(row(db, home, without).await, (None, None, None, 0, 1));
        assert_eq!(
            row(db, home, current).await,
            (Some("Kept".to_owned()), None, None, place::VERSION, 1)
        );
    }

    #[tokio::test]
    async fn a_filled_photo_is_queued_for_search_with_its_place_words() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let ready = photo(&mut tx, Some(MUNICH), 0, None).await;
        let pending = photo(&mut tx, Some(ROME), 0, None).await;
        sqlx::query("UPDATE m_photos.assets SET state = 'pending' WHERE id = $1")
            .bind(pending)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = Backfill {
            context: crate::pairing_job::tests::context_with_search(
                db,
                json!({}),
                Arc::new(JobsRecorder::default()),
                queue.clone(),
            ),
            page: 10,
            pause: Duration::from_secs(30),
        };
        let job = JobCtx::new(JobId::new(), KIND, Some(home), 1, Arc::new(JobControl));

        assert!(matches!(
            handler.run(job, "{}".to_owned()).await,
            JobOutcome::Done
        ));

        // Only the ready photo has a document, with the revision the fill raised.
        {
            let documents = queue.documents.lock().unwrap();
            assert_eq!(documents.len(), 1);
            assert_eq!(documents[0].id.uuid(), ready);
            assert_eq!(documents[0].revision, 2);
            assert!(
                documents[0].body.contains("München"),
                "{}",
                documents[0].body
            );
            assert!(queue.removals.lock().unwrap().is_empty());
        }
        assert_eq!(row(db, home, pending).await.3, place::VERSION);
    }

    #[tokio::test]
    async fn a_photo_filled_with_an_older_version_is_filled_again() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let old = photo(&mut tx, Some(ROME), 0, Some("Roma")).await;
        tx.commit().await.unwrap();

        run(db, home, 10).await;

        assert_eq!(
            row(db, home, old).await,
            (
                Some("Rome".to_owned()),
                Some("Lazio".to_owned()),
                Some("IT".to_owned()),
                place::VERSION,
                2
            )
        );
    }

    #[tokio::test]
    async fn a_library_is_filled_page_by_page_and_then_left_alone() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let other = household(db, "B").await;
        let mut tx = begin(db, home).await;
        for number in 0..450 {
            let spread = f64::from(number) / 100.0;
            photo(&mut tx, Some((48.0 + spread, 11.0 + spread)), 0, None).await;
        }
        tx.commit().await.unwrap();
        let mut tx = begin(db, other).await;
        let elsewhere = photo(&mut tx, Some(MUNICH), 0, None).await;
        tx.commit().await.unwrap();

        let mut chained = 0;
        loop {
            let (outcome, queued) = run(db, home, PAGE).await;
            assert!(matches!(outcome, JobOutcome::Done));
            if queued.is_empty() {
                break;
            }
            chained += 1;
        }

        assert_eq!(chained, 2, "450 photos are three pages");
        let mut tx = begin(db, home).await;
        let left: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 AND place_version = 0",
        )
        .bind(home)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(left, 0);
        assert_eq!(
            row(db, other, elsewhere).await.3,
            0,
            "another household is its own job"
        );
    }
}
