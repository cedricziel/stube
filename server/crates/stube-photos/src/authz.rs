//! The Photos authorization types (design D7).
//!
//! `photos/asset` reads Files' permissions through its `source` relation, so a Files
//! share or unshare changes what Photo viewers see without a Photos event. Albums are
//! private by default: only their owner and sharees see them, never the household's
//! administrators. `photos/person` is contributed by photo intelligence alone.

use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};

/// `photos/asset` and `photos/album`.
#[must_use]
pub fn types() -> [AuthzTypeDef; 2] {
    [
        AuthzTypeDef::new("asset")
            // Exactly one, written at ingestion; `source->view` is the timeline.
            .relation("source", [S::type_("files/file")])
            .relation("in_album", [S::type_("photos/album")])
            // A single-photo link and nothing else: a person or group sees a photo
            // through its file or an album (design D7).
            .relation("viewer", [S::LINK])
            .permission("library", ["source->view"])
            .permission("view", ["library", "in_album->view", "viewer"])
            .permission("edit", ["source->edit"])
            .permission("share", ["source->share"])
            // Only an editor of the file places a photo in front of a new audience.
            // `share` alone does not: household managers hold it on every file to manage
            // files, which is no consent of the person who shared a photo with them.
            .permission("curate", ["source->edit"])
            .visibility("view")
            .link_share_role("viewer", "view"),
        AuthzTypeDef::new("album")
            // An owner made a guest keeps the tuple for a later promotion, and nothing else.
            .relation("owner", [S::ACCOUNT])
            .members_only_relation("owner")
            .relation("editor", S::SHAREES)
            // Named household members and "everyone in the household"; no guest, group
            // or link sees an album.
            .relation("viewer", [S::ACCOUNT, S::HOUSEHOLD_EDIT])
            .members_only_relation("viewer")
            // Adds their own photos, and nothing else `editor` could.
            .relation("contributor", [S::ACCOUNT, S::HOUSEHOLD_EDIT])
            .members_only_relation("contributor")
            .permission("edit", ["owner", "editor"])
            .permission("add", ["owner", "contributor"])
            .permission("view", ["viewer", "add", "edit"])
            .permission("delete", ["owner"])
            .permission("share", ["owner"])
            .visibility("view")
            // No `editor` share role: nobody but the owner edits an album yet.
            .share_role("viewer", "view")
            .share_role("contributor", "add")
            .leavable(),
    ]
}

/// `photos/person`, someone whose face is in photos. Everybody but guests may see and name
/// people, but each only those who are in a photo they may view (photo-intelligence design
/// D12), which this type cannot say: see `PhotosStore::seen`.
#[must_use]
pub fn person() -> AuthzTypeDef {
    AuthzTypeDef::new("person")
        .permission("view", ["household:edit"])
        .permission("edit", ["household:edit"])
        .permission("delete", ["household:manage"])
        .visibility("view")
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{GlobalId, HouseholdId, Principal};
    use uuid::Uuid;

    use super::*;
    use crate::test_support::{begin, engine, household, member, migrated};

    #[test]
    fn left_household_shares_are_an_albums_alone() {
        let leavable: Vec<String> = types()
            .into_iter()
            .filter(|def| def.leavable)
            .map(|def| def.name)
            .collect();
        assert_eq!(leavable, ["album"]);
    }

    fn asset(id: Uuid) -> ObjectRef {
        ObjectRef::new("photos/asset", id)
    }

    fn album(id: Uuid) -> ObjectRef {
        ObjectRef::new("photos/album", id)
    }

    fn file(id: Uuid) -> ObjectRef {
        ObjectRef::new("files/file", id)
    }

    fn account(principal: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid())
    }

    fn link(id: Uuid) -> SubjectRef {
        SubjectRef::new("core/link", id)
    }

    async fn write(
        tx: &mut HouseholdTx,
        actor: &Principal,
        tuples: Vec<(ObjectRef, &str, SubjectRef)>,
    ) {
        let add: Vec<TupleWrite> = tuples
            .into_iter()
            .map(|(object, relation, subject)| {
                TupleWrite::permanent(TupleKey::new(object, relation, subject))
            })
            .collect();
        engine().write(tx, actor, &add, &[]).await.unwrap();
    }

    async fn revoke(
        tx: &mut HouseholdTx,
        actor: &Principal,
        tuples: Vec<(ObjectRef, &str, SubjectRef)>,
    ) {
        let remove: Vec<TupleKey> = tuples
            .into_iter()
            .map(|(object, relation, subject)| TupleKey::new(object, relation, subject))
            .collect();
        engine().write(tx, actor, &[], &remove).await.unwrap();
    }

    async fn can(
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        object: &ObjectRef,
    ) -> bool {
        engine()
            .check(tx, principal, permission, object)
            .await
            .unwrap()
    }

    /// A live share link of `home`, returning the principal that redeems it.
    async fn link_principal(db: &stube_db::Db, home: HouseholdId, object: &ObjectRef) -> Principal {
        let id = Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, $3, $4, 'viewer', $5, \
             now() + interval '1 day', $1)",
        )
        .bind(id)
        .bind(home)
        .bind(&object.type_name)
        .bind(object.id)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let link_id = GlobalId::from_parts("core", "link", id).unwrap();
        Principal::mint_link(
            link_id,
            home,
            stube_sdk::principal::Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        )
    }

    #[tokio::test]
    async fn library_follows_file_view() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let alice = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let (file_id, asset_id) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        write(
            &mut tx,
            &alice,
            vec![
                (file(file_id), "viewer", account(&bob)),
                (
                    asset(asset_id),
                    "source",
                    SubjectRef::new("files/file", file_id),
                ),
            ],
        )
        .await;

        assert!(can(&mut tx, &bob, "library", &asset(asset_id)).await);
        assert!(can(&mut tx, &bob, "view", &asset(asset_id)).await);

        revoke(
            &mut tx,
            &alice,
            vec![(file(file_id), "viewer", account(&bob))],
        )
        .await;

        assert!(!can(&mut tx, &bob, "library", &asset(asset_id)).await);
        assert!(!can(&mut tx, &bob, "view", &asset(asset_id)).await);
    }

    #[tokio::test]
    async fn album_viewer_sees_items() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let alice = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let (album_id, asset_id) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        write(
            &mut tx,
            &alice,
            vec![
                (album(album_id), "owner", account(&alice)),
                (album(album_id), "viewer", account(&bob)),
                (
                    asset(asset_id),
                    "in_album",
                    SubjectRef::new("photos/album", album_id),
                ),
            ],
        )
        .await;

        assert!(can(&mut tx, &bob, "view", &album(album_id)).await);
        assert!(can(&mut tx, &bob, "view", &asset(asset_id)).await);
        // Viewing an album does not grant editing it or curating its assets.
        assert!(!can(&mut tx, &bob, "edit", &album(album_id)).await);
        assert!(!can(&mut tx, &bob, "curate", &asset(asset_id)).await);
    }

    #[tokio::test]
    async fn admin_cannot_view_private_album() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let alice = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let album_id = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        write(
            &mut tx,
            &alice,
            vec![(album(album_id), "owner", account(&alice))],
        )
        .await;

        assert!(can(&mut tx, &alice, "view", &album(album_id)).await);
        assert!(!can(&mut tx, &admin, "view", &album(album_id)).await);
    }

    #[tokio::test]
    async fn album_takes_no_link_viewer() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let alice = member(db, home, "member").await;
        let album_id = Uuid::now_v7();
        let visitor = link_principal(db, home, &album(album_id)).await;
        let mut tx = begin(db, home).await;

        let add = [TupleWrite::permanent(TupleKey::new(
            album(album_id),
            "viewer",
            link(visitor.link_id().unwrap().uuid()),
        ))];
        let refused = engine().write(&mut tx, &alice, &add, &[]).await;

        assert!(refused.is_err());
    }

    #[tokio::test]
    async fn asset_link_viewer_sees_only_that_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let alice = member(db, home, "member").await;
        let (shared, other) = (Uuid::now_v7(), Uuid::now_v7());
        let visitor = link_principal(db, home, &asset(shared)).await;
        let mut tx = begin(db, home).await;
        write(
            &mut tx,
            &alice,
            vec![
                (
                    asset(shared),
                    "viewer",
                    link(visitor.link_id().unwrap().uuid()),
                ),
                (
                    asset(shared),
                    "source",
                    SubjectRef::new("files/file", Uuid::now_v7()),
                ),
                (
                    asset(other),
                    "source",
                    SubjectRef::new("files/file", Uuid::now_v7()),
                ),
            ],
        )
        .await;

        assert!(can(&mut tx, &visitor, "view", &asset(shared)).await);
        assert!(!can(&mut tx, &visitor, "library", &asset(shared)).await);
        assert!(!can(&mut tx, &visitor, "view", &asset(other)).await);
    }

    #[tokio::test]
    async fn asset_share_follows_file_share() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let admin = member(db, home, "admin").await;
        let alice = member(db, home, "member").await;
        let (file_id, asset_id) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        write(
            &mut tx,
            &admin,
            vec![(
                asset(asset_id),
                "source",
                SubjectRef::new("files/file", file_id),
            )],
        )
        .await;

        // The fake Files type grants `share` through `household:manage`, which an
        // administrator holds and a member does not. It does not let them curate.
        assert!(can(&mut tx, &admin, "share", &asset(asset_id)).await);
        assert!(!can(&mut tx, &admin, "curate", &asset(asset_id)).await);
        assert!(!can(&mut tx, &alice, "share", &asset(asset_id)).await);
        assert!(!can(&mut tx, &alice, "curate", &asset(asset_id)).await);
    }

    #[tokio::test]
    async fn guest_cannot_view_person() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let person = ObjectRef::new("photos/person", Uuid::now_v7());
        for (role, may) in [
            ("admin", [true, true, true]),
            ("member", [true, true, false]),
            ("guest", [false; 3]),
        ] {
            let principal = member(db, home, role).await;
            let mut tx = begin(db, home).await;
            for (permission, may) in ["view", "edit", "delete"].into_iter().zip(may) {
                let can = can(&mut tx, &principal, permission, &person).await;
                assert_eq!(can, may, "{role} {permission}");
            }
        }
        let visitor = link_principal(db, home, &asset(Uuid::now_v7())).await;
        let mut tx = begin(db, home).await;
        assert!(!can(&mut tx, &visitor, "view", &person).await);
    }

    #[test]
    fn no_person_type_contributed() {
        let names: Vec<String> = types().iter().map(|def| def.name.clone()).collect();

        assert_eq!(names, ["asset", "album"]);
        for def in types() {
            assert_eq!(def.errors, [], "{}", def.name);
            assert_eq!(def.visibility, "view", "{}", def.name);
        }
    }
}
