//! The caller-visible Music tracks used to scope library reads (music design D7).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use stube_sdk::authz::{Authz, ListedObjects};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{AccountId, CoreProblem, GlobalId, HouseholdId, Principal, Problem};
use uuid::Uuid;

const CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Caller {
    Account(AccountId),
    Link(GlobalId),
    Token(String),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct CacheKey {
    household: HouseholdId,
    caller: Caller,
    acl_epoch: u64,
}

impl CacheKey {
    fn new(household: HouseholdId, principal: &Principal, acl_epoch: u64) -> Self {
        let caller = principal.account_id().map_or_else(
            || {
                principal.link_id().map_or_else(
                    || Caller::Token(principal.token_id().as_str().to_owned()),
                    |link| Caller::Link(link.clone()),
                )
            },
            Caller::Account,
        );
        Self {
            household,
            caller,
            acl_epoch,
        }
    }
}

#[derive(Clone, Debug)]
enum CachedSet {
    AllObjects,
    Ids(Arc<HashSet<Uuid>>),
}

#[derive(Clone, Debug)]
struct CacheEntry {
    loaded_at: Instant,
    set: CachedSet,
}

#[derive(Debug, Default)]
struct VisibilityCache(Mutex<HashMap<CacheKey, CacheEntry>>);

impl VisibilityCache {
    fn get(&self, key: &CacheKey, now: Instant) -> Option<CachedSet> {
        let mut entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.retain(|_, entry| now.saturating_duration_since(entry.loaded_at) < CACHE_TTL);
        entries.get(key).map(|entry| entry.set.clone())
    }

    fn insert(&self, key: CacheKey, set: CachedSet, now: Instant) {
        let mut entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.retain(|cached_key, entry| {
            now.saturating_duration_since(entry.loaded_at) < CACHE_TTL
                && (cached_key.household != key.household
                    || cached_key.caller != key.caller
                    || cached_key.acl_epoch == key.acl_epoch)
        });
        entries.insert(
            key,
            CacheEntry {
                loaded_at: now,
                set,
            },
        );
    }
}

static CACHE: OnceLock<VisibilityCache> = OnceLock::new();

enum ListingPage {
    Continue(String),
    Complete(CachedSet),
}

fn accumulate_page(ids: &mut HashSet<Uuid>, page: ListedObjects) -> ListingPage {
    if page.all_objects {
        return ListingPage::Complete(CachedSet::AllObjects);
    }
    ids.extend(page.items);
    match page.next_cursor {
        Some(cursor) => ListingPage::Continue(cursor),
        None => ListingPage::Complete(CachedSet::Ids(Arc::new(std::mem::take(ids)))),
    }
}

/// The track IDs visible to one caller, or the household-wide fast path.
#[derive(Clone, Debug)]
pub(crate) enum VisibleTrackSet {
    /// Every live Music track is visible; reads need no ID filter.
    AllObjects,
    /// Only these Music tracks are visible.
    Ids(Arc<HashSet<Uuid>>),
}

impl VisibleTrackSet {
    /// The caller-visible IDs, or `None` when the query should skip the ID filter.
    #[must_use]
    pub(crate) fn ids(&self) -> Option<&HashSet<Uuid>> {
        match self {
            Self::AllObjects => None,
            Self::Ids(ids) => Some(ids),
        }
    }

    /// A filtered candidate list, or `None` to skip filtering for all objects.
    #[must_use]
    pub(crate) fn filter(&self, candidates: &[Uuid]) -> Option<Vec<Uuid>> {
        self.ids().map(|visible| {
            candidates
                .iter()
                .copied()
                .filter(|id| visible.contains(id))
                .collect()
        })
    }
}

/// Load and cache all caller-visible Music tracks for one ACL epoch.
///
/// # Errors
///
/// Returns the authorization or household problem from the current transaction.
pub(crate) async fn load(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<VisibleTrackSet, Problem> {
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    if tx.household() != household {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let epoch = authz.acl_epoch(tx).await.map_err(Problem::from)?;
    let key = CacheKey::new(household, principal, epoch);
    let cache = CACHE.get_or_init(VisibilityCache::default);
    let now = Instant::now();
    if let Some(set) = cache.get(&key, now) {
        return Ok(VisibleTrackSet::from(set));
    }

    let mut ids = HashSet::new();
    let mut cursor = None;
    let set = loop {
        let page: ListedObjects = authz
            .list_objects(
                tx,
                principal,
                "view",
                "music/track",
                cursor.as_deref(),
                u16::MAX,
            )
            .await
            .map_err(Problem::from)?;
        match accumulate_page(&mut ids, page) {
            ListingPage::Continue(next) => cursor = Some(next),
            ListingPage::Complete(set) => break set,
        }
    };
    cache.insert(key, set.clone(), now);
    Ok(VisibleTrackSet::from(set))
}

impl From<CachedSet> for VisibleTrackSet {
    fn from(value: CachedSet) -> Self {
        match value {
            CachedSet::AllObjects => Self::AllObjects,
            CachedSet::Ids(ids) => Self::Ids(ids),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use super::{
        Arc, CACHE_TTL, CacheKey, CachedSet, Caller, Duration, Instant, ListedObjects, ListingPage,
        VisibilityCache, VisibleTrackSet, accumulate_page, load,
    };
    use crate::music_test_common as common;

    async fn fixture() -> (TestDb, HouseholdId, Principal, Principal) {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music visibility").await;
        let owner = common::member(db.db(), household, "owner").await;
        let member = common::member(db.db(), household, "member").await;
        (db, household, owner, member)
    }

    async fn add_track(
        db: &TestDb,
        household: HouseholdId,
        owner: &Principal,
        folder_id: Uuid,
        folder_viewer: Option<&Principal>,
        household_visible: bool,
    ) -> Uuid {
        let file_id = Uuid::now_v7();
        let track_id = Uuid::now_v7();
        let mut tx = common::begin(db.db(), household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
              folder_path, file_name, state, title, sort_title, title_key) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
                     'Music', 'track.flac', 'indexed', 'Track', 'Track', 'track')",
        )
        .bind(track_id)
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(folder_id)
        .execute(tx.conn())
        .await
        .unwrap();

        let file = ObjectRef::new("files/file", file_id);
        let folder = ObjectRef::new("files/folder", folder_id);
        let track = ObjectRef::new("music/track", track_id);
        let mut tuples = vec![
            TupleWrite::permanent(TupleKey::new(folder.clone(), "owner", account(owner))),
            TupleWrite::permanent(TupleKey::new(
                file,
                "parent",
                SubjectRef::new("files/folder", folder_id),
            )),
            TupleWrite::permanent(TupleKey::new(
                track,
                "source",
                SubjectRef::new("files/file", file_id),
            )),
        ];
        if let Some(viewer) = folder_viewer {
            tuples.push(TupleWrite::permanent(TupleKey::new(
                folder.clone(),
                "viewer",
                account(viewer),
            )));
        }
        if household_visible {
            tuples.push(TupleWrite::permanent(TupleKey::new(
                folder,
                "viewer",
                SubjectRef::new("core/household", household.uuid()).with_relation("view"),
            )));
        }
        common::engine()
            .write(&mut tx, owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        track_id
    }

    fn account(principal: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid())
    }

    async fn grant_folder_view(
        db: &TestDb,
        household: HouseholdId,
        owner: &Principal,
        folder_id: Uuid,
        viewer: &Principal,
    ) {
        let mut tx = common::begin(db.db(), household).await;
        let tuple = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/folder", folder_id),
            "viewer",
            account(viewer),
        ));
        common::engine()
            .write(&mut tx, owner, &[tuple], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn revoke_folder_view(
        db: &TestDb,
        household: HouseholdId,
        owner: &Principal,
        folder_id: Uuid,
        viewer: &Principal,
    ) {
        let mut tx = common::begin(db.db(), household).await;
        let tuple = TupleKey::new(
            ObjectRef::new("files/folder", folder_id),
            "viewer",
            account(viewer),
        );
        common::engine()
            .write(&mut tx, owner, &[], &[tuple])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn visible(
        db: &TestDb,
        household: HouseholdId,
        principal: &Principal,
    ) -> VisibleTrackSet {
        let mut tx = common::begin(db.db(), household).await;
        let result = load(&common::engine(), &mut tx, principal).await.unwrap();
        tx.commit().await.unwrap();
        result
    }

    #[tokio::test]
    fn authorized_all_objects_response_skips_id_filter() {
        let page = ListedObjects::all();
        let mut ids = HashSet::new();
        let result = accumulate_page(&mut ids, page);
        assert!(matches!(
            &result,
            ListingPage::Complete(CachedSet::AllObjects)
        ));
        let ListingPage::Complete(set) = result else {
            return;
        };
        let tracks = VisibleTrackSet::from(set);

        assert!(tracks.ids().is_none());
        assert_eq!(tracks.filter(&[Uuid::now_v7(), Uuid::now_v7()]), None);
    }

    #[tokio::test]
    async fn acl_epoch_change_invalidates_cache() {
        let (db, household, owner, member) = fixture().await;
        let folder_id = Uuid::now_v7();
        let track_id = add_track(&db, household, &owner, folder_id, None, false).await;
        assert!(
            visible(&db, household, &member)
                .await
                .ids()
                .unwrap()
                .is_empty()
        );

        grant_folder_view(&db, household, &owner, folder_id, &member).await;

        let tracks = visible(&db, household, &member).await;

        assert_eq!(tracks.ids().unwrap(), &HashSet::from([track_id]));

        revoke_folder_view(&db, household, &owner, folder_id, &member).await;

        let tracks = visible(&db, household, &member).await;

        assert!(tracks.ids().unwrap().is_empty());
    }

    #[tokio::test]
    async fn private_folder_tracks_hidden_from_other_member() {
        let (db, household, owner, member) = fixture().await;
        let private_folder = Uuid::now_v7();
        let shared_folder = Uuid::now_v7();
        let private_track = add_track(&db, household, &owner, private_folder, None, false).await;
        let shared_track =
            add_track(&db, household, &owner, shared_folder, Some(&member), false).await;

        let tracks = visible(&db, household, &member).await;

        assert_eq!(tracks.ids().unwrap(), &HashSet::from([shared_track]));
        assert!(!tracks.ids().unwrap().contains(&private_track));
    }

    #[test]
    fn cached_track_set_expires_after_one_minute() {
        let cache = VisibilityCache::default();
        let key = CacheKey {
            household: HouseholdId::new(),
            caller: Caller::Token("cache-expiry-test".to_owned()),
            acl_epoch: 1,
        };
        let now = Instant::now();
        cache.insert(key.clone(), CachedSet::Ids(Arc::new(HashSet::new())), now);

        assert!(cache.get(&key, now + Duration::from_secs(59)).is_some());
        assert!(cache.get(&key, now + CACHE_TTL).is_none());
    }
}
