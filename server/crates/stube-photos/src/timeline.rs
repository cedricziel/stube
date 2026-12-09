//! Viewer-specific timeline bucket aggregation (Photos design D9).

use stube_sdk::{Problem, Principal};
use stube_sdk::authz::Authz;
use stube_sdk::scope::HouseholdTx;

/// A state-filtered timeline view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimelineView {
    /// Assets outside the archive and hidden views.
    Timeline,
    /// Assets marked favourite by the caller.
    Favourites,
    /// Assets archived by the caller.
    Archive,
    /// Assets hidden by the caller.
    Hidden,
}

/// A non-empty month in the caller's visible library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Bucket {
    /// Local capture month in `YYYY-MM` form.
    pub key: String,
    /// Visible assets in this month.
    pub count: u64,
    /// Stable, caller-specific content validator.
    pub etag: String,
}

/// The buckets and a validator for the full list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BucketList {
    /// Non-empty months, newest first.
    pub buckets: Vec<Bucket>,
    /// Strong validator for the ordered bucket list.
    pub etag: String,
}

/// Lists the caller's buckets. The authorization set is deliberately resolved on every
/// call so a Files share change is reflected without requiring a Photos event.
pub(crate) async fn bucket_list(
    _tx: &mut HouseholdTx,
    _authz: &dyn Authz,
    _principal: &Principal,
    _view: TimelineView,
    _kind: Option<&str>,
    _max_library_set: u32,
) -> Result<BucketList, Problem> {
    Ok(BucketList {
        buckets: Vec::new(),
        etag: "\"empty\"".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{Problem, Principal};
    use uuid::Uuid;

    use super::{BucketList, TimelineView, bucket_list};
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
        bucket_list(tx, &engine(), principal, view, None, max).await
    }

    #[tokio::test]
    async fn shared_folder_in_both_timelines() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        let asset_id = asset(&mut tx, &alice, file, "2026-07-04 10:15:00").await;
        share_file(&mut tx, &alice, file, &bob).await;

        let alice_list = buckets(&mut tx, &alice, TimelineView::Timeline, 1000).await.unwrap();
        let bob_list = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();

        assert_eq!(alice_list.buckets.len(), 1);
        assert_eq!(alice_list.buckets[0].key, "2026-07");
        assert_eq!(alice_list.buckets[0].count, 1);
        assert_eq!(alice_list, bob_list, "shared asset {asset_id}");
    }

    #[tokio::test]
    async fn album_only_not_in_timeline() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let album_asset = asset(&mut tx, &alice, Uuid::now_v7(), "2026-06-01 10:00:00").await;
        let shared_file = Uuid::now_v7();
        let shared_asset = asset(&mut tx, &alice, shared_file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, shared_file, &bob).await;
        let album = Uuid::now_v7();
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album), "owner", account(&alice),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album), "viewer", account(&bob),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", album_asset), "in_album", SubjectRef::new("photos/album", album),
            )),
        ];
        engine().write(&mut tx, &alice, &add, &[]).await.unwrap();

        let list = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();

        assert_eq!(list.buckets.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(), ["2026-07"]);
        assert_eq!(list.buckets[0].count, 1, "visible file asset {shared_asset}");
    }

    #[tokio::test]
    async fn private_photo_never_counted() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let shared_file = Uuid::now_v7();
        asset(&mut tx, &alice, shared_file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, shared_file, &bob).await;
        let before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();
        asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-02 10:00:00").await;
        let after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();

        assert_eq!(before, after);
        assert_eq!(after.buckets[0].count, 1);
    }

    #[tokio::test]
    async fn unshare_changes_etags_without_event() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        asset(&mut tx, &alice, file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, file, &bob).await;
        let before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();
        let remove = [TupleKey::new(
            ObjectRef::new("files/file", file), "viewer", account(&bob),
        )];
        engine().write(&mut tx, &alice, &[], &remove).await.unwrap();
        let after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();

        assert_eq!(before.buckets[0].count, 1);
        assert!(after.buckets.is_empty());
        assert_ne!(before.etag, after.etag);
    }

    #[tokio::test]
    async fn other_members_state_does_not_change_etag() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let file = Uuid::now_v7();
        let asset_id = asset(&mut tx, &alice, file, "2026-07-01 10:00:00").await;
        share_file(&mut tx, &alice, file, &bob).await;
        let before = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();
        sqlx::query("INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, favourite) VALUES (core.current_household(), $1, $2, true)")
            .bind(asset_id)
            .bind(alice.account_id().unwrap().uuid())
            .execute(tx.conn()).await.unwrap();
        let after = buckets(&mut tx, &bob, TimelineView::Timeline, 1000).await.unwrap();

        assert_eq!(before, after);
    }

    #[tokio::test]
    async fn over_limit_is_library_too_large_problem() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        for day in 1..=3 {
            asset(&mut tx, &alice, Uuid::now_v7(), &format!("2026-07-0{day} 10:00:00")).await;
        }

        let problem = buckets(&mut tx, &alice, TimelineView::Timeline, 2).await.unwrap_err();

        assert_eq!(problem.status().as_u16(), 503);
        assert_eq!(problem.type_uri(), "urn:stube:problem:photos:library-too-large");
    }
}
