//! Music's authorization types (music task 4.1, design D7) evaluated by the core's
//! engine: a track follows its source file, an album or artist follows any of its tracks,
//! and a playlist editor can edit but not delete.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{begin, engine, household, member, migrated, types};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{HouseholdId, Principal};
use uuid::Uuid;

fn track(id: Uuid) -> ObjectRef {
    ObjectRef::new("music/track", id)
}

fn album(id: Uuid) -> ObjectRef {
    ObjectRef::new("music/album", id)
}

fn playlist(id: Uuid) -> ObjectRef {
    ObjectRef::new("music/playlist", id)
}

fn file(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/file", id)
}

fn account(p: &Principal) -> SubjectRef {
    SubjectRef::new("core/account", p.account_id().unwrap().uuid())
}

/// Writes `(object, relation, subject)` tuples.
async fn write(
    tx: &mut HouseholdTx,
    actor: &Principal,
    tuples: Vec<(ObjectRef, &str, SubjectRef)>,
) {
    let add: Vec<TupleWrite> = tuples
        .into_iter()
        .map(|(o, r, s)| TupleWrite::permanent(TupleKey::new(o, r, s)))
        .collect();
    engine().write(tx, actor, &add, &[]).await.unwrap();
}

async fn can(tx: &mut HouseholdTx, p: &Principal, permission: &str, object: &ObjectRef) -> bool {
    engine().check(tx, p, permission, object).await.unwrap()
}

#[test]
fn types_pass_startup_validation() {
    let schema = stube_authz::schema::compile(types());

    assert!(schema.is_ok(), "{:?}", schema.err());
}

#[tokio::test]
async fn track_visible_iff_source_file_visible() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "owner").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let (source, track_id) = (Uuid::now_v7(), Uuid::now_v7());
    write(
        &mut tx,
        &alice,
        vec![
            (file(source), "editor", account(&alice)),
            (
                track(track_id),
                "source",
                SubjectRef::new("files/file", source),
            ),
        ],
    )
    .await;

    // The owner sees the track through the file they can edit.
    assert!(can(&mut tx, &alice, "view", &track(track_id)).await);
    // A track with no `source` tuple is invisible, even to the owner.
    assert!(!can(&mut tx, &alice, "view", &track(Uuid::now_v7())).await);
    // Bob has no grant on the file, so he has none on the track.
    assert!(!can(&mut tx, &bob, "view", &track(track_id)).await);

    // Sharing the file with Bob shares exactly the track it is the source of.
    write(
        &mut tx,
        &alice,
        vec![(file(source), "viewer", account(&bob))],
    )
    .await;
    assert!(can(&mut tx, &bob, "view", &track(track_id)).await);
}

#[tokio::test]
async fn album_visible_iff_some_track_visible() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "owner").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let (mine, shared) = (Uuid::now_v7(), Uuid::now_v7());
    let (album_id, private_track, shared_track) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    write(
        &mut tx,
        &alice,
        vec![
            (file(mine), "editor", account(&alice)),
            (file(shared), "editor", account(&alice)),
            (file(shared), "viewer", account(&bob)),
            (
                track(private_track),
                "source",
                SubjectRef::new("files/file", mine),
            ),
            (
                track(shared_track),
                "source",
                SubjectRef::new("files/file", shared),
            ),
            (
                album(album_id),
                "track",
                SubjectRef::new("music/track", private_track),
            ),
            (
                album(album_id),
                "track",
                SubjectRef::new("music/track", shared_track),
            ),
        ],
    )
    .await;

    // One visible track is enough for Bob to see the album, and only that track.
    assert!(can(&mut tx, &bob, "view", &album(album_id)).await);
    assert!(!can(&mut tx, &bob, "view", &track(private_track)).await);
    assert!(can(&mut tx, &bob, "view", &track(shared_track)).await);

    // With the share gone, no track is visible and the album follows.
    write(&mut tx, &alice, Vec::new()).await;
    let engine = engine();
    engine
        .write(
            &mut tx,
            &alice,
            &[],
            &[TupleKey::new(file(shared), "viewer", account(&bob))],
        )
        .await
        .unwrap();
    assert!(!can(&mut tx, &bob, "view", &album(album_id)).await);
}

#[tokio::test]
async fn playlist_editor_cannot_delete() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "owner").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let id = Uuid::now_v7();
    write(
        &mut tx,
        &alice,
        vec![
            (playlist(id), "owner", account(&alice)),
            (playlist(id), "editor", account(&bob)),
        ],
    )
    .await;

    assert!(can(&mut tx, &bob, "view", &playlist(id)).await);
    assert!(can(&mut tx, &bob, "edit", &playlist(id)).await);
    assert!(!can(&mut tx, &bob, "delete", &playlist(id)).await);
    assert!(!can(&mut tx, &bob, "share", &playlist(id)).await);
    assert!(can(&mut tx, &alice, "delete", &playlist(id)).await);
    assert!(can(&mut tx, &alice, "share", &playlist(id)).await);
}

/// A household admin may share any playlist; a member may not (design D7).
#[tokio::test]
async fn household_admin_can_share_a_playlist_but_a_member_cannot() {
    let test_db = migrated().await;
    let h: HouseholdId = household(test_db.db(), "A").await;
    let owner = member(test_db.db(), h, "member").await;
    let admin = member(test_db.db(), h, "admin").await;
    let other = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let id = Uuid::now_v7();
    write(
        &mut tx,
        &owner,
        vec![(playlist(id), "owner", account(&owner))],
    )
    .await;

    assert!(can(&mut tx, &owner, "share", &playlist(id)).await);
    assert!(can(&mut tx, &admin, "share", &playlist(id)).await);
    assert!(!can(&mut tx, &other, "share", &playlist(id)).await);
    assert!(!can(&mut tx, &other, "view", &playlist(id)).await);
}

/// A playlist viewer can view and nothing else: `viewer` implies `view` only.
#[tokio::test]
async fn playlist_viewer_can_only_view() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "owner").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let id = Uuid::now_v7();
    write(
        &mut tx,
        &alice,
        vec![
            (playlist(id), "owner", account(&alice)),
            (playlist(id), "viewer", account(&bob)),
        ],
    )
    .await;

    assert!(can(&mut tx, &bob, "view", &playlist(id)).await);
    assert!(!can(&mut tx, &bob, "edit", &playlist(id)).await);
    assert!(!can(&mut tx, &bob, "delete", &playlist(id)).await);
    assert!(!can(&mut tx, &bob, "share", &playlist(id)).await);
}

/// Share links to playlists are out of scope (design D7): the roles take sharees, not
/// `core/link`, so writing one is refused before it can grant anything.
#[tokio::test]
async fn a_playlist_rejects_a_share_link() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "owner").await;
    let mut tx = begin(test_db.db(), h).await;
    let id = Uuid::now_v7();
    let link = TupleWrite::permanent(TupleKey::new(
        playlist(id),
        "viewer",
        SubjectRef::new("core/link", Uuid::now_v7()),
    ));

    let result = engine().write(&mut tx, &alice, &[link], &[]).await;

    assert!(
        result.is_err(),
        "a share link was accepted as a playlist viewer"
    );
}
