//! The caller-visible Music tracks used to scope library reads (music design D7).

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]
    #![expect(clippy::missing_panics_doc, reason = "tests fail by panicking")]

    use std::collections::HashSet;

    use stube_db::testing::TestDb;
    use stube_sdk::authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use super::{VisibleTrackSet, load};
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
    async fn all_objects_skips_id_filter() {
        let (db, household, owner, member) = fixture().await;
        let folder_id = Uuid::now_v7();
        let track_id = add_track(&db, household, &owner, folder_id, Some(&member), true).await;

        let tracks = visible(&db, household, &member).await;

        assert!(tracks.is_all_objects());
        assert_eq!(tracks.filter(&[track_id, Uuid::now_v7()]), None);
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
        assert!(!tracks.contains(private_track));
    }
}
