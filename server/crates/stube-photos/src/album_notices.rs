//! What people who share an album are told: "N new photos", and that it was shared with them
//! (change `photos-album-notices`).

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::contributions::Contributions;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload,
};
use stube_sdk::notify::{NewNotification, NotificationKind, NotifyError, Sentence};
use stube_sdk::{AccountId, BoxFuture, GlobalId, HouseholdTx, JobError, ModuleCtx, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

const KIND: &str = "photos.album-photos";
const SHARED_KIND: &str = "photos.album-shared";
const JOB: &str = "photos.album-notice";
/// How long adding has to stop before people are told.
const QUIET: time::Duration = time::Duration::minutes(15);
/// People are told this long after the first photo, even while adding goes on.
const LONGEST: time::Duration = time::Duration::hours(2);

#[derive(Debug, Serialize, Deserialize)]
struct Payload {
    album: Uuid,
    /// The first photo not yet told about, in microseconds since the epoch.
    since: i64,
}

impl JobPayload for Payload {
    const KIND: &'static str = JOB;
}

/// "An album was shared with you", for those who can view it only because of the share.
#[derive(Debug)]
struct Shared(Arc<OnceLock<ModuleCtx>>);

/// What `share.created` carries that the notice needs.
#[derive(Deserialize)]
struct ShareCreated {
    object: GlobalId,
    actor: Option<String>,
    #[serde(default)]
    newly_viewing: Vec<String>,
}

/// The id behind `core/account:<uuid>` as events and tuples spell an account.
fn account_of(text: &str) -> Option<Uuid> {
    text.rsplit(':').next()?.parse().ok()
}

impl EventHandler for Shared {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let Ok(share) = serde_json::from_value::<ShareCreated>(event.data.clone()) else {
                return Ok(());
            };
            if share.object.module() != crate::MODULE_ID || share.object.type_name() != "album" {
                return Ok(());
            }
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            if !ctx
                .household_modules()
                .is_enabled(event.household, crate::MODULE_ID)
                .await
                .map_err(|_| code("module-state"))?
            {
                return Ok(());
            }
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            tell_of_share(ctx, tx, &share, event.subject.uuid())
                .await
                .map_err(|error| {
                    tracing::warn!(?error, "share notice not sent");
                    code("share-notice")
                })
        })
    }
}

async fn tell_of_share(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    share: &ShareCreated,
    id: Uuid,
) -> Result<(), Problem> {
    let sharer = share.actor.as_deref().and_then(account_of);
    let viewers = viewers(ctx, tx, share.object.uuid()).await?;
    let notify = ctx.notify().map_err(|error| Problem::internal(&error))?;
    let newly = share.newly_viewing.iter().filter_map(|who| account_of(who));
    for account in newly.filter(|account| Some(*account) != sharer && viewers.contains(account)) {
        let mut notice = NewNotification::new(
            account_id(account)?,
            SHARED_KIND,
            shared_sentence().write(1),
        )
        .subject(share.object.clone())
        .dedup_key(id.to_string());
        if let Some(sharer) = sharer {
            notice = notice.actor(account_id(sharer)?);
        }
        match notify.send(tx, notice).await {
            Ok(_) | Err(NotifyError::RecipientNotMember) => {}
            Err(NotifyError::ModuleDisabled) => return Ok(()),
            Err(error) => return Err(Problem::internal(&error)),
        }
    }
    Ok(())
}

/// The accounts that can view `album`.
async fn viewers(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
) -> Result<BTreeSet<Uuid>, Problem> {
    let object = ObjectRef::new("photos/album", album);
    Ok(ctx
        .authz()?
        .list_subjects(tx, &object, "view")
        .await?
        .into_iter()
        .filter(|subject| subject.type_name == "core/account")
        .map(|subject| subject.id)
        .collect())
}

/// "1 new photo" or "{n} new photos", and how Stube says it in German.
fn added_sentence() -> Sentence {
    Sentence::counted("1 new photo", "{n} new photos").counted_in(
        "de",
        "1 neues Foto",
        "{n} neue Fotos",
    )
}

fn shared_sentence() -> Sentence {
    Sentence::new("An album was shared with you")
        .in_language("de", "Ein Album wurde mit dir geteilt")
        .in_language("de-x-formal", "Ein Album wurde mit Ihnen geteilt")
}

fn added_kind() -> NotificationKind {
    NotificationKind::new(KIND, "photos-albums", "New photos in shared albums")
        .category_in("de", "Neue Fotos in geteilten Alben")
        .sentence(added_sentence())
}

fn shared_kind() -> NotificationKind {
    NotificationKind::new(SHARED_KIND, "sharing", "Shared with you")
        .category_in("de", "Mit dir geteilt")
        .category_in("de-x-formal", "Mit Ihnen geteilt")
        .sentence(shared_sentence())
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(added_kind());
    contributions.add(shared_kind());
    contributions.add(EventSubscriber::new(
        SHARED_KIND,
        ["dev.stube.core.share.created"],
        Arc::new(Shared(context.clone())),
    ));
    contributions.add(
        JobKind::new(JOB, Arc::new(Notice(context)))
            .lease(Duration::from_secs(60))
            .max_attempts(5),
    );
}

/// Has the people of `album` told once adding to it stops. Called in the transaction that
/// adds to a shared album.
pub(crate) async fn schedule(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
) -> Result<(), Problem> {
    // The transaction's own `now()`, which the added items carry as `added_at`.
    let since: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    enqueue(ctx, tx, album, since, since + QUIET).await
}

/// One waiting job per album: it looks again when the adding goes on.
async fn enqueue(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    since: OffsetDateTime,
    at: OffsetDateTime,
) -> Result<(), Problem> {
    let request = EnqueueRequest::typed(&Payload {
        album,
        since: micros(since),
    })
    .map_err(|error| Problem::internal(&error))?
    .run_at(at)
    .dedup_key(album.to_string());
    let jobs = ctx.jobs().map_err(|error| Problem::internal(&error))?;
    match jobs.enqueue(tx, request).await {
        Ok(_) | Err(JobError::ModuleDisabled) => Ok(()),
        Err(error) => Err(Problem::internal(&error)),
    }
}

fn micros(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1000).unwrap_or(i64::MAX)
}

#[derive(Debug)]
struct Notice(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for Notice {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<Payload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let done = match context.get() {
                Some(ctx) => tell(ctx, &job, &payload).await,
                None => Err(Problem::internal(&NotReady)),
            };
            match done {
                Ok(()) => JobOutcome::Done,
                Err(error) => {
                    tracing::warn!(?error, "album notice not sent");
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("album-notice").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        })
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the module is not ready")]
struct NotReady;

/// A run of adding: from the first photo until [`QUIET`] passes without one, at most
/// [`LONGEST`].
struct Burst {
    start: OffsetDateTime,
    last: OffsetDateTime,
    /// The first photo after it, if there is one.
    next: Option<OffsetDateTime>,
}

impl Burst {
    /// The first burst among `added`, which is sorted.
    fn first(added: &[OffsetDateTime]) -> Option<Self> {
        let start = *added.first()?;
        let mut burst = Self {
            start,
            last: start,
            next: None,
        };
        for &at in &added[1..] {
            if at - burst.last >= QUIET || at - start > LONGEST {
                burst.next = Some(at);
                break;
            }
            burst.last = at;
        }
        Some(burst)
    }

    /// When people are told about it.
    fn due(&self) -> OffsetDateTime {
        (self.last + QUIET).min(self.start + LONGEST)
    }
}

async fn tell(ctx: &ModuleCtx, job: &JobCtx, payload: &Payload) -> Result<(), Problem> {
    let internal = |error: sqlx::Error| Problem::internal(&error);
    let Some(scope) = job.scope() else {
        return Ok(());
    };
    let since = OffsetDateTime::from_unix_timestamp_nanos(i128::from(payload.since) * 1000)
        .map_err(|error| Problem::internal(&error))?;
    let album = payload.album;
    let mut tx = ctx.begin(&scope).await?;
    // Locked as adds lock it, so none slips in between reading and queueing the next look.
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT owner_account FROM m_photos.albums WHERE id = $1 FOR UPDATE")
            .bind(album)
            .fetch_optional(tx.conn())
            .await
            .map_err(internal)?;
    let added: Vec<OffsetDateTime> = sqlx::query_scalar(
        "SELECT added_at FROM m_photos.album_items \
         WHERE album_id = $1 AND added_at >= $2 ORDER BY added_at",
    )
    .bind(album)
    .bind(since)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    if let (Some(owner), Some(burst)) = (owner, Burst::first(&added)) {
        if OffsetDateTime::now_utc() < burst.due() {
            enqueue(ctx, &mut tx, album, burst.start, burst.due()).await?;
        } else {
            send(ctx, &mut tx, album, owner, &burst).await?;
            if let Some(next) = burst.next {
                enqueue(ctx, &mut tx, album, next, next + QUIET).await?;
            }
        }
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await
}

fn account_id(uuid: Uuid) -> Result<AccountId, Problem> {
    AccountId::from_uuid(uuid).map_err(|error| Problem::internal(&error))
}

/// Tells each person who can view `album` how many of the burst's photos are new to them.
async fn send(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    owner: Uuid,
    burst: &Burst,
) -> Result<(), Problem> {
    let internal = |error: sqlx::Error| Problem::internal(&error);
    let added: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.album_items \
         WHERE album_id = $1 AND added_at >= $2 AND added_at <= $3",
    )
    .bind(album)
    .bind(burst.start)
    .bind(burst.last)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?
    .into_iter()
    .collect();
    let mut people = viewers(ctx, tx, album).await?;
    people.insert(owner);
    let subject = GlobalId::from_parts(crate::MODULE_ID, "album", album)
        .map_err(|error| Problem::internal(&error))?;
    let notify = ctx.notify().map_err(|error| Problem::internal(&error))?;
    for account in people {
        let looked = crate::album_visits::visits(tx, account, &[album])
            .await?
            .remove(&album);
        // What the album lists for them, as its count of new photos does: no copy of a
        // photo they hid, and a Live Photo once.
        let mut listed = crate::album_viewer::from_others(tx, album, account).await?;
        listed.retain(|id| added.contains(id));
        let new =
            crate::album_visits::new_among(tx, album, account, looked, &listed, i64::MAX).await?;
        if new.is_empty() {
            continue;
        }
        let adders: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT added_by FROM m_photos.album_items \
             WHERE album_id = $1 AND asset_id = ANY($2) AND added_at >= $3 AND added_at <= $4",
        )
        .bind(album)
        .bind(&new)
        .bind(burst.start)
        .bind(burst.last)
        .fetch_all(tx.conn())
        .await
        .map_err(internal)?;
        let title = added_sentence().write(new.len() as u64);
        let mut notice = NewNotification::new(account_id(account)?, KIND, title)
            .subject(subject.clone())
            .dedup_key(format!("{album}:{}", micros(burst.start)));
        if let [adder] = adders[..] {
            notice = notice.actor(account_id(adder)?);
        }
        match notify.send(tx, notice).await {
            Ok(_) | Err(NotifyError::RecipientNotMember) => {}
            Err(NotifyError::ModuleDisabled) => return Ok(()),
            Err(error) => return Err(Problem::internal(&error)),
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use stube_sdk::authz::{Authz, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::EventId;
    use stube_sdk::jobs::{JobId, Jobs};
    use stube_sdk::notify::{Notify, SendOutcome, SubjectRead};
    use stube_sdk::{Capability, HouseholdId, Manifest, Principal};

    use super::*;
    use crate::extract::tests::{JobControl, JobsRecorder};
    use crate::http::tests::{account, asset};
    use crate::test_support::{begin, begin_event, engine, household, member, migrated};

    #[derive(Default)]
    pub(crate) struct Inbox(
        Mutex<Vec<NewNotification>>,
        pub(crate) Mutex<Vec<SubjectRead>>,
    );

    impl Notify for Inbox {
        fn send<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
            notification: NewNotification,
        ) -> BoxFuture<'a, Result<SendOutcome, NotifyError>> {
            let mut sent = self.0.lock().unwrap();
            let again = sent.iter().any(|old| {
                (old.recipient, &old.dedup_key) == (notification.recipient, &notification.dedup_key)
            });
            if !again {
                sent.push(notification);
            }
            Box::pin(async { Ok(SendOutcome::Suppressed) })
        }

        fn mark_subject_read<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
            read: SubjectRead,
        ) -> BoxFuture<'a, Result<u64, NotifyError>> {
            self.1.lock().unwrap().push(read);
            Box::pin(async { Ok(0) })
        }
    }

    /// Alice's album, shared with Bob and with Carol as contributor.
    pub(crate) struct World {
        pub(crate) db: stube_db::testing::TestDb,
        pub(crate) home: HouseholdId,
        alice: Principal,
        pub(crate) bob: Principal,
        carol: Principal,
        pub(crate) album: Uuid,
        pub(crate) context: Arc<OnceLock<ModuleCtx>>,
        jobs: Arc<JobsRecorder>,
        pub(crate) inbox: Arc<Inbox>,
    }

    fn id(principal: &Principal) -> AccountId {
        principal.account_id().unwrap()
    }

    fn ago(minutes: i64) -> OffsetDateTime {
        OffsetDateTime::now_utc() - time::Duration::minutes(minutes)
    }

    impl World {
        pub(crate) async fn new() -> Self {
            let db = migrated().await;
            let home = household(db.db(), "A").await;
            let alice = member(db.db(), home, "member").await;
            let bob = member(db.db(), home, "member").await;
            let carol = member(db.db(), home, "member").await;
            let jobs = Arc::new(JobsRecorder::default());
            let inbox = Arc::new(Inbox::default());
            let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
                Capability::Db,
                Capability::Jobs,
                Capability::Authz,
                Capability::Notify,
            ]);
            let authz: Arc<dyn Authz> =
                Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine()), "photos"));
            let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
            let jobs_service: Arc<dyn Jobs> = jobs.clone();
            let ctx = ModuleCtxBuilder::new(&manifest, json!({}), metrics)
                .tx_source(Arc::new(
                    stube_db::ModuleTxSource::new(db.db().clone(), "photos").unwrap(),
                ))
                .service(Capability::Jobs, jobs_service)
                .service(Capability::Authz, authz)
                .notify(inbox.clone())
                .sealer(Arc::new(stube_testkit::fakes::NoSealer))
                .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
                .cursors(Arc::new(stube_testkit::fakes::NoCursors))
                .build()
                .unwrap();
            let context = Arc::new(OnceLock::new());
            context.set(ctx).unwrap();
            let album = Uuid::now_v7();
            let mut tx = begin(db.db(), home).await;
            sqlx::query(
                "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
                 VALUES (core.current_household(), $1, $2, 'Trip')",
            )
            .bind(album)
            .bind(id(&alice).uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let world = Self {
                db,
                home,
                alice,
                bob,
                carol,
                album,
                context,
                jobs,
                inbox,
            };
            world
                .share(&world.alice, "owner", account(&world.alice))
                .await;
            world
                .share(&world.alice, "viewer", account(&world.bob))
                .await;
            world
                .share(&world.alice, "contributor", account(&world.carol))
                .await;
            world
        }

        async fn share(&self, by: &Principal, relation: &str, with: SubjectRef) {
            let key = TupleKey::new(ObjectRef::new("photos/album", self.album), relation, with);
            let mut tx = begin(self.db.db(), self.home).await;
            engine()
                .write(&mut tx, by, &[TupleWrite::permanent(key)], &[])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn unshare(&self, relation: &str, with: &Principal) {
            let album = ObjectRef::new("photos/album", self.album);
            let key = TupleKey::new(album, relation, account(with));
            let mut tx = begin(self.db.db(), self.home).await;
            engine()
                .write(&mut tx, &self.alice, &[], &[key])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// A photo `who` added at `at`, which the album passes on.
        async fn add(&self, who: &Principal, at: OffsetDateTime) -> Uuid {
            let mut tx = begin(self.db.db(), self.home).await;
            let photo = asset(&mut tx, who, Uuid::now_v7(), "2026-07-12 10:00:00").await;
            for statement in [
                "INSERT INTO m_photos.album_items \
                 (household_id, album_id, asset_id, added_by, added_at, first_shown_at) \
                 VALUES (core.current_household(), $1, $2, $3, $4, $4)",
                "INSERT INTO m_photos.album_grants (household_id, album_id, asset_id) \
                 SELECT core.current_household(), $1, $2 WHERE $3::uuid IS NOT NULL \
                    AND $4::timestamptz IS NOT NULL",
            ] {
                sqlx::query(statement)
                    .bind(self.album)
                    .bind(photo)
                    .bind(id(who).uuid())
                    .bind(at)
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            photo
        }

        async fn sql(&self, statement: &'static str, a: Uuid, b: Uuid) {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query(statement)
                .bind(a)
                .bind(b)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn run(&self, since: OffsetDateTime) {
            let payload = serde_json::to_string(&Payload {
                album: self.album,
                since: micros(since),
            })
            .unwrap();
            let job = JobCtx::new(JobId::new(), JOB, Some(self.home), 1, Arc::new(JobControl));
            let outcome = Notice(self.context.clone()).run(job, payload).await;
            assert_eq!(outcome, JobOutcome::Done);
        }

        /// Who was told what, by recipient.
        fn told(&self) -> Vec<(AccountId, String)> {
            let mut told: Vec<_> = self
                .inbox
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|sent| (sent.recipient, sent.title.clone()))
                .collect();
            told.sort();
            told
        }

        fn everyone(people: &[&Principal], title: &str) -> Vec<(AccountId, String)> {
            let mut told: Vec<_> = people.iter().map(|p| (id(p), title.to_owned())).collect();
            told.sort();
            told
        }

        fn queued(&self) -> Vec<EnqueueRequest> {
            self.jobs.0.lock().unwrap().clone()
        }
    }

    #[tokio::test]
    async fn first_appearance_in_a_shared_album_schedules_one_job() {
        let world = World::new().await;
        let ctx = world.context.get().unwrap();
        let owner = id(&world.alice).uuid();
        let mut tx = begin(world.db.db(), world.home).await;

        crate::curation::after_add(ctx, &mut tx, world.album, owner)
            .await
            .unwrap();

        let jobs: Vec<_> = world
            .queued()
            .into_iter()
            .filter(|j| j.kind == JOB)
            .collect();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].dedup_key, Some(world.album.to_string()));
        let due = jobs[0].run_at.unwrap() - OffsetDateTime::now_utc();
        assert!(due > time::Duration::minutes(14) && due <= QUIET, "{due}");
    }

    #[tokio::test]
    async fn unshared_album_schedules_none() {
        let world = World::new().await;
        world.unshare("viewer", &world.bob).await;
        world.unshare("contributor", &world.carol).await;
        let ctx = world.context.get().unwrap();
        let owner = id(&world.alice).uuid();
        let mut tx = begin(world.db.db(), world.home).await;

        crate::curation::after_add(ctx, &mut tx, world.album, owner)
            .await
            .unwrap();

        assert_eq!(world.queued(), []);
    }

    #[tokio::test]
    async fn sharing_alone_schedules_none() {
        let world = World::new().await;
        world.unshare("viewer", &world.bob).await;
        world.unshare("contributor", &world.carol).await;
        let mut tx = begin(world.db.db(), world.home).await;
        let file = Uuid::now_v7();
        let photo = asset(&mut tx, &world.alice, file, "2026-07-12 10:00:00").await;
        let may_pass_on = TupleKey::new(
            ObjectRef::new("files/file", file),
            "editor",
            account(&world.alice),
        );
        engine()
            .write(
                &mut tx,
                &world.alice,
                &[TupleWrite::permanent(may_pass_on)],
                &[],
            )
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
             VALUES (core.current_household(), $1, $2, $3)",
        )
        .bind(world.album)
        .bind(photo)
        .bind(id(&world.alice).uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        world
            .share(&world.alice, "viewer", account(&world.bob))
            .await;

        crate::curation::check_now(world.context.clone(), world.home, world.album).await;

        let mut tx = begin(world.db.db(), world.home).await;
        let shown: i64 = sqlx::query_scalar("SELECT count(*) FROM m_photos.album_grants")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(shown, 1, "the share passed the photo on");
        assert_eq!(world.queued(), []);
    }

    /// Delivers `share.created` for the album: Alice shared it, and `newly` gained it.
    async fn deliver_share(world: &World, share: Uuid, newly: &[&Principal]) {
        let newly: Vec<String> = newly
            .iter()
            .map(|who| ObjectRef::new("core/account", id(who).uuid()).to_string())
            .collect();
        let event = EventEnvelope::new(
            EventId::new(),
            world.home,
            "core",
            "dev.stube.core.share.created",
            GlobalId::from_parts("core", "share", share).unwrap(),
            json!({
                "object": GlobalId::from_parts("photos", "album", world.album).unwrap(),
                "actor": ObjectRef::new("core/account", id(&world.alice).uuid()).to_string(),
                "newly_viewing": newly,
            }),
            OffsetDateTime::now_utc(),
        );
        let (tx, scope) = begin_event(world.db.db(), world.home, "shared").await;
        let mut delivery = DeliveryTx::household(tx, scope);
        Shared(world.context.clone())
            .handle(&mut delivery, &event)
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();
    }

    #[tokio::test]
    async fn sharing_with_a_person_tells_them() {
        let world = World::new().await;

        deliver_share(&world, Uuid::now_v7(), &[&world.bob]).await;

        let sent = world.inbox.0.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].recipient, id(&world.bob));
        assert_eq!(sent[0].kind, SHARED_KIND);
        // The title as written is one that the kind knows how to say.
        assert_eq!(
            shared_kind().title_in(sent[0].title.clone(), "de"),
            "Ein Album wurde mit dir geteilt"
        );
        assert_eq!(sent[0].title, "An album was shared with you");
        assert_eq!(sent[0].body, "");
        assert_eq!(sent[0].actor, Some(id(&world.alice)));
        let album = GlobalId::from_parts("photos", "album", world.album).unwrap();
        assert_eq!(sent[0].subject, Some(album));
    }

    #[tokio::test]
    async fn sharing_with_the_household_tells_only_new_viewers() {
        let world = World::new().await;
        let outsider = member(world.db.db(), world.home, "member").await;

        // Bob viewed already; the outsider is named but cannot view.
        deliver_share(&world, Uuid::now_v7(), &[&world.carol, &outsider]).await;

        assert_eq!(
            world.told(),
            World::everyone(&[&world.carol], "An album was shared with you")
        );
    }

    #[tokio::test]
    async fn the_sharer_is_not_told() {
        let world = World::new().await;

        deliver_share(&world, Uuid::now_v7(), &[&world.alice]).await;

        assert_eq!(world.told(), []);
    }

    #[tokio::test]
    async fn a_redelivered_share_tells_once() {
        let world = World::new().await;
        let share = Uuid::now_v7();

        deliver_share(&world, share, &[&world.bob]).await;
        deliver_share(&world, share, &[&world.bob]).await;

        assert_eq!(world.told().len(), 1);
    }

    #[tokio::test]
    async fn waits_fifteen_quiet_minutes() {
        let world = World::new().await;
        world.add(&world.alice, ago(20)).await;
        world.add(&world.alice, ago(10)).await;

        world.run(ago(21)).await;

        assert_eq!(world.told(), []);
        let jobs = world.queued();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].dedup_key, Some(world.album.to_string()));
        let due = jobs[0].run_at.unwrap() - OffsetDateTime::now_utc();
        assert!(due > time::Duration::minutes(4) && due <= time::Duration::minutes(5));
    }

    #[tokio::test]
    async fn sends_after_two_hours_of_adding() {
        let world = World::new().await;
        let first = ago(135);
        for step in 0..14 {
            let at = first + time::Duration::minutes(step * 10);
            world.add(&world.alice, at).await;
        }

        world.run(ago(136)).await;

        let others = World::everyone(&[&world.bob, &world.carol], "13 new photos");
        assert_eq!(world.told(), others);
        let written = world.told()[0].1.clone();
        assert_eq!(added_kind().title_in(written, "de"), "13 neue Fotos");
        assert_eq!(world.queued().len(), 1, "the fourteenth is told later");
    }

    #[tokio::test]
    async fn own_photos_are_not_counted() {
        let world = World::new().await;
        world.add(&world.carol, ago(20)).await;

        world.run(ago(21)).await;

        let others = World::everyone(&[&world.alice, &world.bob], "1 new photo");
        assert_eq!(world.told(), others);
        let written = world.told()[0].1.clone();
        assert_eq!(added_kind().title_in(written, "de"), "1 neues Foto");
    }

    #[tokio::test]
    async fn looked_since_is_not_told() {
        let world = World::new().await;
        world.add(&world.alice, ago(20)).await;
        world
            .sql(
                "INSERT INTO m_photos.album_visits (household_id, account_id, album_id, looked_at) \
                 VALUES (core.current_household(), $2, $1, now())",
                world.album,
                id(&world.bob).uuid(),
            )
            .await;

        world.run(ago(21)).await;

        assert_eq!(
            world.told(),
            World::everyone(&[&world.carol], "1 new photo")
        );
    }

    #[tokio::test]
    async fn removed_photos_are_not_counted() {
        let world = World::new().await;
        let gone = world.add(&world.alice, ago(20)).await;
        world
            .sql(
                "DELETE FROM m_photos.album_items WHERE album_id = $1 AND asset_id = $2",
                world.album,
                gone,
            )
            .await;

        world.run(ago(21)).await;

        assert_eq!(world.told(), []);
    }

    /// Gives each photo the same bytes.
    async fn identical(world: &World, photos: &[Uuid]) {
        for photo in photos {
            world
                .sql(
                    "UPDATE m_photos.assets SET content_blake3 = sha256($2::uuid::text::bytea) \
                     WHERE id = $1",
                    *photo,
                    world.album,
                )
                .await;
        }
    }

    #[tokio::test]
    async fn identical_copy_of_a_hidden_photo_is_not_counted() {
        let world = World::new().await;
        let hidden = world.add(&world.alice, ago(300)).await;
        let copy = world.add(&world.alice, ago(20)).await;
        identical(&world, &[hidden, copy]).await;
        world
            .sql(
                "INSERT INTO m_photos.asset_account_state \
                 (household_id, asset_id, account_id, hidden) \
                 VALUES (core.current_household(), $1, $2, true)",
                hidden,
                id(&world.bob).uuid(),
            )
            .await;

        world.run(ago(21)).await;

        assert_eq!(
            world.told(),
            World::everyone(&[&world.carol], "1 new photo")
        );
    }

    #[tokio::test]
    async fn a_live_photo_counts_once() {
        let world = World::new().await;
        let still = world.add(&world.alice, ago(20)).await;
        let clip = world.add(&world.alice, ago(20)).await;
        let space = Uuid::now_v7();
        world
            .sql(
                "UPDATE m_photos.assets SET space_id = $2, file_etag = 'e' WHERE id = $1",
                still,
                space,
            )
            .await;
        world
            .sql(
                "UPDATE m_photos.assets SET space_id = $2, file_etag = 'e', kind = 'video' \
                 WHERE id = $1",
                clip,
                space,
            )
            .await;
        world
            .sql(
                "UPDATE m_photos.assets SET motion_of = $2 WHERE id = $1",
                clip,
                still,
            )
            .await;

        world.run(ago(21)).await;

        assert_eq!(
            world.told(),
            World::everyone(&[&world.bob, &world.carol], "1 new photo")
        );
    }

    /// The album lists two identical copies others added, so both count.
    #[tokio::test]
    async fn identical_copies_in_one_burst_count_as_the_album_lists_them() {
        let world = World::new().await;
        let one = world.add(&world.alice, ago(20)).await;
        let two = world.add(&world.alice, ago(20)).await;
        identical(&world, &[one, two]).await;

        world.run(ago(21)).await;

        assert_eq!(
            world.told(),
            World::everyone(&[&world.bob, &world.carol], "2 new photos")
        );
    }

    #[tokio::test]
    async fn without_access_is_not_told() {
        let world = World::new().await;
        world.add(&world.alice, ago(20)).await;
        world.unshare("viewer", &world.bob).await;

        world.run(ago(21)).await;

        assert_eq!(
            world.told(),
            World::everyone(&[&world.carol], "1 new photo")
        );
    }

    #[tokio::test]
    async fn link_only_tells_nobody() {
        let world = World::new().await;
        world.unshare("viewer", &world.bob).await;
        world.unshare("contributor", &world.carol).await;
        let photo = world.add(&world.alice, ago(20)).await;
        // Albums take no links: a link reaches single photos.
        let link = SubjectRef::new("core/link", Uuid::now_v7());
        let asset = ObjectRef::new("photos/asset", photo);
        let key = TupleKey::new(asset, "viewer", link);
        let mut tx = begin(world.db.db(), world.home).await;
        engine()
            .write(&mut tx, &world.alice, &[TupleWrite::permanent(key)], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        world.run(ago(21)).await;

        assert_eq!(world.told(), []);
    }

    #[tokio::test]
    async fn one_adder_is_the_actor() {
        let world = World::new().await;
        world.add(&world.alice, ago(22)).await;
        world.add(&world.carol, ago(20)).await;

        world.run(ago(23)).await;

        let actors: Vec<_> = world
            .inbox
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|sent| (sent.recipient, sent.actor))
            .collect();
        for (who, actor) in [
            (&world.alice, Some(id(&world.carol))),
            (&world.bob, None),
            (&world.carol, Some(id(&world.alice))),
        ] {
            assert!(actors.contains(&(id(who), actor)), "{actors:?}");
        }
    }

    #[tokio::test]
    async fn stored_text_has_no_names() {
        let world = World::new().await;
        world.add(&world.alice, ago(20)).await;

        world.run(ago(21)).await;

        let sent = world.inbox.0.lock().unwrap().clone();
        let subject = GlobalId::from_parts("photos", "album", world.album).unwrap();
        for sent in sent {
            assert_eq!(sent.kind, KIND);
            assert_eq!(sent.title, "1 new photo");
            assert_eq!(sent.body, "");
            assert_eq!(sent.subject, Some(subject.clone()));
        }
    }

    #[tokio::test]
    async fn a_retried_job_tells_once() {
        let world = World::new().await;
        world.add(&world.alice, ago(20)).await;

        world.run(ago(21)).await;
        world.run(ago(21)).await;

        assert_eq!(world.told().len(), 2);
    }
}
