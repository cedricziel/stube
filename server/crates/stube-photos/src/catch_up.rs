//! `photos.catch-up`: takes over what Files did while a household had Photos off, with
//! [`stube_sdk::catch_up`]. Photos that a shared album shows are asked about first.

use std::sync::{Arc, OnceLock};

use stube_sdk::catch_up::{CatchUp, Follow, Kept};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx, TxScope};
use uuid::Uuid;

use crate::ingest::{delete_file, toggle_file};
use crate::intelligence::Hook;

const KIND: &str = "photos.catch-up";

pub(crate) fn contribute(
    contributions: &mut Contributions,
    context: Arc<OnceLock<ModuleCtx>>,
    hook: &Hook,
) {
    catch_up(context, hook.clone()).contribute(contributions);
}

fn catch_up(context: Arc<OnceLock<ModuleCtx>>, hook: Hook) -> CatchUp {
    CatchUp::new(crate::MODULE_ID, KIND, Arc::new(Photos { context, hook }))
}

struct Photos {
    context: Arc<OnceLock<ModuleCtx>>,
    hook: Hook,
}

impl Follow for Photos {
    fn context(&self) -> Option<&ModuleCtx> {
        self.context.get()
    }

    fn page<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        granted: bool,
        after: Option<Uuid>,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<Kept>, ErrorCode>> {
        Box::pin(async move {
            let rows: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
                "SELECT id, file_id, trashed_at IS NOT NULL FROM m_photos.assets a \
                 WHERE household_id = core.current_household() AND ($1::uuid IS NULL OR id > $1) \
                   AND (NOT $2 OR EXISTS (SELECT 1 FROM m_photos.album_grants g \
                         WHERE g.household_id = a.household_id AND g.asset_id = a.id)) \
                 ORDER BY id LIMIT $3",
            )
            .bind(after)
            .bind(granted)
            .bind(limit)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| {
                tracing::warn!(%error, "photos.catch-up could not read a page");
                code("photos-storage")
            })?;
            rows.into_iter()
                .map(|(id, file, trashed)| {
                    let object = GlobalId::from_parts("files", "file", file)
                        .map_err(|_| code("invalid-id"))?;
                    let trashed = Some(trashed);
                    Ok(Kept {
                        id,
                        object,
                        trashed,
                    })
                })
                .collect()
        })
    }

    fn follow<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        tx: &'a mut HouseholdTx,
        file: &'a GlobalId,
        trashed: Option<bool>,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            match trashed {
                None => delete_file(ctx, self.hook.as_deref(), tx, scope, file).await,
                Some(trashed) => toggle_file(ctx, tx, file.uuid(), trashed, false).await,
            }
        })
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;
    use std::time::Duration;

    use serde_json::json;
    use stube_sdk::authz::Authz;
    use stube_sdk::blobs::{Blobs, ByteRange};
    use stube_sdk::content::Presence;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::{EventEnvelope, EventHandler, EventId, Events};
    use stube_sdk::jobs::Jobs;
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{
        Capability, Content, ContentRead, CoreProblem, HouseholdId, Manifest, ModuleError,
        Principal, Problem,
    };

    use super::*;
    use crate::http::tests::asset;
    use crate::ingest::tests::{EventRecorder, JobsRecorder, deliver, deliver_refused};
    use crate::intelligence::{AssetRef, PhotoIntelligence, Wants};
    use crate::test_support::{ReferenceSet, begin, engine, household, member, migrated};

    const BUDGET: Duration = Duration::from_secs(20);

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
            let scope = TxScope::for_job(self.home, KIND);
            let job = catch_up(self.context.clone(), hook).limits(batch, budget);
            job.work(&scope).await.unwrap();
        }

        async fn catch_up(&self) {
            self.run(200, BUDGET).await;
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
                "dev.stube.core.module.enabled",
                GlobalId::from_parts("core", "household", self.home.uuid()).unwrap(),
                json!({"module": module}),
                OffsetDateTime::now_utc(),
            )
        }

        /// About how many photos each question was.
        fn asked(&self) -> Vec<usize> {
            let asked = self.files.asked.lock().unwrap();
            asked.iter().map(Vec::len).collect()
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

    fn turned_on(context: &Arc<OnceLock<ModuleCtx>>) -> Arc<dyn EventHandler> {
        catch_up(context.clone(), None).turned_on().handler
    }

    /// Delivers an event while a photo is being deleted.
    struct TurnsOn {
        db: stube_db::Db,
        handler: Arc<dyn EventHandler>,
        event: EventEnvelope,
    }

    impl std::fmt::Debug for TurnsOn {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("TurnsOn")
        }
    }

    impl PhotoIntelligence for TurnsOn {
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
            _: Uuid,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async {
                deliver(&self.db, self.handler.as_ref(), &self.event).await;
                Ok(())
            })
        }

        fn status<'a>(
            &'a self,
            _: &'a TxScope,
            _: bool,
        ) -> BoxFuture<'a, Result<crate::status::PhotosIntelligence, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }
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

        fn status<'a>(
            &'a self,
            _: &'a TxScope,
            _: bool,
        ) -> BoxFuture<'a, Result<crate::status::PhotosIntelligence, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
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
        let handler = turned_on(&w.context);
        deliver(w.db.db(), handler.as_ref(), &w.turned_on("photos")).await;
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
        assert_eq!(w.asked(), [1, 2, 1]);
    }

    #[tokio::test]
    async fn turning_photos_on_starts_a_new_run() {
        let w = World::new().await;
        let handler = turned_on(&w.context);
        w.catch_up().await;
        assert_eq!(w.due().await, None);
        let gone = w.photo(&[Presence::Gone], false).await;
        w.catch_up().await;
        assert_eq!(w.shown(gone).await, Some(true), "no run is due");

        deliver(w.db.db(), handler.as_ref(), &w.turned_on("music")).await;
        assert_eq!((w.due().await, w.queued()), (None, 0));

        deliver(w.db.db(), handler.as_ref(), &w.turned_on("photos")).await;
        assert_eq!(w.queued(), 1);
        w.catch_up().await;
        assert_eq!(w.shown(gone).await, None);

        let early = turned_on(&Arc::new(OnceLock::new()));
        let refused = deliver_refused(w.db.db(), early.as_ref(), &w.turned_on("photos")).await;
        assert_eq!(refused, code("not-ready"), "the event is delivered again");
    }

    #[tokio::test]
    async fn a_step_of_an_earlier_run_does_not_end_the_new_one() {
        let w = World::new().await;
        let gone = w.photo(&[Presence::Gone], false).await;
        w.photo(&[Presence::Present], false).await;
        // While the first run settles its only step, Photos is turned on again.
        let hook = TurnsOn {
            db: w.db.db().clone(),
            handler: turned_on(&w.context),
            event: w.turned_on("photos"),
        };

        w.run_with(Some(Arc::new(hook)), 200, BUDGET).await;

        assert_eq!(w.shown(gone).await, None);
        assert_eq!(
            w.asked(),
            [2, 1],
            "the new run asks about every photo again"
        );
        assert_eq!(w.due().await, None);
    }

    #[tokio::test]
    async fn a_run_leaves_other_households_alone() {
        let w = World::new().await;
        let photo = w.photo(&[Presence::Gone], true).await;
        let other = household(w.db.db(), "Other").await;

        let scope = TxScope::for_job(other, KIND);
        let job = catch_up(w.context.clone(), None);
        job.work(&scope).await.unwrap();

        assert_eq!(w.shown(photo).await, Some(true));
        assert!(w.files.asked.lock().unwrap().is_empty());
    }
}
