//! Viewer-specific timeline bucket aggregation (Photos design D9).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use stube_sdk::authz::Authz;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Principal, Problem};
use uuid::Uuid;

use crate::copies::{self, Listed};
use crate::library::library_ids;

const CACHE_TTL: Duration = Duration::from_secs(30);
const CACHE_CAPACITY: usize = 10_000;
static BUCKET_CACHE: OnceLock<Cache<BucketList>> = OnceLock::new();
#[cfg(test)]
static AGGREGATE_CALLS: OnceLock<Mutex<HashMap<Uuid, usize>>> = OnceLock::new();

/// A state-filtered timeline view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineView {
    /// Assets outside the archive and hidden views.
    Timeline,
    /// Assets marked favourite by the caller.
    Favourites,
    /// Assets archived by the caller.
    Archive,
    /// Assets hidden by the caller.
    Hidden,
    /// Assets the caller has not hidden, those in the archive included.
    Everything,
}

impl TimelineView {
    /// The view as the queries name it.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Timeline => "timeline",
            Self::Favourites => "favourites",
            Self::Archive => "archive",
            Self::Hidden => "hidden",
            Self::Everything => "everything",
        }
    }
}

/// A non-empty month in the caller's visible library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bucket {
    /// Local capture month in `YYYY-MM` form.
    pub key: String,
    /// Visible assets in this month.
    pub count: u64,
    /// Stable, caller-specific content validator.
    pub etag: String,
}

/// The buckets and a validator for the full list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketList {
    /// Non-empty months, newest first.
    pub buckets: Vec<Bucket>,
    /// Strong validator for the ordered bucket list.
    pub etag: String,
}

/// A kind filter accepted by the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    /// Still image.
    Photo,
    /// Video.
    Video,
}

impl AssetKind {
    /// The kind as it is stored.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Video => "video",
        }
    }
}

/// Lists the caller's buckets. The authorization set is deliberately resolved on every
/// call so a Files share change is reflected without requiring a Photos event. A
/// transaction with an assigned XID bypasses the shared cache so uncommitted state is
/// neither read from nor published to it.
///
/// # Errors
///
/// Returns a problem when authorization listing or the database query fails, or when
/// the caller's visible library exceeds `max_library_set`.
pub async fn bucket_list(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    view: TimelineView,
    kind: Option<AssetKind>,
    max_library_set: u32,
) -> Result<BucketList, Problem> {
    bucket_list_with_ids(tx, authz, principal, view, kind, max_library_set)
        .await
        .map(|(list, _)| list)
}

/// Lists the caller's buckets and returns the authorization set used for both the list
/// and a subsequent contents query in the same transaction.
pub(crate) async fn bucket_list_with_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    view: TimelineView,
    kind: Option<AssetKind>,
    max_library_set: u32,
) -> Result<(BucketList, Vec<Uuid>), Problem> {
    let ids = library_ids(tx, authz, principal, max_library_set).await?;
    let list = bucket_list_for_ids(tx, authz, principal, view, kind, &ids).await?;
    Ok((list, ids))
}

async fn bucket_list_for_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    view: TimelineView,
    kind: Option<AssetKind>,
    ids: &[Uuid],
) -> Result<BucketList, Problem> {
    let account_id = principal.account_id().map(|id| id.uuid());
    let revisions = ViewerRevisions::read(tx, authz, account_id).await?;
    let view_name = view.name();
    let kind_name = kind.map(AssetKind::name);
    let cache_key = revisions.fingerprint(tx, account_id, view_name, kind_name, ids);
    let cache = BUCKET_CACHE.get_or_init(|| Cache::new(CACHE_CAPACITY));
    if revisions.shared
        && let Some(result) = cache.get(&cache_key)
    {
        return Ok(result);
    }
    let listed = copies::listed(tx, authz, principal, ids).await?;
    let grouped = aggregate_buckets(tx, ids, &listed, account_id, kind_name, view_name).await?;
    let result = bucket_list_of(&grouped);
    if revisions.shared {
        cache.put(cache_key, result.clone());
    }
    Ok(result)
}

/// The buckets of `listed`, some of the photos the caller sees. `visible` are the ids of all
/// photos they may view.
pub(crate) async fn bucket_list_among(
    tx: &mut HouseholdTx,
    principal: &Principal,
    visible: &[Uuid],
    listed: &Listed,
    kind: Option<AssetKind>,
) -> Result<BucketList, Problem> {
    let account = principal.account_id().map(|id| id.uuid());
    let view = TimelineView::Everything.name();
    let kind = kind.map(AssetKind::name);
    let grouped = aggregate_buckets(tx, visible, listed, account, kind, view).await?;
    Ok(bucket_list_of(&grouped))
}

fn bucket_list_of(grouped: &[(String, i64, String)]) -> BucketList {
    let buckets: Vec<Bucket> = grouped
        .iter()
        .map(|(key, count, members)| Bucket {
            key: key.clone(),
            count: u64::try_from(*count).unwrap_or(u64::MAX),
            etag: bucket_etag(members),
        })
        .collect();
    let mut hasher = blake3::Hasher::new();
    for bucket in &buckets {
        hasher.update(bucket.key.as_bytes());
        hasher.update(bucket.etag.as_bytes());
    }
    BucketList {
        buckets,
        etag: strong_etag(&hasher.finalize().to_hex()[..]),
    }
}

/// The SQL condition, over a clip alias and a still alias, that the pair still holds the
/// clip's place: both rows are `ready`, the clip is a video with a stored etag, and both sit
/// in one known space and folder. These are the structural conditions `/motion` and
/// `pairing::eligible` need, so a pair that passes them withholds its clip; the identifier
/// and stem rules are left to the planner. A stale pair, left by a clip that moved while
/// no trigger ran, does not hide the clip.
///
/// The folders are compared with `IS NOT DISTINCT FROM`, which no index serves, so the planner
/// finds the still by its id and never walks a folder once per clip. Both columns are
/// `NOT NULL`, so it means `=`.
macro_rules! pair_holds {
    ($clip:literal, $still:literal) => {
        concat!(
            $still,
            ".state = 'ready' AND ",
            $clip,
            ".state = 'ready' AND ",
            $clip,
            ".kind = 'video' AND ",
            $clip,
            ".file_etag IS NOT NULL AND ",
            $still,
            ".space_id IS NOT NULL AND ",
            $clip,
            ".space_id = ",
            $still,
            ".space_id AND ",
            $clip,
            ".folder_path IS NOT DISTINCT FROM ",
            $still,
            ".folder_path"
        )
    };
}
pub(crate) use pair_holds;

/// The SQL condition, over bucket query alias `a` and the visible ids in `$1`, that withholds
/// a paired clip from a viewer who can see its untrashed still while the pair holds; any
/// other clip lists as an ordinary video. The items and the counts share it, so they always
/// agree.
///
/// The visible test names `a.motion_of`, not `still.id`: on the still it becomes an index
/// condition that reads every visible id once per clip.
macro_rules! not_a_withheld_clip {
    () => {
        concat!(
            "NOT (a.motion_of IS NOT NULL AND a.motion_of = ANY($1::uuid[]) AND EXISTS ( \
             SELECT 1 FROM m_photos.assets still \
             WHERE still.household_id = a.household_id AND still.id = a.motion_of \
               AND still.trashed_at IS NULL AND ",
            crate::timeline::pair_holds!("a", "still"),
            "))"
        )
    };
}
pub(crate) use not_a_withheld_clip;

async fn aggregate_buckets(
    tx: &mut HouseholdTx,
    ids: &[Uuid],
    listed: &Listed,
    account_id: Option<Uuid>,
    kind_name: Option<&str>,
    view_name: &str,
) -> Result<Vec<(String, i64, String)>, Problem> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    #[cfg(test)]
    record_aggregate(tx.household().uuid());
    sqlx::query_as::<_, (String, i64, String)>(
        "SELECT to_char(a.taken_local, 'YYYY-MM'), count(*)::bigint, \
         concat((SELECT core.next_version(0))::text, ':', \
         string_agg(concat(a.id::text, ':', a.revision::text, ':', \
           COALESCE(s.version, 0)::text, ':', \
           visible.favourite::int::text, visible.archived::int::text, \
           visible.hidden::int::text, ':', \
           COALESCE((SELECT string_agg(concat(v.id::text, '.', v.revision::text, '.', v.state, '.', \
                        (v.trashed_at IS NULL)::int::text, '.', (v.file_etag IS NOT NULL)::int::text, '.', \
                        COALESCE(v.content_identifier, ''), '.', COALESCE(a.content_identifier, ''), '.', \
                        COALESCE(cs.hidden, false)::int::text), ',' ORDER BY v.id) \
                     FROM m_photos.assets v \
                     LEFT JOIN m_photos.asset_account_state cs \
                       ON cs.household_id = v.household_id AND cs.asset_id = v.id \
                      AND cs.account_id = $2 \
                     WHERE v.household_id = a.household_id AND v.motion_of = a.id \
                       AND v.id = ANY($1::uuid[])), '')), \
           ';' ORDER BY a.id)) \
         FROM unnest($5::uuid[], $6::bool[], $7::bool[], $8::bool[]) \
           AS visible(id, favourite, archived, hidden) \
         JOIN m_photos.assets a ON a.id = visible.id \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $2 \
         WHERE a.trashed_at IS NULL AND ($3::text IS NULL OR a.kind = $3) \
           AND CASE $4::text \
             WHEN 'timeline' THEN NOT visible.hidden AND NOT visible.archived \
             WHEN 'favourites' THEN visible.favourite AND NOT visible.hidden \
             WHEN 'archive' THEN visible.archived AND NOT visible.hidden \
             WHEN 'hidden' THEN visible.hidden \
             WHEN 'everything' THEN NOT visible.hidden \
             ELSE false END \
         GROUP BY to_char(a.taken_local, 'YYYY-MM') \
         ORDER BY to_char(a.taken_local, 'YYYY-MM') DESC",
    )
    .bind(ids)
    .bind(account_id)
    .bind(kind_name)
    .bind(view_name)
    .bind(&listed.ids)
    .bind(&listed.favourite)
    .bind(&listed.archived)
    .bind(&listed.hidden)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Names the shape and values of the bucket items an etag stands for; change it whenever
/// they change, so clients holding an older etag read the bucket again.
const BUCKET_FORMAT: &[u8] = b"photos-bucket-v4";

/// The etag of one bucket's contents.
fn bucket_etag(members: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(BUCKET_FORMAT);
    hasher.update(members.as_bytes());
    hasher.finalize().to_hex()[..16].to_owned()
}

fn strong_etag(hex: &str) -> String {
    format!("\"{hex}\"")
}

/// What a cached read of a viewer's library depends on, besides the visible ids.
pub(crate) struct ViewerRevisions {
    authz: u64,
    photos: i64,
    state: i64,
    /// Whether the read may be shared: a transaction with an assigned XID could read or
    /// publish uncommitted state.
    pub shared: bool,
}

impl ViewerRevisions {
    pub(crate) async fn read(
        tx: &mut HouseholdTx,
        authz: &dyn Authz,
        account: Option<Uuid>,
    ) -> Result<Self, Problem> {
        let authz = authz.acl_epoch(tx).await.map_err(Problem::from)?;
        let (photos, state): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE((SELECT photos_revision FROM m_photos.timeline_revisions \
                               WHERE household_id = $1), 0), \
                    COALESCE((SELECT revision FROM m_photos.account_state_revisions \
                               WHERE household_id = $1 AND account_id = $2), 0)",
        )
        .bind(tx.household())
        .bind(account)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let transaction_id: Option<String> =
            sqlx::query_scalar("SELECT pg_current_xact_id_if_assigned()::text")
                .fetch_one(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
        Ok(Self {
            authz,
            photos,
            state,
            shared: transaction_id.is_none(),
        })
    }

    /// The cache key of one read of `visible`.
    pub(crate) fn fingerprint(
        &self,
        tx: &HouseholdTx,
        account: Option<Uuid>,
        view: &str,
        kind: Option<&str>,
        visible: &[Uuid],
    ) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(tx.household().uuid().as_bytes());
        if let Some(account) = account {
            hasher.update(account.as_bytes());
        }
        hasher.update(view.as_bytes());
        hasher.update(kind.unwrap_or_default().as_bytes());
        hasher.update(&self.authz.to_be_bytes());
        hasher.update(&self.photos.to_be_bytes());
        hasher.update(&self.state.to_be_bytes());
        for id in visible {
            hasher.update(id.as_bytes());
        }
        hasher.finalize().to_hex().to_string()
    }
}

/// A small in-memory cache whose entries expire after [`CACHE_TTL`]; it empties itself
/// when full.
pub(crate) struct Cache<V> {
    capacity: usize,
    entries: Mutex<HashMap<String, (Instant, V)>>,
}

impl<V: Clone> Cache<V> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<V> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (created, value) = entries.get(key)?;
        if created.elapsed() <= CACHE_TTL {
            return Some(value.clone());
        }
        entries.remove(key);
        None
    }

    pub(crate) fn put(&self, key: String, value: V) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if entries.len() >= self.capacity {
            entries.clear();
        }
        entries.insert(key, (Instant::now(), value));
    }
}

#[cfg(test)]
fn record_aggregate(household: Uuid) {
    *AGGREGATE_CALLS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .entry(household)
        .or_default() += 1;
}

#[cfg(test)]
fn aggregate_calls(household: Uuid) -> usize {
    AGGREGATE_CALLS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(&household)
        .copied()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{Principal, Problem};
    use uuid::Uuid;

    use super::{
        AssetKind, BucketList, TimelineView, aggregate_buckets, aggregate_calls, bucket_list,
        bucket_list_with_ids,
    };
    use crate::pairing_apply::{apply, reconcile};
    use crate::pairing_plan::tests::{clip, insert, photo};
    use crate::pairing_plan::{Guards, Plan};
    use crate::test_support::{begin, engine, household, member, migrated};

    fn account(principal: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid())
    }

    async fn asset(
        tx: &mut HouseholdTx,
        actor: &Principal,
        file_id: Uuid,
        taken_local: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source) VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', \
             'image/jpeg', 4, 'a.jpg', 'Photos', 'ready', $3::timestamp, $3::timestamp, 'mtime')",
        )
        .bind(id)
        .bind(file_id)
        .bind(taken_local)
        .execute(tx.conn())
        .await
        .unwrap();
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", id),
                "source",
                SubjectRef::new("files/file", file_id),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_id),
                "viewer",
                account(actor),
            )),
        ];
        engine().write(tx, actor, &add, &[]).await.unwrap();
        id
    }

    async fn share_file(tx: &mut HouseholdTx, actor: &Principal, file_id: Uuid, to: &Principal) {
        let add = [TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", file_id),
            "viewer",
            account(to),
        ))];
        engine().write(tx, actor, &add, &[]).await.unwrap();
    }

    async fn buckets(
        tx: &mut HouseholdTx,
        principal: &Principal,
        view: TimelineView,
        max: u32,
    ) -> Result<BucketList, Problem> {
        bucket_list(tx, &engine(), principal, view, None::<AssetKind>, max).await
    }

    #[tokio::test]
    async fn shared_folder_in_both_timelines() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        let asset_id = asset(&mut tx, &alice, file, "2026-07-04 10:15:00").await;
        share_file(&mut tx, &alice, file, &bob).await;

        let alice_list = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let bob_list = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(alice_list.buckets.len(), 1);
        assert_eq!(alice_list.buckets[0].key, "2026-07");
        assert_eq!(alice_list.buckets[0].count, 1);
        assert_eq!(alice_list, bob_list, "shared asset {asset_id}");
    }

    #[tokio::test]
    async fn album_only_not_in_timeline() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let album_asset = asset(&mut tx, &alice, Uuid::now_v7(), "2026-06-01 10:00:00").await;
        let shared_file = Uuid::now_v7();
        let shared_asset = asset(&mut tx, &alice, shared_file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, shared_file, &bob).await;
        let album = Uuid::now_v7();
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album),
                "owner",
                account(&alice),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album),
                "viewer",
                account(&bob),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", album_asset),
                "in_album",
                SubjectRef::new("photos/album", album),
            )),
        ];
        engine().write(&mut tx, &alice, &add, &[]).await.unwrap();

        let list = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(
            list.buckets
                .iter()
                .map(|b| b.key.as_str())
                .collect::<Vec<_>>(),
            ["2026-07"]
        );
        assert_eq!(
            list.buckets[0].count, 1,
            "visible file asset {shared_asset}"
        );
    }

    #[tokio::test]
    async fn private_photo_never_counted() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let shared_file = Uuid::now_v7();
        asset(&mut tx, &alice, shared_file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, shared_file, &bob).await;
        let before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-02 10:00:00").await;
        let after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(before, after);
        assert_eq!(after.buckets[0].count, 1);
    }

    #[tokio::test]
    async fn unshare_changes_etags_without_event() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        asset(&mut tx, &alice, file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, file, &bob).await;
        let before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let remove = [TupleKey::new(
            ObjectRef::new("files/file", file),
            "viewer",
            account(&bob),
        )];
        engine().write(&mut tx, &alice, &[], &remove).await.unwrap();
        let after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(before.buckets[0].count, 1);
        assert_eq!(after.buckets, Vec::new());
        assert_ne!(before.etag, after.etag);
    }

    /// `pairs` paired Live Photos and `singles` other photos over 48 months, all `ready`.
    async fn live_library(tx: &mut HouseholdTx, pairs: usize, singles: usize) -> Vec<Uuid> {
        // Made here: PostgreSQL has `uuidv7()` only from version 18.
        let ids = |count| -> Vec<Uuid> { (0..count).map(|_| Uuid::now_v7()).collect() };
        sqlx::query(
            "WITH still AS (SELECT id, n, \
               timestamp '2026-07-01' - make_interval(months => (n % 48)::int) AS taken \
             FROM unnest($1::uuid[]) WITH ORDINALITY AS made(id, n)), \
             photo AS (INSERT INTO m_photos.assets (household_id, id, file_id, content_version, \
               origin, kind, media_type, size, file_name, folder_path, state, taken_local, \
               taken_at, taken_source, space_id) \
               SELECT core.current_household(), id, gen_random_uuid(), 1, 'managed', 'photo', \
               'image/heic', 4, n || '.heic', 'Photos', 'ready', taken, taken, \
               'mtime', core.current_household() FROM still RETURNING id) \
             INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
               kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
               taken_source, space_id, file_etag, motion_of) \
             SELECT core.current_household(), clip.id, gen_random_uuid(), 1, \
               'managed', 'video', 'video/quicktime', 4, n || '.mov', 'Photos', 'ready', \
               taken, taken, 'mtime', core.current_household(), 'etag', still.id \
             FROM still JOIN unnest($2::uuid[]) WITH ORDINALITY AS clip(id, n) USING (n)",
        )
        .bind(ids(pairs + singles))
        .bind(ids(pairs))
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query_scalar("SELECT id FROM m_photos.assets")
            .fetch_all(tx.conn())
            .await
            .unwrap()
    }

    /// A clip must not cost a pass over the visible ids or over its folder: at this size such a
    /// pass takes over 30 s, and one lookup per clip takes under 2 s. Stale statistics and a
    /// generic plan are covered because each led to a different pass.
    #[tokio::test]
    async fn withheld_clips_do_not_scan_the_visible_ids_each() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let ids = live_library(&mut tx, 11_500, 27_000).await;
        for (analyzed, mode) in [
            (false, "force_custom_plan"),
            (false, "force_generic_plan"),
            (true, "force_custom_plan"),
            (true, "force_generic_plan"),
        ] {
            if analyzed {
                sqlx::query("ANALYZE m_photos.assets")
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }
            for statement in [
                format!("SET LOCAL plan_cache_mode = {mode}"),
                "SET LOCAL statement_timeout = '15s'".to_owned(),
            ] {
                sqlx::query(sqlx::AssertSqlSafe(statement))
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }
            let listed = crate::copies::resolve(&mut tx, &ids, None)
                .await
                .expect(mode);
            let months = aggregate_buckets(&mut tx, &ids, &listed, None, None, "timeline")
                .await
                .expect(mode);
            let items = crate::http::bucket_items(
                &mut tx,
                &alice,
                &ids,
                &listed,
                "2026-07",
                TimelineView::Timeline,
                None,
            )
            .await
            .expect(mode);
            let total: i64 = months.iter().map(|month| month.1).sum();
            assert_eq!(total, 38_500, "{mode}");
            assert_eq!(items.len(), usize::try_from(months[0].1).unwrap(), "{mode}");
        }
    }

    /// Gives `asset` the content hash that is `content` repeated.
    async fn content(tx: &mut HouseholdTx, asset: Uuid, content: u8) {
        sqlx::query("UPDATE m_photos.assets SET content_blake3 = $2 WHERE id = $1")
            .bind(asset)
            .bind(vec![content; 32])
            .execute(tx.conn())
            .await
            .unwrap();
    }

    /// A July asset of `actor` with content `byte`.
    async fn copy(tx: &mut HouseholdTx, actor: &Principal, byte: u8) -> Uuid {
        let id = asset(tx, actor, Uuid::now_v7(), "2026-07-04 10:00:00").await;
        content(tx, id, byte).await;
        id
    }

    /// Makes `clip` the paired motion of `still`.
    async fn paired(tx: &mut HouseholdTx, still: Uuid, clip: Uuid) {
        for statement in [
            "UPDATE m_photos.assets SET space_id = core.current_household() WHERE id IN ($1, $2)",
            "UPDATE m_photos.assets SET kind = 'video', file_etag = 'etag', motion_of = $1 \
             WHERE id = $2 AND $1 IS NOT NULL",
        ] {
            sqlx::query(statement)
                .bind(still)
                .bind(clip)
                .execute(tx.conn())
                .await
                .unwrap();
        }
    }

    async fn state(tx: &mut HouseholdTx, asset: Uuid, who: &Principal, column: &'static str) {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, {column}) \
             VALUES (core.current_household(), $1, $2, true)"
        )))
        .bind(asset)
        .bind(who.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    }

    /// The ids and flags `who` is listed in July.
    async fn shown(
        tx: &mut HouseholdTx,
        who: &Principal,
        view: TimelineView,
    ) -> Vec<(Uuid, bool, bool)> {
        let (list, ids) = bucket_list_with_ids(tx, &engine(), who, view, None, 1000)
            .await
            .unwrap();
        let listed = crate::copies::listed(tx, &engine(), who, &ids)
            .await
            .unwrap();
        let items = crate::http::bucket_items(tx, who, &ids, &listed, "2026-07", view, None)
            .await
            .unwrap();
        let count = list.buckets.first().map_or(0, |month| month.count);
        assert_eq!(count, items.len() as u64, "count and items agree");
        let mut items: Vec<_> = items
            .iter()
            .map(|item| {
                let id = item.id.rsplit(':').next().unwrap();
                (id.parse().unwrap(), item.favourite, item.archived)
            })
            .collect();
        items.sort();
        items
    }

    fn ids_of(items: &[(Uuid, bool, bool)]) -> Vec<Uuid> {
        items.iter().map(|item| item.0).collect()
    }

    #[tokio::test]
    async fn identical_assets_count_once() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1).await;
        copy(&mut tx, &alice, 1).await;
        let other = copy(&mut tx, &alice, 2).await;
        // Without a content hash nothing is known to be identical.
        let unhashed = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-04 10:00:00").await;
        let also_unhashed = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-04 10:00:00").await;

        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;

        let mut expected = vec![first, other, unhashed, also_unhashed];
        expected.sort();
        assert_eq!(ids_of(&items), expected);
    }

    #[tokio::test]
    async fn identical_live_photos_collapse_as_a_pair() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1).await;
        let first_clip = copy(&mut tx, &alice, 2).await;
        paired(&mut tx, first, first_clip).await;
        let second = copy(&mut tx, &alice, 1).await;
        let second_clip = copy(&mut tx, &alice, 2).await;
        paired(&mut tx, second, second_clip).await;
        // The same still without its clip is another item.
        let still_only = copy(&mut tx, &alice, 1).await;

        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;

        assert_eq!(ids_of(&items), vec![first, still_only]);
    }

    /// A pair that goes (the setting turned off) leaves two photos and two videos; identical
    /// ones still count once each, and the pair is one item again when it holds again.
    #[tokio::test]
    async fn identical_copies_stay_right_after_a_pair_goes() {
        use crate::pairing_apply::apply;
        use crate::pairing_plan::{Guards, Plan};
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1).await;
        let first_clip = copy(&mut tx, &alice, 2).await;
        paired(&mut tx, first, first_clip).await;
        let second = copy(&mut tx, &alice, 1).await;
        let second_clip = copy(&mut tx, &alice, 2).await;
        paired(&mut tx, second, second_clip).await;
        assert_eq!(
            ids_of(&shown(&mut tx, &alice, TimelineView::Timeline).await),
            vec![first]
        );

        let plan = Plan {
            clear: vec![first_clip, second_clip],
            ..Plan::default()
        };
        let outcome = apply(&mut tx, &plan, &Guards::new()).await.unwrap();
        assert_eq!(outcome.cleared.len(), 2);

        let mut apart = ids_of(&shown(&mut tx, &alice, TimelineView::Timeline).await);
        apart.sort();
        let mut expected = vec![first, first_clip];
        expected.sort();
        assert_eq!(apart, expected);

        paired(&mut tx, first, first_clip).await;
        paired(&mut tx, second, second_clip).await;
        assert_eq!(
            ids_of(&shown(&mut tx, &alice, TimelineView::Timeline).await),
            vec![first]
        );
    }

    /// A withheld clip is no copy of the same video standing on its own.
    #[tokio::test]
    async fn a_withheld_clip_hides_no_identical_video() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let still = copy(&mut tx, &alice, 1).await;
        let clip = copy(&mut tx, &alice, 2).await;
        paired(&mut tx, still, clip).await;
        let video = copy(&mut tx, &alice, 2).await;

        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;

        assert_eq!(ids_of(&items), vec![still, video]);
    }

    #[tokio::test]
    async fn a_later_copy_keeps_the_shown_one() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1).await;
        let before = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        copy(&mut tx, &alice, 1).await;
        let after = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(before, after);
        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;
        assert_eq!(ids_of(&items), vec![first]);
    }

    #[tokio::test]
    async fn a_failed_copy_is_not_shown() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1).await;
        let second = copy(&mut tx, &alice, 1).await;
        sqlx::query("UPDATE m_photos.assets SET state = 'failed' WHERE id = $1")
            .bind(first)
            .execute(tx.conn())
            .await
            .unwrap();

        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;

        assert_eq!(ids_of(&items), vec![second]);
    }

    #[tokio::test]
    async fn a_stored_copy_is_shown_before_a_mounted_one() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let mounted = copy(&mut tx, &alice, 1).await;
        let stored = copy(&mut tx, &alice, 1).await;
        let alone = copy(&mut tx, &alice, 2).await;
        sqlx::query("UPDATE m_photos.assets SET origin = 'external' WHERE id = ANY($1)")
            .bind([mounted, alone])
            .execute(tx.conn())
            .await
            .unwrap();

        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;
        assert_eq!(ids_of(&items), vec![stored, alone]);

        sqlx::query("UPDATE m_photos.assets SET state = 'failed' WHERE id = $1")
            .bind(stored)
            .execute(tx.conn())
            .await
            .unwrap();
        let items = shown(&mut tx, &alice, TimelineView::Timeline).await;
        assert_eq!(ids_of(&items), vec![mounted, alone], "it has the preview");
    }

    #[tokio::test]
    async fn another_members_copy_changes_nothing() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let bobs = copy(&mut tx, &bob, 1).await;
        let alices = copy(&mut tx, &alice, 1).await;
        let bobs_before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        state(&mut tx, alices, &alice, "archived").await;

        let bobs_after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        // Bob's copy is older, and Alice must not be given it or lose hers to it.
        assert_eq!(bobs_before, bobs_after);
        let archived = shown(&mut tx, &alice, TimelineView::Archive).await;
        assert_eq!(ids_of(&archived), vec![alices]);
        let bobs_items = shown(&mut tx, &bob, TimelineView::Timeline).await;
        assert_eq!(ids_of(&bobs_items), vec![bobs]);
    }

    #[tokio::test]
    async fn an_unshared_copy_leaves_the_own_one() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let shared_file = Uuid::now_v7();
        let shared = asset(&mut tx, &alice, shared_file, "2026-07-04 10:00:00").await;
        content(&mut tx, shared, 1).await;
        share_file(&mut tx, &alice, shared_file, &bob).await;
        let own = copy(&mut tx, &bob, 1).await;
        let both = shown(&mut tx, &bob, TimelineView::Timeline).await;

        let remove = [TupleKey::new(
            ObjectRef::new("files/file", shared_file),
            "viewer",
            account(&bob),
        )];
        engine().write(&mut tx, &alice, &[], &remove).await.unwrap();
        let after = shown(&mut tx, &bob, TimelineView::Timeline).await;

        assert_eq!(ids_of(&both), vec![shared]);
        assert_eq!(ids_of(&after), vec![own]);
    }

    #[tokio::test]
    async fn any_copy_archived_archives_the_photo() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1).await;
        let second = copy(&mut tx, &alice, 1).await;
        let before = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        state(&mut tx, second, &alice, "favourite").await;
        let favourite = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let listed = shown(&mut tx, &alice, TimelineView::Timeline).await;
        sqlx::query("UPDATE m_photos.asset_account_state SET archived = true")
            .execute(tx.conn())
            .await
            .unwrap();

        assert_ne!(before.etag, favourite.etag);
        assert_eq!(listed, vec![(first, true, false)]);
        assert_eq!(shown(&mut tx, &alice, TimelineView::Timeline).await, []);
        assert_eq!(
            shown(&mut tx, &alice, TimelineView::Archive).await,
            vec![(first, true, true)]
        );
        assert_eq!(
            shown(&mut tx, &alice, TimelineView::Favourites).await,
            vec![(first, true, true)]
        );
    }

    /// A restored asset holds numbers an old client may already have seen with other values.
    #[tokio::test]
    async fn bucket_etags_from_before_a_restore_match_nothing_after_it() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-01 10:00:00").await;
        let before = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut admin = sqlx::PgPool::connect(db.admin_url())
            .await
            .unwrap()
            .acquire()
            .await
            .unwrap();
        stube_db::versions::record_floor(&mut admin).await.unwrap();
        stube_db::versions::raise_floor(db.db()).await.unwrap();

        let mut tx = begin(db.db(), home).await;
        // Only to pass the cache of this process, which a restart clears.
        sqlx::query("UPDATE m_photos.assets SET taken_local = taken_local")
            .execute(tx.conn())
            .await
            .unwrap();
        let after = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        assert_ne!(before.buckets[0].etag, after.buckets[0].etag);
    }

    #[test]
    fn bucket_etags_change_with_the_item_format() {
        let members = "0190f0d2-0000-7000-8000-000000000001:1";

        assert_ne!(
            super::bucket_etag(members),
            blake3::hash(members.as_bytes()).to_hex()[..16]
        );
    }

    #[tokio::test]
    async fn other_members_state_does_not_change_etag() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        let asset_id = asset(&mut tx, &alice, file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, file, &bob).await;
        let before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        sqlx::query("INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, favourite) VALUES (core.current_household(), $1, $2, true)")
            .bind(asset_id)
            .bind(alice.account_id().unwrap().uuid())
            .execute(tx.conn()).await.unwrap();
        let after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(before, after);
        let favourites = buckets(&mut tx, &alice, TimelineView::Favourites, 1000)
            .await
            .unwrap();
        assert_eq!(favourites.buckets[0].count, 1);
        let bob_favourites = buckets(&mut tx, &bob, TimelineView::Favourites, 1000)
            .await
            .unwrap();
        assert_eq!(bob_favourites.buckets, Vec::new());
    }

    #[tokio::test]
    async fn first_favourite_changes_callers_timeline_etag() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        let asset_id = asset(&mut tx, &alice, file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, file, &bob).await;
        let alice_before = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let bob_before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        sqlx::query("INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, favourite) VALUES (core.current_household(), $1, $2, true)")
            .bind(asset_id)
            .bind(alice.account_id().unwrap().uuid())
            .execute(tx.conn()).await.unwrap();

        let alice_after = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let bob_after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_ne!(alice_before.buckets[0].etag, alice_after.buckets[0].etag);
        assert_eq!(bob_before, bob_after);
    }

    #[tokio::test]
    async fn over_limit_is_library_too_large_problem() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        for day in 1..=3 {
            asset(
                &mut tx,
                &alice,
                Uuid::now_v7(),
                &format!("2026-07-0{day} 10:00:00"),
            )
            .await;
        }

        let problem = buckets(&mut tx, &alice, TimelineView::Timeline, 2)
            .await
            .unwrap_err();

        assert_eq!(problem.status().as_u16(), 503);
        assert_eq!(
            problem.type_uri(),
            "urn:stube:problem:photos:library-too-large"
        );
    }

    #[tokio::test]
    async fn repeated_request_skips_bucket_aggregation() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let mut setup = begin(db.db(), home).await;
        asset(&mut setup, &alice, Uuid::now_v7(), "2026-07-04 10:15:00").await;
        setup.commit().await.unwrap();
        let mut tx = begin(db.db(), home).await;

        let first = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let after_first = aggregate_calls(home.uuid());
        let second = buckets(&mut tx, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(first, second);
        assert_eq!(after_first, 1);
        assert_eq!(aggregate_calls(home.uuid()), after_first);
    }

    #[tokio::test]
    async fn asset_change_invalidates_cached_buckets() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let asset_id = {
            let mut setup = begin(db.db(), home).await;
            let asset_id = asset(&mut setup, &alice, Uuid::now_v7(), "2026-07-04 10:15:00").await;
            setup.commit().await.unwrap();
            asset_id
        };

        let mut initial_reader = begin(db.db(), home).await;
        let before = buckets(&mut initial_reader, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        let after_first_aggregate = aggregate_calls(home.uuid());
        assert_eq!(after_first_aggregate, 1);
        initial_reader.commit().await.unwrap();

        let mut cache_hit_reader = begin(db.db(), home).await;
        let cached = buckets(&mut cache_hit_reader, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();
        assert_eq!(cached, before);
        assert_eq!(aggregate_calls(home.uuid()), after_first_aggregate);
        cache_hit_reader.commit().await.unwrap();

        let mut update = begin(db.db(), home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET taken_local = '2026-08-04 10:15:00', \
             revision = revision + 1 WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(asset_id)
        .execute(update.conn())
        .await
        .unwrap();
        update.commit().await.unwrap();

        let mut updated_reader = begin(db.db(), home).await;
        let after = buckets(&mut updated_reader, &alice, TimelineView::Timeline, 1000)
            .await
            .unwrap();

        assert_eq!(before.buckets[0].key, "2026-07");
        assert_eq!(after.buckets[0].key, "2026-08");
        assert_ne!(before.etag, after.etag);
        assert_eq!(aggregate_calls(home.uuid()), after_first_aggregate + 1);
    }

    #[tokio::test]
    async fn rolled_back_state_is_not_cached_when_revision_is_reused() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "owner").await;
        let asset_id = {
            let mut tx = begin(db.db(), home).await;
            let id = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-04 10:15:00").await;
            tx.commit().await.unwrap();
            id
        };

        let mut rolled_back = begin(db.db(), home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state \
             (household_id, asset_id, account_id, favourite) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(asset_id)
        .bind(alice.account_id().unwrap().uuid())
        .execute(rolled_back.conn())
        .await
        .unwrap();
        let rolled_back_revision: i64 = sqlx::query_scalar(
            "SELECT revision FROM m_photos.account_state_revisions \
             WHERE household_id = core.current_household() AND account_id = $1",
        )
        .bind(alice.account_id().unwrap().uuid())
        .fetch_one(rolled_back.conn())
        .await
        .unwrap();
        let uncommitted = buckets(&mut rolled_back, &alice, TimelineView::Favourites, 1000)
            .await
            .unwrap();
        assert_eq!(uncommitted.buckets[0].count, 1);
        assert_eq!(rolled_back_revision, 1);
        rolled_back.rollback().await.unwrap();

        let mut committed = begin(db.db(), home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state \
             (household_id, asset_id, account_id, archived) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(asset_id)
        .bind(alice.account_id().unwrap().uuid())
        .execute(committed.conn())
        .await
        .unwrap();
        let committed_revision: i64 = sqlx::query_scalar(
            "SELECT revision FROM m_photos.account_state_revisions \
             WHERE household_id = core.current_household() AND account_id = $1",
        )
        .bind(alice.account_id().unwrap().uuid())
        .fetch_one(committed.conn())
        .await
        .unwrap();
        assert_eq!(committed_revision, rolled_back_revision);
        committed.commit().await.unwrap();

        let mut reader = begin(db.db(), home).await;
        let favourites = buckets(&mut reader, &alice, TimelineView::Favourites, 1000)
            .await
            .unwrap();

        assert_eq!(favourites.buckets, Vec::<super::Bucket>::new());
    }

    async fn fingerprint_of(tx: &mut HouseholdTx, ids: &[Uuid]) -> Vec<String> {
        let listed = crate::copies::resolve(tx, ids, None).await.unwrap();
        aggregate_buckets(tx, ids, &listed, None, None, "timeline")
            .await
            .unwrap()
            .into_iter()
            .map(|(_, _, members)| members)
            .collect()
    }

    #[tokio::test]
    async fn pairing_change_invalidates_the_stills_bucket_fingerprint() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        let unpaired = fingerprint_of(&mut tx, &[still, video]).await;

        reconcile(&mut tx, &engine(), &[still]).await.unwrap();
        let paired = fingerprint_of(&mut tx, &[still, video]).await;
        let clear = Plan {
            clear: vec![video],
            ..Plan::default()
        };
        apply(&mut tx, &clear, &Guards::new()).await.unwrap();
        let cleared = fingerprint_of(&mut tx, &[still, video]).await;

        assert_ne!(paired, unpaired, "setting the pair");
        assert_ne!(cleared, paired, "clearing the pair");
    }
}
