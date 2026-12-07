//! Tree primitives (files tasks 5.2 and 5.3): ancestor chains, liveness, depth, the
//! visible-ancestor rule (design D27) and sibling name conflicts.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::collections::HashSet;

use common::{begin, folder, household, migrated, space};
use stube_db::testing::TestDb;
use stube_files::names::Name;
use stube_files::tree::{Chain, OnConflict, Resolved, ViewCheck, resolve_name};
use stube_sdk::BoxFuture;
use stube_sdk::Problem;
use stube_sdk::authz::ObjectRef;
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

/// Views exactly the listed nodes.
struct Sees(HashSet<Uuid>);

impl ViewCheck for Sees {
    fn can_view<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, Problem>> {
        Box::pin(async move { Ok(objects.iter().map(|o| self.0.contains(&o.id)).collect()) })
    }
}

async fn fixture() -> (TestDb, HouseholdTx, Uuid, Uuid) {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let mut tx = begin(test_db.db(), h).await;
    let (space, root) = space(&mut tx).await;
    (test_db, tx, space, root)
}

/// `root/A/Trips/2026`; returns `[A, Trips, 2026]`.
async fn trips(tx: &mut HouseholdTx, space: Uuid, root: Uuid) -> [Uuid; 3] {
    let a = folder(tx, space, root, "A").await;
    let t = folder(tx, space, a, "Trips").await;
    let y = folder(tx, space, t, "2026").await;
    [a, t, y]
}

async fn chain(tx: &mut HouseholdTx, node: Uuid) -> Chain {
    Chain::load(tx, node).await.unwrap().unwrap()
}

#[tokio::test]
async fn chain_runs_from_node_to_root() {
    let (_db, mut tx, space, root) = fixture().await;
    let [a, t, y] = trips(&mut tx, space, root).await;

    let chain = chain(&mut tx, y).await;

    let ids: Vec<Uuid> = chain.nodes().iter().map(|n| n.id).collect();
    assert_eq!(ids, [y, t, a, root]);
    assert_eq!(chain.depth(), 3);
    assert!(chain.is_live());
    assert!(
        Chain::load(&mut tx, Uuid::now_v7())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn node_below_trashed_folder_is_not_live() {
    let (_db, mut tx, space, root) = fixture().await;
    let [_, t, y] = trips(&mut tx, space, root).await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(t)
        .execute(tx.conn())
        .await
        .unwrap();

    assert!(!chain(&mut tx, y).await.is_live());
    assert!(!chain(&mut tx, t).await.is_live());
}

#[tokio::test]
async fn depth_33_is_too_deep() {
    let (_db, mut tx, space, root) = fixture().await;
    let mut parent = root;
    for level in 1..=32 {
        parent = folder(&mut tx, space, parent, &format!("f{level}")).await;
    }
    let at_32 = chain(&mut tx, parent).await;
    assert_eq!(at_32.depth(), 32);
    let at_31 = chain(&mut tx, at_32.nodes()[1].id).await;
    at_31.check_room_below(1).unwrap();

    let problem = at_32.check_room_below(1).unwrap_err();

    assert_eq!(problem.type_uri(), "urn:stube:problem:files:too-deep");
    // A row written past the limit by hand is refused on read, too.
    let deeper = folder(&mut tx, space, parent, "f33").await;
    let problem = Chain::load(&mut tx, deeper).await.unwrap_err();
    assert_eq!(problem.type_uri(), "urn:stube:problem:files:too-deep");
}

#[tokio::test]
async fn breadcrumbs_stop_at_highest_visible_ancestor() {
    let (_db, mut tx, space, root) = fixture().await;
    let [a, t, y] = trips(&mut tx, space, root).await;
    let chain = chain(&mut tx, y).await;

    // Shared `2026` and the root, but not `Trips` in between: the path starts at 2026.
    let sees = Sees(HashSet::from([y, root, a]));
    let path = chain.visible(&mut tx, &sees).await.unwrap().unwrap();
    let ids: Vec<Uuid> = path.nodes().iter().map(|n| n.id).collect();
    assert_eq!(ids, [y]);
    assert!(path.is_cut());
    // The invisible parent above the cut point must not leak its id.
    assert_eq!(path.nodes()[0].parent, None);

    let sees = Sees(HashSet::from([y, t, a, root]));
    let path = chain.visible(&mut tx, &sees).await.unwrap().unwrap();
    let ids: Vec<Uuid> = path.nodes().iter().map(|n| n.id).collect();
    assert_eq!(ids, [root, a, t, y]);
    assert!(!path.is_cut());

    let sees = Sees(HashSet::from([t, a, root]));
    assert!(chain.visible(&mut tx, &sees).await.unwrap().is_none());
}

#[tokio::test]
async fn stat_parent_is_null_when_parent_invisible() {
    let (_db, mut tx, space, root) = fixture().await;
    let [_, t, y] = trips(&mut tx, space, root).await;
    let chain = chain(&mut tx, y).await;

    let hidden = chain.visible(&mut tx, &Sees(HashSet::from([y]))).await;
    assert_eq!(hidden.unwrap().unwrap().parent(), None);

    let shown = chain.visible(&mut tx, &Sees(HashSet::from([y, t]))).await;
    assert_eq!(shown.unwrap().unwrap().parent().map(|p| p.id), Some(t));
}

#[tokio::test]
async fn resolver_subtitle_omits_invisible_ancestors() {
    let (_db, mut tx, space, root) = fixture().await;
    let [a, t, y] = trips(&mut tx, space, root).await;
    let photo = folder(&mut tx, space, y, "beach").await;
    let chain = chain(&mut tx, photo).await;

    let sees = Sees(HashSet::from([photo, y]));
    let location = chain
        .visible(&mut tx, &sees)
        .await
        .unwrap()
        .unwrap()
        .location();
    assert_eq!(location, "… / 2026");
    assert!(!location.contains("Trips") && !location.contains('A'));

    let sees = Sees(HashSet::from([photo, y, t, a, root]));
    let location = chain
        .visible(&mut tx, &sees)
        .await
        .unwrap()
        .unwrap()
        .location();
    assert_eq!(location, "A / Trips / 2026");
}

/// A managed file `name` below `parent`.
async fn file(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, size) VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, \
         'managed', $6, 1)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .bind([0_u8; 32].to_vec())
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

async fn resolve(tx: &mut HouseholdTx, parent: Uuid, name: &str, on: OnConflict) -> Resolved {
    resolve_name(
        tx,
        parent,
        Name::parse(name, "/name").unwrap(),
        None,
        on,
        true,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn rename_picks_smallest_free_suffix_before_extension() {
    let (_db, mut tx, space, root) = fixture().await;
    for name in ["IMG_1.jpg", "IMG_1 (1).jpg", "IMG_1 (3).jpg"] {
        folder(&mut tx, space, root, name).await;
    }

    let resolved = resolve(&mut tx, root, "img_1.JPG", OnConflict::Rename).await;
    assert_eq!(
        resolved,
        Resolved::Free(Name::parse("img_1 (2).JPG", "/name").unwrap())
    );

    let resolved = resolve(&mut tx, root, "new.jpg", OnConflict::Rename).await;
    assert_eq!(
        resolved,
        Resolved::Free(Name::parse("new.jpg", "/name").unwrap())
    );
}

#[tokio::test]
async fn fail_reports_existing_global_id() {
    let (_db, mut tx, space, root) = fixture().await;
    let existing = folder(&mut tx, space, root, "Report.pdf").await;

    let problem = resolve_name(
        &mut tx,
        root,
        Name::parse("REPORT.pdf", "/name").unwrap(),
        None,
        OnConflict::Fail,
        true,
    )
    .await
    .unwrap_err();

    assert_eq!(problem.type_uri(), "urn:stube:problem:files:name-conflict");
    let body = serde_json::to_value(&problem).unwrap();
    assert_eq!(body["existing"], format!("stube:files:folder:{existing}"));

    // `replace` never replaces a folder.
    let problem = resolve_name(
        &mut tx,
        root,
        Name::parse("Report.pdf", "/name").unwrap(),
        None,
        OnConflict::Replace,
        true,
    )
    .await
    .unwrap_err();
    assert_eq!(problem.type_uri(), "urn:stube:problem:files:name-conflict");
}

#[tokio::test]
async fn rename_keeps_long_names_within_255_bytes() {
    let (_db, mut tx, space, root) = fixture().await;
    let long = format!("{}.jpg", "\u{e9}".repeat(125)); // 250 + 4 bytes
    folder(&mut tx, space, root, &long).await;

    let Resolved::Free(name) = resolve(&mut tx, root, &long, OnConflict::Rename).await else {
        panic!("expected a free name");
    };

    assert!(name.as_str().len() <= 255);
    assert!(name.as_str().ends_with(" (1).jpg"), "{}", name.as_str());
}

#[tokio::test]
async fn folder_rename_appends_suffix_at_end() {
    let (_db, mut tx, space, root) = fixture().await;
    folder(&mut tx, space, root, "v1.2").await;

    let resolved = resolve_name(
        &mut tx,
        root,
        Name::parse("v1.2", "/name").unwrap(),
        None,
        OnConflict::Rename,
        false,
    )
    .await
    .unwrap();

    assert_eq!(
        resolved,
        Resolved::Free(Name::parse("v1.2 (1)", "/name").unwrap())
    );
}

#[tokio::test]
async fn rename_to_another_case_is_free() {
    let (_db, mut tx, space, root) = fixture().await;
    let id = folder(&mut tx, space, root, "Report.pdf").await;

    for on in [OnConflict::Fail, OnConflict::Rename] {
        let resolved = resolve_name(
            &mut tx,
            root,
            Name::parse("REPORT.pdf", "/name").unwrap(),
            Some(id),
            on,
            true,
        )
        .await
        .unwrap();
        assert_eq!(
            resolved,
            Resolved::Free(Name::parse("REPORT.pdf", "/name").unwrap())
        );
    }

    // Without the exclusion the node collides with itself.
    let problem = resolve_name(
        &mut tx,
        root,
        Name::parse("REPORT.pdf", "/name").unwrap(),
        None,
        OnConflict::Fail,
        true,
    )
    .await
    .unwrap_err();
    assert_eq!(problem.type_uri(), "urn:stube:problem:files:name-conflict");
}

#[tokio::test]
async fn replace_targets_an_existing_file() {
    let (_db, mut tx, space, root) = fixture().await;
    let existing = file(&mut tx, space, root, "IMG_1.jpg").await;

    let resolved = resolve(&mut tx, root, "img_1.JPG", OnConflict::Replace).await;

    assert_eq!(resolved, Resolved::Replace(existing));
}

#[tokio::test]
async fn missing_parent_is_not_found() {
    let (_db, mut tx, _space, _root) = fixture().await;

    let problem = resolve_name(
        &mut tx,
        Uuid::now_v7(),
        Name::parse("a.txt", "/name").unwrap(),
        None,
        OnConflict::Fail,
        true,
    )
    .await
    .unwrap_err();

    assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn rename_resolves_a_name_whose_extension_fills_it() {
    let (_db, mut tx, space, root) = fixture().await;
    // 252 bytes: the 250-byte extension leaves no room for a stem and a suffix.
    let long = format!("a.{}", "\u{e9}".repeat(125));
    assert_eq!(long.len(), 252);
    folder(&mut tx, space, root, &long).await;

    let Resolved::Free(name) = resolve(&mut tx, root, &long, OnConflict::Rename).await else {
        panic!("expected a free name");
    };

    assert!(name.as_str().len() <= 255);
    assert!(name.as_str().ends_with(" (1)"), "{}", name.as_str());
}
