//! The caller-visible Music tracks used to scope library reads (music design D7).

use std::collections::HashSet;

use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{CoreProblem, Principal, Problem};
use uuid::Uuid;

/// Check only the distinct candidates in one resolver request. Never retain this set
/// across requests: structural Files moves do not advance the ACL epoch.
///
/// # Errors
///
/// Returns authorization or household errors from the current transaction.
pub(crate) async fn candidates(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    principal: &Principal,
    candidates: &[Uuid],
) -> Result<HashSet<Uuid>, Problem> {
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    if tx.household() != household {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if candidates.is_empty() {
        return Ok(HashSet::new());
    }

    let distinct: Vec<Uuid> = candidates
        .iter()
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut visible = HashSet::new();
    for chunk in distinct.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .copied()
            .map(|id| ObjectRef::new("music/track", id))
            .collect();
        let allowed = authz
            .check_batch(tx, principal, "view", &objects)
            .await
            .map_err(Problem::from)?;
        visible.extend(
            chunk
                .iter()
                .copied()
                .zip(allowed)
                .filter_map(|(id, allowed)| allowed.then_some(id)),
        );
    }
    Ok(visible)
}

#[cfg(test)]
use stube_sdk::authz::ListedObjects;

#[cfg(test)]
enum ListingPage {
    Continue(String),
    Complete(VisibleTrackSet),
}

#[cfg(test)]
fn accumulate_page(ids: &mut HashSet<Uuid>, page: ListedObjects) -> ListingPage {
    if page.all_objects {
        return ListingPage::Complete(VisibleTrackSet::AllObjects);
    }
    ids.extend(page.items);
    match page.next_cursor {
        Some(cursor) => ListingPage::Continue(cursor),
        None => ListingPage::Complete(VisibleTrackSet::Ids(std::mem::take(ids))),
    }
}

/// The track IDs visible to one caller, or the household-wide fast path.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) enum VisibleTrackSet {
    /// Every live Music track is visible; reads need no ID filter.
    AllObjects,
    /// Only these Music tracks are visible.
    Ids(HashSet<Uuid>),
}

#[cfg(test)]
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

/// Load all caller-visible Music tracks from the authorization service for this
/// transaction. Do not reuse the result across requests: the ACL epoch omits structural
/// containment changes.
///
/// # Errors
///
/// Returns the authorization or household problem from the current transaction.
#[cfg(test)]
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
    let mut ids = HashSet::new();
    let mut cursor = None;
    loop {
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
            ListingPage::Complete(set) => return Ok(set),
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

    use super::{ListedObjects, ListingPage, VisibleTrackSet, accumulate_page, load};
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

    #[test]
    fn authorized_all_objects_response_skips_id_filter() {
        let page = ListedObjects::all();
        let mut ids = HashSet::new();
        let result = accumulate_page(&mut ids, page);
        assert!(matches!(
            &result,
            ListingPage::Complete(VisibleTrackSet::AllObjects)
        ));
        let ListingPage::Complete(set) = result else {
            return;
        };
        assert!(set.ids().is_none());
        assert_eq!(set.filter(&[Uuid::now_v7(), Uuid::now_v7()]), None);
    }

    #[tokio::test]
    async fn acl_epoch_change_refreshes_visible_tracks() {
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
}
