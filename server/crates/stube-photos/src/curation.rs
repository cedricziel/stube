//! Which photos a shared album shows other people (change `photos-family-albums`, design 3).
//!
//! An `in_album` tuple is what lets an album's viewers see a photo. `photos.curation-check`
//! writes it only while the album's owner may pass the photo on (`curate`) and removes it
//! once they may not. `album_grants` mirrors the tuples, so a check changes only what differs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobHandler, JobKind, JobOutcome, JobPayload,
    RecurringJob,
};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{AccountId, BoxFuture, Contributions, GlobalId, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use crate::extract::{permanent, retry};

const CHECK_KIND: &str = "photos.curation-check";

/// The check of one album that a person just shared or added to.
const NOW_KIND: &str = "photos.curation-now";

/// How long that check waits, so that photos added one after the other are checked together.
const SOON: Duration = Duration::from_secs(1);

/// How long a check waits, so that a burst of changes is checked once.
const DEBOUNCE: Duration = Duration::from_secs(30);

/// The most tuples one job writes or removes; the rest continues in another job.
pub(crate) const BUDGET: usize = 2000;

#[derive(Debug, Serialize, Deserialize)]
struct NowPayload {
    album: Uuid,
}

impl JobPayload for NowPayload {
    const KIND: &'static str = NOW_KIND;
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CheckPayload {}

impl JobPayload for CheckPayload {
    const KIND: &'static str = CHECK_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(
            CHECK_KIND,
            Arc::new(CheckJob {
                context: context.clone(),
                budget: BUDGET,
            }),
        )
        .queue("photos")
        .lease(Duration::from_secs(300))
        .max_attempts(5),
    );
    // Not on the photos queue, where a backup's work would hold it up.
    contributions.add(
        JobKind::new(
            NOW_KIND,
            Arc::new(NowJob {
                context: context.clone(),
                budget: BUDGET,
            }),
        )
        .priority(1)
        .lease(Duration::from_secs(300))
        .max_attempts(5),
    );
    // For what publishes no event: an expiring share, a membership change.
    contributions.add(RecurringJob::new(CHECK_KIND, CHECK_KIND, "41 * * * *").per_household());
    contributions.add(EventSubscriber::new(
        CHECK_KIND,
        [
            "dev.stube.core.share.created",
            "dev.stube.core.share.updated",
            "dev.stube.core.share.deleted",
            "dev.stube.core.share.left",
            "dev.stube.files.file.updated",
            "dev.stube.files.file.moved",
            "dev.stube.files.file.trashed",
            "dev.stube.files.file.restored",
            "dev.stube.files.file.deleted",
            "dev.stube.files.folder.updated",
            "dev.stube.files.folder.moved",
            "dev.stube.files.folder.trashed",
            "dev.stube.files.folder.restored",
            "dev.stube.files.folder.deleted",
        ],
        Arc::new(Changes(context)),
    ));
}

/// Enqueues one check for the household, unless one is already waiting.
pub(crate) async fn enqueue_check(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::typed(&CheckPayload::default())
        .map_err(|_| ErrorCode::PAYLOAD_INVALID)?
        .run_at(OffsetDateTime::now_utc() + DEBOUNCE)
        .dedup_key("household");
    let jobs = ctx.jobs().map_err(|_| code("jobs-unavailable"))?;
    match jobs.enqueue(tx, request).await {
        Ok(_) | Err(JobError::ModuleDisabled) => Ok(()),
        Err(_) => Err(code("curation-enqueue")),
    }
}

/// Queues a check of `album` alone, due almost at once. Its key keeps it apart from a
/// household's waiting check, which would otherwise swallow it.
async fn enqueue_now(ctx: &ModuleCtx, tx: &mut HouseholdTx, album: Uuid) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::typed(&NowPayload { album })
        .map_err(|_| ErrorCode::PAYLOAD_INVALID)?
        .run_at(OffsetDateTime::now_utc() + SOON)
        .dedup_key(format!("album:{album}"));
    let jobs = ctx.jobs().map_err(|_| code("jobs-unavailable"))?;
    match jobs.enqueue(tx, request).await {
        Ok(_) | Err(JobError::ModuleDisabled) => Ok(()),
        Err(_) => Err(code("curation-enqueue")),
    }
}

/// The album a new, changed or removed share is on, if it is on one. An expiring share
/// publishes nothing and waits for the recurring check.
fn shared_album(event: &EventEnvelope) -> Option<Uuid> {
    if !matches!(
        event.type_.as_str(),
        "dev.stube.core.share.created"
            | "dev.stube.core.share.updated"
            | "dev.stube.core.share.deleted"
            | "dev.stube.core.share.left"
    ) {
        return None;
    }
    let object: GlobalId = event.data["object"].as_str()?.parse().ok()?;
    (object.module() == crate::MODULE_ID && object.type_name() == "album").then(|| object.uuid())
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[derive(Debug)]
struct Changes(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Changes {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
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
            match shared_album(event) {
                Some(album) => enqueue_now(ctx, tx, album).await,
                None => enqueue_check(ctx, tx).await,
            }
        })
    }
}

/// Whether anyone but `owner` can view `album`.
pub(crate) async fn shared(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
) -> Result<bool, Problem> {
    let object = ObjectRef::new("photos/album", album);
    let viewers = authz.list_subjects(tx, &object, "view").await?;
    let owner = SubjectRef::new("core/account", owner);
    Ok(viewers.iter().any(|viewer| *viewer != owner))
}

/// Has a shared album's new photos checked.
pub(crate) async fn after_add(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    owner: Uuid,
) -> Result<(), Problem> {
    if shared(tx, ctx.authz()?, album, owner).await? {
        enqueue_now(ctx, tx, album)
            .await
            .map_err(|error| Problem::internal(&JobFailed(error)))?;
        crate::album_notices::schedule(ctx, tx, album).await?;
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("the curation check could not be queued: {0:?}")]
pub(crate) struct JobFailed(pub(crate) ErrorCode);

/// Ends what `removed` photos granted through `album`, in the transaction that removes them,
/// so that viewers lose them at their next request. That includes the clip of a removed Live
/// Photo that the album never held as an item of its own.
pub(crate) async fn after_remove(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    removed: &[Uuid],
) -> Result<(), Problem> {
    // Someone else's row may hold a removed photo, or an identical one, in the album still.
    let stays: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM album_items i JOIN assets a \
           ON a.household_id = i.household_id AND a.id = i.asset_id \
          WHERE i.album_id = $1 AND (a.id = ANY($2) OR a.content_blake3 IN ( \
            SELECT content_blake3 FROM assets WHERE id = ANY($2))))",
    )
    .bind(album)
    .bind(removed)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if stays {
        let owner: Uuid = sqlx::query_scalar("SELECT owner_account FROM albums WHERE id = $1")
            .bind(album)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
        return judge_again(ctx, tx, principal, album, owner).await;
    }
    let granted: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM album_grants g WHERE g.album_id = $1 AND (g.asset_id = ANY($2) OR ( \
           g.asset_id IN (SELECT id FROM m_photos.assets WHERE motion_of = ANY($2)) \
           AND g.asset_id NOT IN (SELECT asset_id FROM album_items WHERE album_id = $1))) \
         RETURNING g.asset_id",
    )
    .bind(album)
    .bind(removed)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if !granted.is_empty() {
        let keys: Vec<TupleKey> = granted.iter().map(|id| grant(album, *id)).collect();
        ctx.authz()?.write(tx, principal, &[], &keys).await?;
    }
    Ok(())
}

/// What a pairing job did to the clips shared albums pass on, in the job's own transaction.
///
/// A clip freed from its still is an ordinary video again, so the access it had only through
/// that still ends here, not at the next hourly check: every grant of a cleared clip in an
/// album that does not hold it as an item of its own goes, with its `in_album` tuple. A clip
/// paired again in the same plan loses it too, and the check gives it back. The albums are
/// locked in id order before their grants change, as a check and a removal lock an album row
/// first; nothing locks an album before taking the pairing lock, so the order is the same
/// for all of them. A check is queued whenever pairs changed, so a new or moved pair is put
/// right soon.
pub(crate) async fn after_pairing(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    outcome: &crate::pairing_apply::Outcome,
) -> Result<(), Problem> {
    if outcome.cleared.is_empty() && outcome.set.is_empty() {
        return Ok(());
    }
    if !outcome.cleared.is_empty() {
        let albums: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM m_photos.albums WHERE id IN ( \
               SELECT g.album_id FROM m_photos.album_grants g WHERE g.asset_id = ANY($1) \
                 AND NOT EXISTS (SELECT 1 FROM m_photos.album_items i \
                                  WHERE i.album_id = g.album_id AND i.asset_id = g.asset_id)) \
             ORDER BY id FOR UPDATE",
        )
        .bind(&outcome.cleared)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let ended: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "DELETE FROM m_photos.album_grants g \
              WHERE g.asset_id = ANY($1) AND g.album_id = ANY($2) \
                AND NOT EXISTS (SELECT 1 FROM m_photos.album_items i \
                                 WHERE i.album_id = g.album_id AND i.asset_id = g.asset_id) \
             RETURNING g.album_id, g.asset_id",
        )
        .bind(&outcome.cleared)
        .bind(&albums)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let keys: Vec<TupleKey> = ended.iter().map(|&(album, id)| grant(album, id)).collect();
        for chunk in keys.chunks(BUDGET) {
            ctx.authz()?.write_scoped(tx, scope, &[], chunk).await?;
        }
    }
    enqueue_check(ctx, tx)
        .await
        .map_err(|error| Problem::internal(&JobFailed(error)))
}

fn grant(album: Uuid, asset: Uuid) -> TupleKey {
    TupleKey::new(
        ObjectRef::new("photos/asset", asset),
        "in_album",
        SubjectRef::new("photos/album", album),
    )
}

#[cfg(test)]
pub(crate) fn check_job(context: Arc<OnceLock<ModuleCtx>>) -> impl JobHandler {
    CheckJob {
        context,
        budget: BUDGET,
    }
}

struct CheckJob {
    context: Arc<OnceLock<ModuleCtx>>,
    budget: usize,
}

impl JobHandler for CheckJob {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.context.clone();
        let budget = self.budget;
        Box::pin(async move {
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return permanent("wrong-scope");
            };
            match check(ctx, &job, &scope, budget).await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(?problem, "photos.curation-check failed");
                    retry("curation-check")
                }
            }
        })
    }
}

/// The check that follows a share, for tests elsewhere in the crate.
#[cfg(test)]
pub(crate) async fn check_now(
    context: Arc<OnceLock<ModuleCtx>>,
    home: stube_sdk::HouseholdId,
    album: Uuid,
) {
    let job = JobCtx::new(
        stube_sdk::jobs::JobId::new(),
        NOW_KIND,
        Some(home),
        1,
        Arc::new(crate::extract::tests::JobControl),
    );
    let payload = serde_json::json!({ "album": album }).to_string();
    let outcome = NowJob {
        context,
        budget: BUDGET,
    }
    .run(job, payload)
    .await;
    assert_eq!(outcome, JobOutcome::Done);
}

struct NowJob {
    context: Arc<OnceLock<ModuleCtx>>,
    budget: usize,
}

impl JobHandler for NowJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.context.clone();
        let budget = self.budget;
        Box::pin(async move {
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return permanent("wrong-scope");
            };
            let Ok(NowPayload { album }) = serde_json::from_str(&payload) else {
                return permanent("payload");
            };
            match check_one(ctx, &job, &scope, album, budget).await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(?problem, "photos.curation-now failed");
                    retry("curation-check")
                }
            }
        })
    }
}

/// Checks `album`, and queues the rest of a large one to follow without delay.
async fn check_one(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: &TxScope,
    album: Uuid,
    budget: usize,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    if check_album(ctx, &mut tx, scope, album, budget).await? == budget {
        let next = EnqueueRequest::typed(&NowPayload { album })
            .map_err(|error| Problem::internal(&error))?;
        ctx.jobs()
            .map_err(|error| Problem::internal(&error))?
            .enqueue(&mut tx, next)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(())
}

/// Checks every album that is shared or still grants something, one transaction each.
async fn check(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: &TxScope,
    budget: usize,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let albums: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM m_photos.albums ORDER BY id")
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let mut left = budget;
    for album in albums {
        let mut tx = ctx.begin(scope).await?;
        left -= check_album(ctx, &mut tx, scope, album, left).await?;
        tx.commit().await?;
        if left == 0 {
            break;
        }
    }
    let mut tx = ctx.begin(scope).await?;
    if left == 0 {
        let next = EnqueueRequest::typed(&CheckPayload::default())
            .map_err(|error| Problem::internal(&error))?;
        ctx.jobs()
            .map_err(|error| Problem::internal(&error))?
            .enqueue(&mut tx, next)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(())
}

/// Brings one album's grants up to date, changing at most `budget` of them, and says how many
/// it changed.
pub(crate) async fn check_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    album: Uuid,
    budget: usize,
) -> Result<usize, Problem> {
    // Before the album row, the order of every pairing job (it takes this lock, then the albums
    // of the clips it freed), so a pair is not cleared between reading it and writing its grant.
    crate::sidecar::lock_pairing(tx)
        .await
        .map_err(|error| Problem::internal(&error))?;
    // Locked as adds and removals lock it, so neither slips in between reading and writing.
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT owner_account FROM m_photos.albums WHERE id = $1 FOR UPDATE")
            .bind(album)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    let Some(owner) = owner else {
        return Ok(0);
    };
    let authz = ctx.authz()?;
    crate::album_visits::prune(tx, authz, album, owner).await?;
    let Change {
        mut remove,
        mut add,
    } = change(tx, authz, album, owner).await?;
    remove.truncate(budget);
    add.truncate(budget - remove.len());
    if remove.is_empty() && add.is_empty() {
        return Ok(0);
    }
    let (writes, keys) = mirror(tx, album, &add, &remove).await?;
    authz.write_scoped(tx, scope, &writes, &keys).await?;
    crate::album_visits::first_shown(tx, album, &add).await?;
    Ok(remove.len() + add.len())
}

/// Brings `album`'s grants up to date in a request's own transaction, so that a photo which
/// stays in the album never leaves its viewers in between. The caller took the pairing lock
/// before the album row.
async fn judge_again(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    owner: Uuid,
) -> Result<(), Problem> {
    let authz = ctx.authz()?;
    let Change { remove, add } = change(tx, authz, album, owner).await?;
    let (writes, keys) = mirror(tx, album, &add, &remove).await?;
    for chunk in keys.chunks(BUDGET) {
        authz.write(tx, principal, &[], chunk).await?;
    }
    for chunk in writes.chunks(BUDGET) {
        authz.write(tx, principal, chunk, &[]).await?;
    }
    crate::album_visits::first_shown(tx, album, &add).await
}

/// The grants `album` is to lose and to gain.
struct Change {
    remove: Vec<Uuid>,
    add: Vec<Uuid>,
}

async fn change(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
) -> Result<Change, Problem> {
    let granted: BTreeSet<Uuid> =
        sqlx::query_scalar("SELECT asset_id FROM m_photos.album_grants WHERE album_id = $1")
            .bind(album)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
            .into_iter()
            .collect();
    let wanted = if crate::members::settle(tx, authz, album, owner).await? {
        // The leaver's rights cannot be judged any more; those of the others still can.
        let kept = crate::members::kept(tx, album, owner).await?;
        passed_on(tx, authz, album, owner, Some(&kept)).await?
    } else if shared(tx, authz, album, owner).await? {
        passed_on(tx, authz, album, owner, None).await?
    } else {
        BTreeSet::new()
    };
    Ok(Change {
        remove: granted.difference(&wanted).copied().collect(),
        add: wanted.difference(&granted).copied().collect(),
    })
}

/// Records the change in `album_grants` and returns the tuples that carry it out.
async fn mirror(
    tx: &mut HouseholdTx,
    album: Uuid,
    add: &[Uuid],
    remove: &[Uuid],
) -> Result<(Vec<TupleWrite>, Vec<TupleKey>), Problem> {
    sqlx::query("DELETE FROM m_photos.album_grants WHERE album_id = $1 AND asset_id = ANY($2)")
        .bind(album)
        .bind(remove)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    sqlx::query(
        "INSERT INTO m_photos.album_grants (household_id, album_id, asset_id) \
         SELECT core.current_household(), $1, unnest($2::uuid[])",
    )
    .bind(album)
    .bind(add)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let writes = add
        .iter()
        .map(|id| TupleWrite::permanent(grant(album, *id)))
        .collect();
    let keys = remove.iter().map(|id| grant(album, *id)).collect();
    Ok((writes, keys))
}

/// The photos `album` shows other people, each judged by who added it (change
/// `photos-album-contributors`, decision 2), with the paired clip of a Live Photo. Of
/// identical photos the one added first is shown.
///
/// `left` is what a left-behind album keeps of its owner's photos; their rights are not
/// asked then.
pub(crate) async fn passed_on(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
    left: Option<&BTreeSet<Uuid>>,
) -> Result<BTreeSet<Uuid>, Problem> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT asset_id, added_by FROM m_photos.album_items WHERE album_id = $1 \
         ORDER BY added_at, asset_id, added_by",
    )
    .bind(album)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut by_adder: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for &(asset, adder) in &rows {
        by_adder.entry(adder).or_default().insert(asset);
    }
    let mut passing: HashMap<(Uuid, Uuid), Vec<Uuid>> = HashMap::new();
    for (adder, items) in by_adder {
        let (shown, allowed) = match left {
            Some(kept) if adder == owner => {
                let shown: Vec<Uuid> = items.intersection(kept).copied().collect();
                (shown, kept.iter().copied().collect())
            }
            _ => may_pass_on(tx, authz, album, owner, adder, &items).await?,
        };
        let clips = clips_of(tx, &shown, &allowed).await?;
        for id in shown {
            let clip = clips.iter().filter(|(still, _)| *still == id);
            passing.insert((id, adder), clip.map(|(_, clip)| *clip).collect());
        }
    }
    let ids: Vec<Uuid> = passing.keys().map(|(id, _)| *id).collect();
    let content = content_of(tx, &ids).await?;
    let mut taken = HashSet::new();
    let mut wanted = BTreeSet::new();
    for row in rows {
        let Some(clips) = passing.get(&row) else {
            continue;
        };
        if content.get(&row.0).is_none_or(|key| taken.insert(key)) {
            wanted.insert(row.0);
            wanted.extend(clips);
        }
    }
    Ok(wanted)
}

/// Of the `ids` that more than one person holds in `album`, the rows whose adder cannot pass
/// the asset on now, so that the list names one who can.
pub(crate) async fn failing_rows(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>, Problem> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT asset_id, added_by FROM m_photos.album_items i \
         WHERE album_id = $1 AND asset_id = ANY($2) AND EXISTS ( \
           SELECT 1 FROM m_photos.album_items o WHERE o.album_id = i.album_id \
              AND o.asset_id = i.asset_id AND o.added_by <> i.added_by)",
    )
    .bind(album)
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut by_adder: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for (asset, adder) in rows {
        by_adder.entry(adder).or_default().insert(asset);
    }
    let mut failing = Vec::new();
    for (adder, items) in by_adder {
        let (shown, _) = may_pass_on(tx, authz, album, owner, adder, &items).await?;
        let shown: HashSet<Uuid> = shown.into_iter().collect();
        failing.extend(
            items
                .into_iter()
                .filter(|asset| !shown.contains(asset))
                .map(|asset| (asset, adder)),
        );
    }
    Ok(failing)
}

/// What `adder`'s own photos in `album` would show, whatever others added: what their count
/// of photos not shown to others is taken from.
pub(crate) async fn passed_on_by(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
    adder: Uuid,
) -> Result<Vec<Uuid>, Problem> {
    let items: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.album_items WHERE album_id = $1 AND added_by = $2",
    )
    .bind(album)
    .bind(adder)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .into_iter()
    .collect();
    let (mut shown, allowed) = may_pass_on(tx, authz, album, owner, adder, &items).await?;
    let clips = clips_of(tx, &shown, &allowed).await?;
    shown.extend(clips.into_iter().map(|(_, clip)| clip));
    Ok(shown)
}

/// Of the photos `adder` put into `album`, those they may still pass on, and every asset of
/// those and their clips that they hold `curate` on.
async fn may_pass_on(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
    adder: Uuid,
    items: &BTreeSet<Uuid>,
) -> Result<(Vec<Uuid>, Vec<Uuid>), Problem> {
    let account = AccountId::from_uuid(adder).map_err(|error| Problem::internal(&error))?;
    // Whoever cannot see the album could not take the photo back. An owner made a guest
    // sees nothing for a while and is still the owner.
    if adder != owner {
        let object = [ObjectRef::new("photos/album", album)];
        if authz.check_batch_as(tx, account, "view", &object).await? != [true] {
            return Ok((Vec::new(), Vec::new()));
        }
    }
    let own: Vec<Uuid> = items.iter().copied().collect();
    let clips: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM m_photos.assets WHERE motion_of = ANY($1)")
            .bind(&own)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    let ids: Vec<Uuid> = items.iter().copied().chain(clips).collect();
    let mut curated = Vec::new();
    for chunk in ids.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|id| ObjectRef::new("photos/asset", *id))
            .collect();
        let answers = authz
            .check_batch_as(tx, account, "curate", &objects)
            .await?;
        curated.extend(
            chunk
                .iter()
                .zip(answers)
                .filter(|(_, curate)| *curate)
                .map(|(id, _)| *id),
        );
    }
    let listed = crate::copies::resolve(tx, &curated, Some(adder)).await?;
    let shown = listed
        .ids
        .iter()
        .zip(&listed.hidden)
        .filter(|(id, hidden)| !**hidden && items.contains(*id))
        .map(|(id, _)| *id)
        .collect();
    Ok((shown, curated))
}

/// The `(still, clip)` pairs among `stills` whose clip is one of `allowed`.
async fn clips_of(
    tx: &mut HouseholdTx,
    stills: &[Uuid],
    allowed: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>, Problem> {
    sqlx::query_as(concat!(
        "SELECT s.id, c.id FROM m_photos.assets c JOIN m_photos.assets s \
           ON s.household_id = c.household_id AND s.id = c.motion_of \
          WHERE s.id = ANY($1) AND c.id = ANY($2) AND c.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("c", "s")
    ))
    .bind(stills)
    .bind(allowed)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// What makes two of `ids` the same photo: the content, and for a Live Photo both halves.
/// An asset whose content is not read yet is the same as no other.
pub(crate) async fn content_of(
    tx: &mut HouseholdTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (Vec<u8>, Option<Vec<u8>>)>, Problem> {
    let rows: Vec<(Uuid, Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(concat!(
        "SELECT s.id, s.content_blake3, c.content_blake3 FROM m_photos.assets s \
           LEFT JOIN m_photos.assets c ON c.household_id = s.household_id \
            AND c.motion_of = s.id AND c.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("c", "s"),
        " WHERE s.id = ANY($1) AND s.content_blake3 IS NOT NULL"
    ))
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows
        .into_iter()
        .map(|(id, content, motion)| (id, (content, motion)))
        .collect())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use stube_sdk::authz::Authz;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::EventId;
    use stube_sdk::jobs::{JobId, Jobs};
    use stube_sdk::{Capability, GlobalId, HouseholdId, Manifest};

    use super::*;
    use crate::extract::tests::{JobControl, JobsRecorder};
    use crate::http::tests::{account, asset};
    use crate::test_support::{
        begin, begin_event, engine, household, member, migrated, wait_for_lock_waiter,
    };

    /// Alice's album, shared with Bob; Carol owns files of her own.
    struct World {
        db: stube_db::testing::TestDb,
        home: HouseholdId,
        alice: Principal,
        bob: Principal,
        carol: Principal,
        album: Uuid,
        context: Arc<OnceLock<ModuleCtx>>,
        jobs: Arc<JobsRecorder>,
    }

    fn file(id: Uuid) -> ObjectRef {
        ObjectRef::new("files/file", id)
    }

    impl World {
        async fn new(alice_role: &str) -> Self {
            let db = migrated().await;
            let home = household(db.db(), "A").await;
            let alice = member(db.db(), home, alice_role).await;
            let bob = member(db.db(), home, "member").await;
            let carol = member(db.db(), home, "member").await;
            let jobs = Arc::new(JobsRecorder::default());
            let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
                Capability::Db,
                Capability::Jobs,
                Capability::Authz,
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
            .bind(alice.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            let object = ObjectRef::new("photos/album", album);
            let tuples = [
                TupleWrite::permanent(TupleKey::new(object.clone(), "owner", account(&alice))),
                TupleWrite::permanent(TupleKey::new(object, "viewer", account(&bob))),
            ];
            engine().write(&mut tx, &alice, &tuples, &[]).await.unwrap();
            tx.commit().await.unwrap();
            Self {
                db,
                home,
                alice,
                bob,
                carol,
                album,
                context,
                jobs,
            }
        }

        /// A photo of `owner`'s file, in Alice's album, with `content` for its bytes.
        async fn photo(&self, owner: &Principal, content: u8) -> (Uuid, Uuid) {
            let file_id = Uuid::now_v7();
            let mut tx = begin(self.db.db(), self.home).await;
            let id = asset(&mut tx, owner, file_id, "2026-07-12 10:00:00").await;
            sqlx::query(
                "UPDATE m_photos.assets SET content_blake3 = decode(repeat($2, 32), 'hex') \
                 WHERE id = $1",
            )
            .bind(id)
            .bind(format!("{content:02x}"))
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $2, $3)",
            )
            .bind(self.album)
            .bind(id)
            .bind(self.alice.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            (id, file_id)
        }

        /// `maker` grants `friend` the `relation` on a file.
        async fn grant_file(
            &self,
            maker: &Principal,
            file_id: Uuid,
            relation: &str,
            friend: &Principal,
        ) -> TupleKey {
            let key = TupleKey::new(file(file_id), relation, account(friend));
            let mut tx = begin(self.db.db(), self.home).await;
            let write = [TupleWrite::permanent(key.clone())];
            engine().write(&mut tx, maker, &write, &[]).await.unwrap();
            tx.commit().await.unwrap();
            key
        }

        /// Alice's own photo: one she may edit.
        async fn mine(&self, content: u8) -> Uuid {
            let (id, file_id) = self.photo(&self.alice, content).await;
            self.grant_file(&self.alice, file_id, "editor", &self.alice)
                .await;
            id
        }

        async fn check_with(&self, budget: usize) {
            let job = JobCtx::new(
                JobId::new(),
                CHECK_KIND,
                Some(self.home),
                1,
                Arc::new(JobControl),
            );
            let outcome = CheckJob {
                context: self.context.clone(),
                budget,
            }
            .run(job, "{}".to_owned())
            .await;
            assert_eq!(outcome, JobOutcome::Done);
        }

        async fn run_now(&self, payload: &str, budget: usize) {
            let job = JobCtx::new(
                JobId::new(),
                NOW_KIND,
                Some(self.home),
                1,
                Arc::new(JobControl),
            );
            let outcome = NowJob {
                context: self.context.clone(),
                budget,
            }
            .run(job, payload.to_owned())
            .await;
            assert_eq!(outcome, JobOutcome::Done);
        }

        async fn check(&self) {
            self.check_with(BUDGET).await;
        }

        async fn sql(&self, statement: &'static str, id: Uuid) {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query(statement)
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Whether Bob can view each of `ids`.
        async fn bob_sees<const N: usize>(&self, ids: [Uuid; N]) -> [bool; N] {
            let mut tx = begin(self.db.db(), self.home).await;
            let mut seen = [false; N];
            for (seen, id) in seen.iter_mut().zip(ids) {
                let object = ObjectRef::new("photos/asset", id);
                *seen = engine()
                    .check(&mut tx, &self.bob, "view", &object)
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            seen
        }
    }

    impl World {
        /// Lets `who` add to the album, as the share role will.
        async fn contributor(&self, who: &Principal) -> TupleKey {
            let album = ObjectRef::new("photos/album", self.album);
            let key = TupleKey::new(album, "contributor", account(who));
            let mut tx = begin(self.db.db(), self.home).await;
            let write = [TupleWrite::permanent(key.clone())];
            engine()
                .write(&mut tx, &self.alice, &write, &[])
                .await
                .unwrap();
            tx.commit().await.unwrap();
            key
        }

        async fn end(&self, key: TupleKey) {
            let mut tx = begin(self.db.db(), self.home).await;
            engine()
                .write(&mut tx, &self.alice, &[], &[key])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Records that `who` put `photo` into the album.
        async fn set_adder(&self, photo: Uuid, who: &Principal) {
            let mut tx = begin(self.db.db(), self.home).await;
            sqlx::query("UPDATE m_photos.album_items SET added_by = $2 WHERE asset_id = $1")
                .bind(photo)
                .bind(who.account_id().unwrap().uuid())
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// A photo `who` holds and may edit, in the album as added by them.
        async fn added_by(&self, who: &Principal, content: u8) -> (Uuid, Uuid) {
            let (id, file_id) = self.photo(who, content).await;
            self.set_adder(id, who).await;
            self.grant_file(who, file_id, "editor", who).await;
            (id, file_id)
        }
    }

    #[tokio::test]
    async fn contributed_photo_needs_the_contributors_right() {
        let world = World::new("member").await;
        world.contributor(&world.carol).await;
        let (carols, _) = world.added_by(&world.carol, 1).await;
        // Alice may pass this one on, but Carol, who adds it, may only look at it.
        let (theirs, file_id) = world.photo(&world.alice, 2).await;
        world
            .grant_file(&world.alice, file_id, "editor", &world.alice)
            .await;
        world
            .grant_file(&world.alice, file_id, "viewer", &world.carol)
            .await;
        world.set_adder(theirs, &world.carol).await;

        world.check().await;

        assert_eq!(world.bob_sees([carols, theirs]).await, [true, false]);
    }

    #[tokio::test]
    async fn photo_is_hidden_while_its_adder_cannot_view() {
        let world = World::new("member").await;
        let (carols, _) = world.added_by(&world.carol, 1).await;

        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [false]);

        let may_add = world.contributor(&world.carol).await;
        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [true]);

        world.end(may_add).await;
        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [false]);
    }

    #[tokio::test]
    async fn viewer_again_keeps_their_photos() {
        let world = World::new("member").await;
        let (bobs, _) = world.added_by(&world.bob, 1).await;

        world.check().await;

        // Bob holds `viewer` only: what was added stays.
        let mut tx = begin(world.db.db(), world.home).await;
        let granted: Vec<Uuid> = sqlx::query_scalar("SELECT asset_id FROM m_photos.album_grants")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        assert_eq!(granted, [bobs]);
    }

    #[tokio::test]
    async fn identical_photos_are_granted_once() {
        let world = World::new("member").await;
        world.contributor(&world.carol).await;
        // Carol's copy is the older asset; Alice added hers to the album first.
        let (carols, _) = world.added_by(&world.carol, 1).await;
        let alices = world.mine(1).await;
        world
            .sql(
                "UPDATE m_photos.album_items SET added_at = now() - interval '1 hour' \
                  WHERE asset_id = $1",
                alices,
            )
            .await;

        world.check().await;

        assert_eq!(world.bob_sees([alices, carols]).await, [true, false]);
        world
            .sql(
                "DELETE FROM m_photos.album_items WHERE asset_id = $1",
                alices,
            )
            .await;
        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [true]);
    }

    #[tokio::test]
    async fn view_only_photo_gets_no_grant() {
        let world = World::new("member").await;
        let mine = world.mine(1).await;
        let (theirs, file_id) = world.photo(&world.carol, 2).await;
        world
            .grant_file(&world.carol, file_id, "viewer", &world.alice)
            .await;

        world.check().await;

        assert_eq!(world.bob_sees([mine, theirs]).await, [true, false]);
    }

    #[tokio::test]
    async fn manager_with_view_only_gets_no_grant() {
        // A household admin holds `share` on every file.
        let world = World::new("admin").await;
        let (theirs, file_id) = world.photo(&world.carol, 1).await;
        world
            .grant_file(&world.carol, file_id, "viewer", &world.alice)
            .await;

        world.check().await;

        assert_eq!(world.bob_sees([theirs]).await, [false]);
    }

    #[tokio::test]
    async fn revoked_right_withdraws_the_photo() {
        let world = World::new("member").await;
        let (theirs, file_id) = world.photo(&world.carol, 1).await;
        let right = world
            .grant_file(&world.carol, file_id, "editor", &world.alice)
            .await;
        world.check().await;
        assert_eq!(world.bob_sees([theirs]).await, [true]);

        let mut tx = begin(world.db.db(), world.home).await;
        engine()
            .write(&mut tx, &world.carol, &[], &[right])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.check().await;

        assert_eq!(world.bob_sees([theirs]).await, [false]);
    }

    #[tokio::test]
    async fn expired_right_is_withdrawn_by_the_sweep() {
        let world = World::new("member").await;
        let (theirs, file_id) = world.photo(&world.carol, 1).await;
        let key = TupleKey::new(file(file_id), "editor", account(&world.alice));
        let mut tx = begin(world.db.db(), world.home).await;
        let mut write = TupleWrite::permanent(key);
        write.expires_at = Some(OffsetDateTime::now_utc() + Duration::from_secs(2));
        engine()
            .write(&mut tx, &world.carol, &[write], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.check().await;
        assert_eq!(world.bob_sees([theirs]).await, [true]);

        tokio::time::sleep(Duration::from_millis(2100)).await;
        world.check().await;

        assert_eq!(world.bob_sees([theirs]).await, [false]);
    }

    #[tokio::test]
    async fn identical_copy_takes_over_a_deleted_one() {
        let world = World::new("member").await;
        let first = world.mine(7).await;
        let second = world.mine(7).await;
        world.check().await;
        assert_eq!(world.bob_sees([first, second]).await, [true, false]);

        world
            .sql(
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
                first,
            )
            .await;
        world.check().await;

        assert_eq!(world.bob_sees([first, second]).await, [false, true]);
    }

    #[tokio::test]
    async fn hidden_photo_is_not_passed_on() {
        let world = World::new("member").await;
        let photo = world.mine(1).await;
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(photo)
        .bind(world.alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        world.check().await;

        assert_eq!(world.bob_sees([photo]).await, [false]);
    }

    #[tokio::test]
    async fn unshared_album_grants_nothing_and_unsharing_withdraws() {
        let world = World::new("member").await;
        let photo = world.mine(1).await;
        world.check().await;
        let mut tx = begin(world.db.db(), world.home).await;
        let key = TupleKey::new(
            ObjectRef::new("photos/album", world.album),
            "viewer",
            account(&world.bob),
        );
        engine()
            .write(&mut tx, &world.alice, &[], std::slice::from_ref(&key))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        world.check().await;

        let mut tx = begin(world.db.db(), world.home).await;
        let left: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM core.authz_tuples WHERE relation = 'in_album'), \
                    (SELECT count(*) FROM m_photos.album_grants WHERE asset_id = $1)",
        )
        .bind(photo)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(left, (0, 0));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_large_album_continues_in_another_job() {
        let world = World::new("member").await;
        let ids = [world.mine(1).await, world.mine(2).await];

        world.check_with(1).await;

        assert_eq!(world.jobs.0.lock().unwrap().len(), 1);
        assert_eq!(
            world
                .bob_sees(ids)
                .await
                .iter()
                .filter(|seen| **seen)
                .count(),
            1
        );
        world.check_with(1).await;
        assert_eq!(world.bob_sees(ids).await, [true, true]);
    }

    #[tokio::test]
    async fn removed_photo_loses_its_grant_at_once() {
        let world = World::new("member").await;
        let photo = world.mine(1).await;
        world.check().await;
        let ctx = world.context.get().unwrap();
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
            .bind(photo)
            .execute(tx.conn())
            .await
            .unwrap();

        after_remove(ctx, &mut tx, &world.alice, world.album, &[photo])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(world.bob_sees([photo]).await, [false]);
    }

    #[tokio::test]
    async fn removing_a_still_ends_the_grant_of_its_clip_that_is_no_item() {
        let world = World::new("member").await;
        let still = world.mine(1).await;
        let clip = world.mine(2).await;
        let space = Uuid::now_v7();
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query("UPDATE m_photos.assets SET space_id = $1 WHERE id IN ($2, $3)")
            .bind(space)
            .bind(still)
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET kind = 'video', motion_of = $1, file_etag = 'e' \
             WHERE id = $2",
        )
        .bind(still)
        .bind(clip)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.check().await;
        assert_eq!(world.bob_sees([still, clip]).await, [true, true]);

        let h = crate::albums::tests::harness(world.db.db());
        let mut tx = begin(world.db.db(), world.home).await;
        let request = serde_json::json!({ "assets": [format!("stube:photos:asset:{still}")] });
        crate::album_items::remove(
            &h.ctx,
            &mut tx,
            &world.alice,
            world.album,
            crate::album_items::PhotosRemoveAssets::parse(&serde_json::to_vec(&request).unwrap())
                .unwrap(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(world.bob_sees([still, clip]).await, [false, false]);
    }

    /// A Live Photo of Alice's in the shared album: the still, and the clip as a video that is
    /// no item of its own. The pair is not set; [`set_pair`] does that, as the pairing job.
    async fn live_photo_in_album(world: &World) -> (Uuid, Uuid) {
        let still = world.mine(1).await;
        let clip = world.mine(2).await;
        let space = Uuid::now_v7();
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query("UPDATE m_photos.assets SET space_id = $1 WHERE id IN ($2, $3)")
            .bind(space)
            .bind(still)
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/quicktime', \
             file_etag = '\"clip\"', duration_ms = 2800 WHERE id = $1",
        )
        .bind(clip)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (still, clip)
    }

    /// What the pairing job does when it pairs `clip` with `still` (`Some`) or frees it (`None`),
    /// including the check it queues.
    async fn set_pair(world: &World, clip: Uuid, still: Option<Uuid>) {
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query("UPDATE m_photos.assets SET motion_of = $1 WHERE id = $2")
            .bind(still)
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        let outcome = match still {
            Some(still) => crate::pairing_apply::Outcome {
                set: vec![(still, clip)],
                ..Default::default()
            },
            None => crate::pairing_apply::Outcome {
                cleared: vec![clip],
                ..Default::default()
            },
        };
        let scope = TxScope::for_job(world.home, "photos.pair");
        after_pairing(world.context.get().unwrap(), &mut tx, &scope, &outcome)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn checks_queued(world: &World) -> usize {
        world
            .jobs
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|job| job.kind == CHECK_KIND)
            .count()
    }

    #[tokio::test]
    async fn a_member_of_a_shared_album_plays_the_motion_of_its_live_photos() {
        let world = World::new("member").await;
        let (still, clip) = live_photo_in_album(&world).await;
        set_pair(&world, clip, Some(still)).await;
        world.check().await;
        let bob = crate::http::tests::gateway_app(world.db.db(), world.bob.clone());
        let carol = crate::http::tests::gateway_app(world.db.db(), world.carol.clone());

        let (status, _, body) = crate::http::tests::motion(&bob, still, "", None).await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(body.as_ref(), crate::http::tests::CLIP_BYTES);
        let (status, ..) = crate::http::tests::motion(&bob, still, "", Some("bytes=0-3")).await;
        assert_eq!(status, http::StatusCode::PARTIAL_CONTENT);
        // The clip is no photo of its own for the member; it only plays as the still's motion.
        assert_eq!(world.bob_sees([still, clip]).await, [true, true]);
        let (status, ..) = crate::http::tests::motion(&bob, clip, "", None).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND, "a clip has no clip");
        // Someone the album is not shared with gets nothing.
        let (status, ..) = crate::http::tests::motion(&carol, still, "", None).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_clip_paired_after_its_still_joined_the_album_reaches_the_members_and_leaves_with_the_pair()
     {
        let world = World::new("member").await;
        let (still, clip) = live_photo_in_album(&world).await;
        world.check().await;
        let bob = crate::http::tests::gateway_app(world.db.db(), world.bob.clone());
        let status = |app| async move { crate::http::tests::motion(&app, still, "", None).await.0 };
        // Shared before the clip belongs to it: a still without motion.
        assert_eq!(status(bob.clone()).await, http::StatusCode::NOT_FOUND);
        assert_eq!(checks_queued(&world), 0);

        // The pairing job runs; nobody adds the photo again.
        set_pair(&world, clip, Some(still)).await;
        assert_eq!(checks_queued(&world), 1, "pairing queues a check");
        world.check().await;
        assert_eq!(status(bob.clone()).await, http::StatusCode::OK);
        assert_eq!(world.bob_sees([still, clip]).await, [true, true]);

        // The pair goes: the clip is a video of its own that the album never held.
        set_pair(&world, clip, None).await;
        assert_eq!(checks_queued(&world), 2, "unpairing queues a check");
        // At once, before any check has run.
        assert_eq!(status(bob.clone()).await, http::StatusCode::NOT_FOUND);
        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
        world.check().await;
        assert_eq!(status(bob).await, http::StatusCode::NOT_FOUND);
        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
    }

    #[tokio::test]
    async fn a_clip_its_owner_may_not_curate_stays_with_the_owner() {
        let world = World::new("member").await;
        let (still, _) = live_photo_in_album(&world).await;
        // The clip is Carol's, and Alice may only view it.
        let (clip, file_id) = world.photo(&world.carol, 3).await;
        world
            .grant_file(&world.carol, file_id, "viewer", &world.alice)
            .await;
        let space: Uuid = {
            let mut tx = begin(world.db.db(), world.home).await;
            let space = sqlx::query_scalar("SELECT space_id FROM m_photos.assets WHERE id = $1")
                .bind(still)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            space
        };
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET space_id = $1, kind = 'video', \
             media_type = 'video/quicktime', file_etag = '\"clip\"', duration_ms = 2800 \
             WHERE id = $2",
        )
        .bind(space)
        .bind(clip)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        set_pair(&world, clip, Some(still)).await;
        world.check().await;

        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
        let bob = crate::http::tests::gateway_app(world.db.db(), world.bob.clone());
        let (status, ..) = crate::http::tests::motion(&bob, still, "", None).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND);
    }

    /// A still and its clip of Alice's, paired, shared with Bob through the album; the clip is
    /// an item of its own only when `clip_item`.
    async fn shared_pair(world: &World, clip_item: bool) -> (Uuid, Uuid) {
        let still = world.mine(1).await;
        let clip = world.mine(2).await;
        let mut tx = begin(world.db.db(), world.home).await;
        sqlx::query("UPDATE m_photos.assets SET space_id = $1 WHERE id IN ($2, $3)")
            .bind(Uuid::now_v7())
            .bind(still)
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET kind = 'video', motion_of = $1, file_etag = 'e' \
             WHERE id = $2",
        )
        .bind(still)
        .bind(clip)
        .execute(tx.conn())
        .await
        .unwrap();
        if !clip_item {
            sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
                .bind(clip)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        world.check().await;
        assert_eq!(world.bob_sees([still, clip]).await, [true, true]);
        (still, clip)
    }

    /// Lets the pair go the way the sweep does, in one transaction with what follows it.
    async fn let_go(world: &World, clip: Uuid) {
        let ctx = world.context.get().unwrap();
        let scope = TxScope::for_job(world.home, "photos.pair-sweep");
        let mut tx = begin(world.db.db(), world.home).await;
        let plan = crate::pairing_plan::Plan {
            clear: vec![clip],
            ..crate::pairing_plan::Plan::default()
        };
        let outcome =
            crate::pairing_apply::apply(&mut tx, &plan, &crate::pairing_plan::Guards::new())
                .await
                .unwrap();
        after_pairing(ctx, &mut tx, &scope, &outcome).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_pair_that_goes_ends_the_access_its_clip_had_through_the_still() {
        let world = World::new("member").await;
        let (still, clip) = shared_pair(&world, false).await;

        let_go(&world, clip).await;

        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
        let jobs = world.jobs.0.lock().unwrap();
        assert!(
            jobs.iter().any(|job| job.kind == CHECK_KIND),
            "a check is queued"
        );
    }

    #[tokio::test]
    async fn removing_the_still_afterwards_leaves_nothing_of_the_clip() {
        let world = World::new("member").await;
        let (still, clip) = shared_pair(&world, false).await;
        let_go(&world, clip).await;

        let h = crate::albums::tests::harness(world.db.db());
        let mut tx = begin(world.db.db(), world.home).await;
        let request = serde_json::json!({ "assets": [format!("stube:photos:asset:{still}")] });
        crate::album_items::remove(
            &h.ctx,
            &mut tx,
            &world.alice,
            world.album,
            crate::album_items::PhotosRemoveAssets::parse(&serde_json::to_vec(&request).unwrap())
                .unwrap(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        world.check().await;

        assert_eq!(world.bob_sees([still, clip]).await, [false, false]);
    }

    #[tokio::test]
    async fn a_clip_that_is_an_item_of_its_own_keeps_its_access() {
        let world = World::new("member").await;
        let (still, clip) = shared_pair(&world, true).await;

        let_go(&world, clip).await;

        assert_eq!(world.bob_sees([still, clip]).await, [true, true]);
    }

    #[tokio::test]
    async fn unpairing_through_photos_pair_ends_the_access_too() {
        let world = World::new("member").await;
        let (still, clip) = shared_pair(&world, false).await;
        // The clip moved to another folder, so the pair is stale and the job clears it.
        world
            .sql(
                "UPDATE m_photos.assets SET folder_path = 'Elsewhere' WHERE id = $1",
                clip,
            )
            .await;
        let cell = crate::pairing_job::tests::context(
            world.db.db(),
            json!({"live_photos_pairing": true}),
            world.jobs.clone(),
        );

        let outcome = crate::pairing_job::PairJob::new(cell)
            .run(
                crate::pairing_job::tests::job(world.home),
                json!({ "seeds": [clip] }).to_string(),
            )
            .await;

        assert_eq!(outcome, JobOutcome::Done);
        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
    }

    /// A check must not judge a pair that a pairing job is about to clear: its grant would
    /// be written after the job looked for it and stay until the next check.
    #[tokio::test]
    async fn a_check_waits_for_a_pairing_job_and_grants_no_clip_it_cleared() {
        let world = World::new("member").await;
        let (still, clip) = live_photo_in_album(&world).await;
        set_pair(&world, clip, Some(still)).await;
        let ctx = world.context.get().unwrap();
        let scope = TxScope::for_job(world.home, "photos.pair");

        // The job has the pairing lock and has cleared the pair; it commits when the check waits.
        let mut pairing = begin(world.db.db(), world.home).await;
        crate::sidecar::lock_pairing(&mut pairing).await.unwrap();
        sqlx::query("UPDATE m_photos.assets SET motion_of = NULL WHERE id = $1")
            .bind(clip)
            .execute(pairing.conn())
            .await
            .unwrap();
        let outcome = crate::pairing_apply::Outcome {
            cleared: vec![clip],
            ..Default::default()
        };
        let finished = async {
            wait_for_lock_waiter(world.db.db(), "pg_advisory_xact_lock").await;
            after_pairing(ctx, &mut pairing, &scope, &outcome)
                .await
                .unwrap();
            pairing.commit().await.unwrap();
        };
        tokio::join!(world.check(), finished);

        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
    }

    /// Delivers a share event on `object` to the subscriber, in a transaction of its own.
    async fn shared_event(world: &World, type_: &str, object: &str) {
        let subject = GlobalId::from_parts("core", "share", Uuid::now_v7()).unwrap();
        let event = EventEnvelope::new(
            EventId::new(),
            world.home,
            "core",
            type_,
            subject,
            json!({ "object": object }),
            OffsetDateTime::now_utc(),
        );
        let (tx, scope) = begin_event(world.db.db(), world.home, type_).await;
        let mut delivery = DeliveryTx::household(tx, scope);
        Changes(world.context.clone())
            .handle(&mut delivery, &event)
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();
    }

    /// Whether `job` checks `album` alone, within a second or so.
    fn assert_at_once(job: &EnqueueRequest, album: Uuid) {
        assert_eq!(job.kind, NOW_KIND);
        assert_eq!(job.dedup_key, Some(format!("album:{album}")));
        let wait = job.run_at.unwrap() - OffsetDateTime::now_utc();
        assert!(wait <= Duration::from_secs(1), "{wait}");
    }

    #[tokio::test]
    async fn left_household_contributor_loses_the_album_and_others_their_photos() {
        let world = World::new("member").await;
        let everyone = SubjectRef::new("core/household", world.home.uuid()).with_relation("edit");
        let object = ObjectRef::new("photos/album", world.album);
        let share = TupleKey::new(object.clone(), "contributor", everyone);
        let mut tx = begin(world.db.db(), world.home).await;
        engine()
            .write(&mut tx, &world.alice, &[TupleWrite::permanent(share)], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (carols, _) = world.added_by(&world.carol, 1).await;
        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [true]);
        world
            .sql(
                "INSERT INTO m_photos.album_visits (household_id, album_id, account_id, looked_at) \
                 SELECT core.current_household(), id, $1, now() FROM m_photos.albums",
                world.carol.account_id().unwrap().uuid(),
            )
            .await;

        // What the core's leave route records; its own tests cover the route.
        world
            .sql(
                "INSERT INTO core.share_declines (household_id, tuple_id, account_id) \
                 SELECT household_id, id, $1 FROM core.authz_tuples \
                  WHERE subject_type = 'core/household' AND relation = 'contributor'",
                world.carol.account_id().unwrap().uuid(),
            )
            .await;
        world.check().await;

        assert_eq!(world.bob_sees([carols]).await, [false]);
        let mut tx = begin(world.db.db(), world.home).await;
        let carol = &world.carol;
        assert!(
            !engine()
                .check(&mut tx, carol, "view", &object)
                .await
                .unwrap()
        );
        let owner = &world.alice;
        assert!(
            engine()
                .check(&mut tx, owner, "view", &object)
                .await
                .unwrap()
        );
        // A later share is new to Carol again.
        let visits: i64 = sqlx::query_scalar("SELECT count(*) FROM m_photos.album_visits")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(visits, 0);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn left_household_share_is_checked_at_once() {
        let world = World::new("member").await;
        let album = format!("stube:photos:album:{}", world.album);

        shared_event(&world, "dev.stube.core.share.left", &album).await;

        let jobs = world.jobs.0.lock().unwrap();
        assert_eq!(jobs.len(), 1);
        assert_at_once(&jobs[0], world.album);
    }

    #[tokio::test]
    async fn a_share_passes_photos_on_while_a_debounced_check_waits() {
        let world = World::new("member").await;
        let id = world.mine(1).await;
        let folder = format!("stube:files:folder:{}", Uuid::now_v7());
        shared_event(&world, "dev.stube.core.share.created", &folder).await;
        let album = format!("stube:photos:album:{}", world.album);

        shared_event(&world, "dev.stube.core.share.created", &album).await;

        let now = {
            let jobs = world.jobs.0.lock().unwrap();
            assert_eq!(jobs.len(), 2);
            // A Files share keeps the delay, under a key of its own.
            assert_eq!(jobs[0].kind, CHECK_KIND);
            assert_at_once(&jobs[1], world.album);
            jobs[1].payload.clone()
        };
        world.run_now(&now, BUDGET).await;
        assert_eq!(world.bob_sees([id]).await, [true]);
    }

    #[tokio::test]
    async fn the_check_at_once_continues_a_large_album() {
        let world = World::new("member").await;
        let ids = [world.mine(1).await, world.mine(2).await];
        let payload = json!({ "album": world.album }).to_string();

        world.run_now(&payload, 1).await;

        let next = {
            let jobs = world.jobs.0.lock().unwrap();
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].kind, NOW_KIND);
            assert_eq!(jobs[0].run_at, None);
            jobs[0].payload.clone()
        };
        world.run_now(&next, 1).await;
        assert_eq!(world.bob_sees(ids).await, [true, true]);
    }

    #[tokio::test]
    async fn adding_to_a_shared_album_queues_a_check_of_that_album_at_once() {
        let world = World::new("member").await;
        let ctx = world.context.get().unwrap();
        let owner = world.alice.account_id().unwrap().uuid();
        let mut tx = begin(world.db.db(), world.home).await;

        after_add(ctx, &mut tx, world.album, owner).await.unwrap();
        after_add(ctx, &mut tx, world.album, owner).await.unwrap();
        tx.commit().await.unwrap();

        // Both carry one key and lie ahead, so the job system keeps one of them.
        let jobs = world.jobs.0.lock().unwrap();
        for job in jobs.iter().filter(|job| job.kind == NOW_KIND) {
            assert_at_once(job, world.album);
            assert!(job.run_at.unwrap() > OffsetDateTime::now_utc());
        }
    }
}
