//! `photos.catch-up`: makes up for the Files events that a household's photos missed.
//!
//! While a household has Photos off, Files' events pass it by. Turning it on again replays the
//! files that exist, which says nothing about a photo whose file was trashed or deleted
//! meanwhile. So this job asks Files about every photo, once for each household that was there
//! before the job, and again whenever Photos is turned on.
//!
//! A photo missing from the replay is never taken as deleted. Only [`Presence::Gone`] deletes,
//! through the same code as a `file.deleted` event. When Files cannot answer, everything stays and
//! another run follows. Photos that a shared album shows are asked about first.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use stube_sdk::content::Presence;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobHandler, JobKind, JobOutcome, RecurringJob,
};
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx, TxScope};
use uuid::Uuid;

use crate::extract::{permanent, retry};
use crate::ingest::{delete_file, toggle_file};
use crate::intelligence::Hook;

const KIND: &str = "photos.catch-up";
const MODULE_ENABLED: &str = "dev.stube.core.module.enabled";

/// How many photos one step asks about.
const BATCH: usize = 200;

/// How long one job works before it hands on to the next.
const BUDGET: Duration = Duration::from_secs(20);

/// How often a step asks again about the photos it changed. A file restored while its photo was
/// being hidden sent an event that found nothing to do, so the last answer has to agree.
const ROUNDS: usize = 3;

pub(crate) fn contribute(
    contributions: &mut Contributions,
    context: Arc<OnceLock<ModuleCtx>>,
    hook: &Hook,
) {
    // Not on the photos queue, where a backup's work would hold it up.
    contributions.add(
        JobKind::new(
            KIND,
            Arc::new(CatchUp {
                context: context.clone(),
                hook: hook.clone(),
                batch: BATCH,
                budget: BUDGET,
            }),
        )
        .priority(1)
        .lease(Duration::from_secs(300))
        .max_attempts(5),
    );
    // Starts the first run of a household, and carries on one that broke off. Once a run is
    // done, this reads one row.
    contributions.add(RecurringJob::new(KIND, KIND, "*/5 * * * *").per_household());
    contributions.add(EventSubscriber::new(
        KIND,
        [MODULE_ENABLED],
        Arc::new(TurnedOn(context)),
    ));
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

/// Starts a new run when the household turned Photos on.
#[derive(Debug)]
struct TurnedOn(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for TurnedOn {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            if event.data["module"] != crate::MODULE_ID {
                return Ok(());
            }
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            sqlx::query(
                "INSERT INTO m_photos.file_catch_up (household_id, run) \
                 VALUES (core.current_household(), $1) \
                 ON CONFLICT (household_id) DO UPDATE SET run = excluded.run, granted = true, \
                   after = NULL, unsure = false, due_at = now()",
            )
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .map_err(|error| storage(&error))?;
            enqueue(ctx, tx).await
        })
    }
}

fn storage(error: &sqlx::Error) -> ErrorCode {
    tracing::warn!(%error, "photos.catch-up storage failed");
    code("photos-storage")
}

async fn enqueue(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::new(KIND, "{}").dedup_key("household");
    let jobs = ctx.jobs().map_err(|_| code("jobs-unavailable"))?;
    match jobs.enqueue(tx, request).await {
        Ok(_) | Err(JobError::ModuleDisabled) => Ok(()),
        Err(_) => Err(code("catch-up-enqueue")),
    }
}

struct CatchUp {
    context: Arc<OnceLock<ModuleCtx>>,
    hook: Hook,
    batch: usize,
    budget: Duration,
}

impl JobHandler for CatchUp {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.context.clone();
        let hook = self.hook.clone();
        let (batch, budget) = (self.batch, self.budget);
        Box::pin(async move {
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return permanent("wrong-scope");
            };
            match work(ctx, &hook, &scope, batch, budget).await {
                Ok(()) => JobOutcome::Done,
                Err(code) => JobOutcome::Retry { after: None, code },
            }
        })
    }
}

async fn work(
    ctx: &ModuleCtx,
    hook: &Hook,
    scope: &TxScope,
    batch: usize,
    budget: Duration,
) -> Result<(), ErrorCode> {
    let started = Instant::now();
    while step(ctx, hook, scope, batch).await? {
        if started.elapsed() >= budget {
            let mut tx = begin(ctx, scope).await?;
            enqueue(ctx, &mut tx).await?;
            return tx.commit().await.map_err(|_| code("database"));
        }
    }
    Ok(())
}

async fn begin(ctx: &ModuleCtx, scope: &TxScope) -> Result<HouseholdTx, ErrorCode> {
    ctx.begin(scope).await.map_err(|_| code("database"))
}

/// Where a run is.
#[derive(sqlx::FromRow)]
struct Place {
    run: Uuid,
    granted: bool,
    after: Option<Uuid>,
}

#[derive(Clone)]
struct Photo {
    id: Uuid,
    file: GlobalId,
    trashed: bool,
}

/// Settles the next photos of the household's run; `false` when no run is due.
async fn step(
    ctx: &ModuleCtx,
    hook: &Hook,
    scope: &TxScope,
    batch: usize,
) -> Result<bool, ErrorCode> {
    let mut tx = begin(ctx, scope).await?;
    let Some(place) = place(&mut tx).await.map_err(|error| storage(&error))? else {
        tx.commit().await.map_err(|_| code("database"))?;
        return Ok(false);
    };
    let photos = photos(&mut tx, &place, batch).await?;
    tx.commit().await.map_err(|_| code("database"))?;

    let last = (photos.len() == batch)
        .then(|| photos.last().map(|photo| photo.id))
        .flatten();
    let sure = settle(ctx, hook, scope, photos).await?;

    let mut tx = begin(ctx, scope).await?;
    advance(&mut tx, &place, last, sure)
        .await
        .map_err(|error| storage(&error))?;
    tx.commit().await.map_err(|_| code("database"))?;
    Ok(true)
}

async fn place(tx: &mut HouseholdTx) -> Result<Option<Place>, sqlx::Error> {
    sqlx::query(
        "INSERT INTO m_photos.file_catch_up (household_id, run) \
         VALUES (core.current_household(), $1) ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await?;
    sqlx::query_as(
        "SELECT run, granted, after FROM m_photos.file_catch_up \
         WHERE household_id = core.current_household() AND due_at <= now()",
    )
    .fetch_optional(tx.conn())
    .await
}

async fn photos(
    tx: &mut HouseholdTx,
    place: &Place,
    batch: usize,
) -> Result<Vec<Photo>, ErrorCode> {
    let rows: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT id, file_id, trashed_at IS NOT NULL FROM m_photos.assets a \
         WHERE household_id = core.current_household() AND ($1::uuid IS NULL OR id > $1) \
           AND (NOT $2 OR EXISTS (SELECT 1 FROM m_photos.album_grants g \
                 WHERE g.household_id = a.household_id AND g.asset_id = a.id)) \
         ORDER BY id LIMIT $3",
    )
    .bind(place.after)
    .bind(place.granted)
    .bind(i64::try_from(batch).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| storage(&error))?;
    rows.into_iter()
        .map(|(id, file, trashed)| {
            let file =
                GlobalId::from_parts("files", "file", file).map_err(|_| code("invalid-id"))?;
            Ok(Photo { id, file, trashed })
        })
        .collect()
}

/// Brings `photos` in line with their files, each change in a transaction of its own as an
/// event's would be. `false` when some of them have to be asked about again.
async fn settle(
    ctx: &ModuleCtx,
    hook: &Hook,
    scope: &TxScope,
    mut photos: Vec<Photo>,
) -> Result<bool, ErrorCode> {
    let content = ctx.content().map_err(|_| code("content-unavailable"))?;
    let mut sure = true;
    for _ in 0..ROUNDS {
        if photos.is_empty() {
            break;
        }
        let files: Vec<GlobalId> = photos.iter().map(|photo| photo.file.clone()).collect();
        let answers = match content.presence(scope, &files).await {
            Ok(answers) => answers,
            Err(problem) => {
                tracing::warn!(?problem, "photos.catch-up got no answer from Files");
                return Ok(false);
            }
        };
        let mut changed = Vec::new();
        for (photo, answer) in photos.into_iter().zip(answers) {
            let trashed = match answer {
                Presence::Gone => None,
                Presence::Trashed => Some(true),
                Presence::Present => Some(false),
                _ => {
                    sure = false;
                    continue;
                }
            };
            if trashed == Some(photo.trashed) {
                continue;
            }
            let tx = begin(ctx, scope).await?;
            // One photo that fails must not hold up those after it.
            if let Err(error) = follow(ctx, hook, scope, tx, &photo.file, trashed).await {
                tracing::warn!(asset = %photo.id, %error, "photos.catch-up left a photo as it is");
                sure = false;
            } else if let Some(trashed) = trashed {
                changed.push(Photo { trashed, ..photo });
            }
        }
        photos = changed;
    }
    Ok(sure && photos.is_empty())
}

/// Hides or shows the photo of `file` as `trashed` says, or deletes it for `None`.
async fn follow(
    ctx: &ModuleCtx,
    hook: &Hook,
    scope: &TxScope,
    mut tx: HouseholdTx,
    file: &GlobalId,
    trashed: Option<bool>,
) -> Result<(), ErrorCode> {
    match trashed {
        None => delete_file(ctx, hook.as_deref(), &mut tx, scope, file).await?,
        Some(trashed) => toggle_file(ctx, &mut tx, file.uuid(), trashed, false).await?,
    }
    tx.commit().await.map_err(|_| code("database"))
}

/// Moves the run behind the photos of a step. `last` is where the next step continues, or `None`
/// when there were no more. Does nothing when another run started meanwhile.
async fn advance(
    tx: &mut HouseholdTx,
    place: &Place,
    last: Option<Uuid>,
    sure: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE m_photos.file_catch_up SET after = $4, \
           granted = CASE WHEN $4::uuid IS NULL THEN NOT granted ELSE granted END, \
           unsure = CASE WHEN $4::uuid IS NULL AND NOT granted THEN false ELSE unsure OR NOT $5 END, \
           due_at = CASE WHEN $4::uuid IS NOT NULL OR granted THEN due_at \
                         WHEN unsure OR NOT $5 THEN now() + interval '1 hour' END \
         WHERE household_id = core.current_household() AND run = $1 AND granted = $2 \
           AND after IS NOT DISTINCT FROM $3",
    )
    .bind(place.run)
    .bind(place.granted)
    .bind(place.after)
    .bind(last)
    .bind(sure)
    .execute(tx.conn())
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;

    use serde_json::json;
    use stube_sdk::authz::Authz;
    use stube_sdk::blobs::{Blobs, ByteRange};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::{EventId, Events};
    use stube_sdk::jobs::{JobId, Jobs};
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{
        Capability, Content, ContentRead, CoreProblem, HouseholdId, Manifest, ModuleError,
        Principal, Problem,
    };

    use super::*;
    use crate::extract::tests::JobControl;
    use crate::http::tests::asset;
    use crate::ingest::tests::{EventRecorder, JobsRecorder, deliver, deliver_refused};
    use crate::intelligence::{AssetRef, PhotoIntelligence, Wants};
    use crate::test_support::{ReferenceSet, begin, engine, household, member, migrated};

    /// Files' answers by file, the next one first and the last one for good. A file without any
    /// is one Files cannot answer for.
    #[derive(Default)]
    struct Files {
        answers: Mutex<HashMap<Uuid, VecDeque<Presence>>>,
        broken: Mutex<bool>,
        asked: Mutex<Vec<Vec<Uuid>>>,
    }

    impl Content for Files {
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }

        fn read_for<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }

        fn presence<'a>(
            &'a self,
            _: &'a TxScope,
            objects: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<Presence>, Problem>> {
            Box::pin(async move {
                if *self.broken.lock().unwrap() {
                    return Err(Problem::core(CoreProblem::NotReady));
                }
                let files: Vec<Uuid> = objects.iter().map(GlobalId::uuid).collect();
                let mut answers = self.answers.lock().unwrap();
                let found = files.iter().map(|file| match answers.get_mut(file) {
                    Some(next) if next.len() > 1 => next.pop_front().unwrap(),
                    Some(last) => last[0],
                    None => Presence::Unknown,
                });
                let found = found.collect();
                self.asked.lock().unwrap().push(files);
                Ok(found)
            })
        }
    }

    struct World {
        db: stube_db::testing::TestDb,
        home: HouseholdId,
        owner: Principal,
        files: Arc<Files>,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
        context: Arc<OnceLock<ModuleCtx>>,
    }

    impl World {
        async fn new() -> Self {
            let db = migrated().await;
            let home = household(db.db(), "Home").await;
            let owner = member(db.db(), home, "member").await;
            let files = Arc::new(Files::default());
            let jobs = Arc::new(JobsRecorder::default());
            let events = Arc::new(EventRecorder::default());
            let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
                Capability::Db,
                Capability::Events,
                Capability::Authz,
                Capability::Blobs,
                Capability::Jobs,
                Capability::Search,
            ]);
            let authz: Arc<dyn Authz> =
                Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine()), "photos"));
            let events_service: Arc<dyn Events> = events.clone();
            let jobs_service: Arc<dyn Jobs> = jobs.clone();
            let blobs: Arc<dyn Blobs> = Arc::new(ReferenceSet::default());
            let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
            let config = crate::test_support::pairing_off();
            let ctx = ModuleCtxBuilder::new(&manifest, config, metrics)
                .tx_source(Arc::new(
                    stube_db::ModuleTxSource::new(db.db().clone(), "photos").unwrap(),
                ))
                .service(Capability::Authz, authz)
                .service(Capability::Events, events_service)
                .service(Capability::Jobs, jobs_service)
                .service(Capability::Blobs, blobs)
                .search(Arc::new(crate::search::tests::Queue::default()))
                .changes(Arc::new(crate::albums::tests::ChangesRecorder::default()))
                .content(files.clone())
                .sealer(Arc::new(stube_testkit::fakes::NoSealer))
                .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
                .cursors(Arc::new(stube_testkit::fakes::NoCursors))
                .build()
                .unwrap();
            let context = Arc::new(OnceLock::from(ctx));
            Self {
                db,
                home,
                owner,
                files,
                jobs,
                events,
                context,
            }
        }

        /// A photo with a caption, a favourite and a place in an album, and what Files says
        /// about its file. `granted` says whether the album shows it to other people.
        async fn photo(&self, answers: &[Presence], granted: bool) -> Uuid {
            let file = Uuid::now_v7();
            let mut tx = begin(self.db.db(), self.home).await;
            let id = asset(&mut tx, &self.owner, file, "2026-07-12 10:00:00").await;
            for statement in [
                "INSERT INTO m_photos.asset_overrides (household_id, asset_id, description, \
                 updated_by) VALUES (core.current_household(), $1, 'Caption', $1)",
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 favourite) VALUES (core.current_household(), $1, $1, true)",
                "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
                 VALUES (core.current_household(), $1, $1, 'Trip')",
                "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $1, $1)",
            ] {
                sqlx::query(statement)
                    .bind(id)
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }
            if granted {
                sqlx::query(
                    "INSERT INTO m_photos.album_grants (household_id, album_id, asset_id) \
                     VALUES (core.current_household(), $1, $1)",
                )
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
            if !answers.is_empty() {
                let answers = answers.iter().copied().collect();
                self.files.answers.lock().unwrap().insert(file, answers);
            }
            id
        }

        async fn run(&self, batch: usize, budget: Duration) {
            self.run_with(None, batch, budget).await;
        }

        async fn run_with(&self, hook: Hook, batch: usize, budget: Duration) {
            let id = JobId::new();
            let job = JobCtx::new(id, KIND, Some(self.home), 1, Arc::new(JobControl));
            let context = self.context.clone();
            let handler = CatchUp {
                context,
                hook,
                batch,
                budget,
            };
            assert_eq!(handler.run(job, "{}".to_owned()).await, JobOutcome::Done);
        }

        async fn catch_up(&self) {
            self.run(BATCH, BUDGET).await;
        }

        /// What is left of a photo: whether it shows, or `None` when it is deleted.
        async fn shown(&self, id: Uuid) -> Option<bool> {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query_scalar("SELECT trashed_at IS NULL FROM m_photos.assets WHERE id = $1")
                .bind(id)
                .fetch_optional(tx.conn())
                .await
                .unwrap()
        }

        /// How many of caption, favourite and album place a photo has.
        async fn belongings(&self, id: Uuid) -> i64 {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query_scalar(
                "SELECT (SELECT count(*) FROM m_photos.asset_overrides \
                          WHERE asset_id = $1 AND description = 'Caption') \
                      + (SELECT count(*) FROM m_photos.asset_account_state \
                          WHERE asset_id = $1 AND favourite) \
                      + (SELECT count(*) FROM m_photos.album_items WHERE asset_id = $1)",
            )
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        /// In how many minutes the household's next run is due, `None` when there is none.
        async fn due(&self) -> Option<i32> {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query_scalar(
                "SELECT ceil(extract(epoch FROM due_at - now()) / 60)::int \
                 FROM m_photos.file_catch_up WHERE household_id = core.current_household()",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        async fn sql(&self, statement: &'static str) {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query(statement).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        }

        fn turned_on(&self, module: &str) -> EventEnvelope {
            EventEnvelope::new(
                EventId::new(),
                self.home,
                "core",
                MODULE_ENABLED,
                GlobalId::from_parts("core", "household", self.home.uuid()).unwrap(),
                json!({"module": module}),
                OffsetDateTime::now_utc(),
            )
        }

        fn queued(&self) -> usize {
            let jobs = self.jobs.0.lock().unwrap();
            jobs.iter().filter(|job| job.kind == KIND).count()
        }
    }

    #[tokio::test]
    async fn only_a_file_that_is_gone_deletes_its_photo() {
        let w = World::new().await;
        let gone = w.photo(&[Presence::Gone], true).await;
        let there = w.photo(&[Presence::Present], true).await;

        w.catch_up().await;

        assert_eq!((w.shown(gone).await, w.belongings(gone).await), (None, 0));
        assert_eq!(w.shown(there).await, Some(true));
        assert_eq!(w.belongings(there).await, 3);
        let recorded = std::mem::take(&mut *w.events.0.lock().unwrap());
        let types: Vec<&str> = recorded.iter().map(|event| event.type_.as_str()).collect();
        assert_eq!(types, ["dev.stube.photos.asset.deleted"]);
        assert_eq!(w.due().await, None, "the run is done");
    }

    #[tokio::test]
    async fn a_photo_files_cannot_answer_for_is_kept_and_asked_about_again() {
        let w = World::new().await;
        let unknown = w.photo(&[Presence::Unknown, Presence::Gone], false).await;
        let gone = w.photo(&[Presence::Gone], false).await;

        w.catch_up().await;
        assert_eq!(w.shown(unknown).await, Some(true));
        assert_eq!(w.belongings(unknown).await, 3);
        assert_eq!(w.shown(gone).await, None, "the others go on");
        assert_eq!(w.due().await, Some(60));

        w.catch_up().await;
        assert_eq!(w.shown(unknown).await, Some(true), "not due yet");

        w.sql("UPDATE m_photos.file_catch_up SET due_at = now()")
            .await;
        w.catch_up().await;
        assert_eq!(w.shown(unknown).await, None);
        assert_eq!(w.due().await, None);
    }

    /// Lets every photo be deleted but one.
    #[derive(Debug)]
    struct Refuses(Uuid);

    impl PhotoIntelligence for Refuses {
        fn contribute(&self, _: &mut Contributions) -> Result<(), ModuleError> {
            Ok(())
        }

        fn preview_ready<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: AssetRef,
            _: Wants,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async { Ok(()) })
        }

        fn asset_deleted<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            asset: Uuid,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            let answer = if asset == self.0 {
                Err(Problem::core(CoreProblem::Internal))
            } else {
                Ok(())
            };
            Box::pin(async move { answer })
        }
    }

    #[tokio::test]
    async fn a_photo_that_fails_does_not_hold_up_the_others() {
        let w = World::new().await;
        let fails = w.photo(&[Presence::Gone], false).await;
        let next = w.photo(&[Presence::Gone], false).await;
        let later = w.photo(&[Presence::Trashed], false).await;

        w.run_with(Some(Arc::new(Refuses(fails))), 2, BUDGET).await;

        assert_eq!(w.shown(fails).await, Some(true));
        assert_eq!(w.belongings(fails).await, 3, "undone as a whole");
        assert_eq!(w.shown(next).await, None);
        assert_eq!(w.shown(later).await, Some(false));
        assert_eq!(w.due().await, Some(60));
    }

    #[tokio::test]
    async fn an_error_from_files_keeps_every_photo() {
        let w = World::new().await;
        let photo = w.photo(&[Presence::Gone], true).await;
        *w.files.broken.lock().unwrap() = true;

        w.catch_up().await;

        assert_eq!(w.shown(photo).await, Some(true));
        assert_eq!(w.belongings(photo).await, 3);
        assert_eq!(w.due().await, Some(60));
    }

    #[tokio::test]
    async fn a_trashed_file_hides_its_photo_and_a_restored_one_brings_it_back() {
        let w = World::new().await;
        let photo = w.photo(&[Presence::Trashed], true).await;

        w.catch_up().await;
        assert_eq!(w.shown(photo).await, Some(false));
        assert_eq!(w.belongings(photo).await, 3);

        for answers in w.files.answers.lock().unwrap().values_mut() {
            *answers = VecDeque::from([Presence::Present]);
        }
        let handler = TurnedOn(w.context.clone());
        deliver(w.db.db(), &handler, &w.turned_on("photos")).await;
        w.catch_up().await;
        assert_eq!(w.shown(photo).await, Some(true));
        assert_eq!(w.belongings(photo).await, 3);
    }

    #[tokio::test]
    async fn a_file_restored_while_its_photo_is_hidden_shows_it_again() {
        let w = World::new().await;
        let photo = w
            .photo(&[Presence::Trashed, Presence::Present], false)
            .await;

        w.catch_up().await;

        assert_eq!(w.shown(photo).await, Some(true));
    }

    #[tokio::test]
    async fn a_run_asks_about_shared_photos_first_and_continues_where_it_stopped() {
        let w = World::new().await;
        let mut own = Vec::new();
        for _ in 0..3 {
            own.push(w.photo(&[Presence::Gone], false).await);
        }
        let shared = w.photo(&[Presence::Gone], true).await;

        w.run(2, Duration::ZERO).await;
        assert_eq!(w.shown(shared).await, None);
        assert_eq!(w.shown(own[0]).await, Some(true));
        assert_eq!(w.queued(), 1, "the next job follows at once");

        w.run(2, Duration::ZERO).await;
        assert_eq!(w.shown(own[1]).await, None);
        assert_eq!(w.shown(own[2]).await, Some(true));

        w.run(2, BUDGET).await;
        assert_eq!(w.shown(own[2]).await, None);
        assert_eq!(w.due().await, None);
        let asked: Vec<usize> = w.files.asked.lock().unwrap().iter().map(Vec::len).collect();
        assert_eq!(asked, [1, 2, 1]);
    }

    #[tokio::test]
    async fn turning_photos_on_starts_a_new_run() {
        let w = World::new().await;
        let handler = TurnedOn(w.context.clone());
        w.catch_up().await;
        assert_eq!(w.due().await, None);
        let gone = w.photo(&[Presence::Gone], false).await;
        w.catch_up().await;
        assert_eq!(w.shown(gone).await, Some(true), "no run is due");

        deliver(w.db.db(), &handler, &w.turned_on("music")).await;
        assert_eq!((w.due().await, w.queued()), (None, 0));

        deliver(w.db.db(), &handler, &w.turned_on("photos")).await;
        assert_eq!(w.queued(), 1);
        w.catch_up().await;
        assert_eq!(w.shown(gone).await, None);

        let early = TurnedOn(Arc::new(OnceLock::new()));
        let refused = deliver_refused(w.db.db(), &early, &w.turned_on("photos")).await;
        assert_eq!(refused, code("not-ready"), "the event is delivered again");
    }

    #[tokio::test]
    async fn a_step_of_an_earlier_run_does_not_end_the_new_one() {
        let w = World::new().await;
        let mut tx = begin(w.db.db(), w.home).await;
        let earlier = place(&mut tx).await.unwrap().unwrap();
        tx.commit().await.unwrap();
        deliver(
            w.db.db(),
            &TurnedOn(w.context.clone()),
            &w.turned_on("photos"),
        )
        .await;

        let mut tx = begin(w.db.db(), w.home).await;
        advance(&mut tx, &earlier, None, true).await.unwrap();
        let now = place(&mut tx).await.unwrap().unwrap();

        assert!(now.granted && now.run != earlier.run);
    }

    #[tokio::test]
    async fn a_run_leaves_other_households_alone() {
        let w = World::new().await;
        let photo = w.photo(&[Presence::Gone], true).await;
        let other = household(w.db.db(), "Other").await;

        let id = JobId::new();
        let job = JobCtx::new(id, KIND, Some(other), 1, Arc::new(JobControl));
        let handler = CatchUp {
            context: w.context.clone(),
            hook: None,
            batch: BATCH,
            budget: BUDGET,
        };
        assert_eq!(handler.run(job, "{}".to_owned()).await, JobOutcome::Done);

        assert_eq!(w.shown(photo).await, Some(true));
        assert!(w.files.asked.lock().unwrap().is_empty());
    }
}
