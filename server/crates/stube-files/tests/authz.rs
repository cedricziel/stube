//! The Files authorization types (files task 6.1, design D6) evaluated by the core's
//! engine.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{begin, engine, household, member, migrated};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{HouseholdId, Principal};
use uuid::Uuid;

fn folder(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/folder", id)
}

fn account(p: &Principal) -> SubjectRef {
    SubjectRef::new("core/account", p.account_id().unwrap().uuid())
}

fn household_edit(h: HouseholdId) -> SubjectRef {
    SubjectRef::new("core/household", h.uuid()).with_relation("edit")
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

/// `parent` tuples for a chain `root → folder → file`; returns `(root, folder, file)`.
fn chain() -> (Uuid, Uuid, Uuid, Vec<(ObjectRef, &'static str, SubjectRef)>) {
    let (root, sub, file) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let tuples = vec![
        (folder(sub), "parent", SubjectRef::new("files/folder", root)),
        (
            ObjectRef::new("files/file", file),
            "parent",
            SubjectRef::new("files/folder", sub),
        ),
    ];
    (root, sub, file, tuples)
}

async fn can(tx: &mut HouseholdTx, p: &Principal, permission: &str, object: &ObjectRef) -> bool {
    engine().check(tx, p, permission, object).await.unwrap()
}

#[tokio::test]
async fn viewer_share_on_folder_grants_view_on_descendants() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "member").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let (root, sub, file, mut tuples) = chain();
    tuples.push((folder(root), "owner", account(&alice)));
    tuples.push((folder(sub), "viewer", account(&bob)));
    write(&mut tx, &alice, tuples).await;
    let file = ObjectRef::new("files/file", file);

    assert!(can(&mut tx, &bob, "view", &file).await);
    assert!(can(&mut tx, &bob, "view", &folder(sub)).await);
    assert!(!can(&mut tx, &bob, "view", &folder(root)).await);
    assert!(!can(&mut tx, &bob, "edit", &file).await);
    assert!(!can(&mut tx, &bob, "share", &file).await);
    assert!(can(&mut tx, &alice, "share", &file).await);
    assert!(can(&mut tx, &alice, "delete", &file).await);
}

#[tokio::test]
async fn editor_in_shared_space_cannot_share() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let admin = member(test_db.db(), h, "admin").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let (root, sub, file, mut tuples) = chain();
    tuples.push((folder(root), "editor", household_edit(h)));
    write(&mut tx, &admin, tuples).await;
    let file = ObjectRef::new("files/file", file);

    assert!(can(&mut tx, &bob, "edit", &file).await);
    assert!(can(&mut tx, &bob, "delete", &folder(sub)).await);
    assert!(!can(&mut tx, &bob, "share", &file).await);
    assert!(!can(&mut tx, &bob, "share", &folder(sub)).await);
}

#[tokio::test]
async fn household_admin_can_share_in_shared_space() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let admin = member(test_db.db(), h, "admin").await;
    let guest = member(test_db.db(), h, "guest").await;
    let mut tx = begin(test_db.db(), h).await;
    let (root, sub, file, mut tuples) = chain();
    tuples.push((folder(root), "editor", household_edit(h)));
    write(&mut tx, &admin, tuples).await;
    let file = ObjectRef::new("files/file", file);

    assert!(can(&mut tx, &admin, "share", &file).await);
    assert!(can(&mut tx, &admin, "share", &folder(sub)).await);
    // A guest holds neither `household#edit` nor `manage`.
    assert!(!can(&mut tx, &guest, "view", &file).await);
}

#[tokio::test]
async fn inherited_view_covers_the_deepest_allowed_folder() {
    let test_db = migrated().await;
    let h = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "member").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let root = Uuid::now_v7();
    write(
        &mut tx,
        &alice,
        vec![(folder(root), "owner", account(&alice))],
    )
    .await;
    write(
        &mut tx,
        &alice,
        vec![(folder(root), "viewer", account(&bob))],
    )
    .await;

    let mut parent = root;
    let mut deepest = root;
    for _ in 1..=stube_files::tree::MAX_DEPTH {
        deepest = Uuid::now_v7();
        write(
            &mut tx,
            &alice,
            vec![(
                folder(deepest),
                "parent",
                SubjectRef::new("files/folder", parent),
            )],
        )
        .await;
        parent = deepest;
    }
    // The deepest folder the tree allows still inherits the root's share...
    assert!(can(&mut tx, &bob, "view", &folder(deepest)).await);

    // ...and one level deeper does not, which is why the tree stops here.
    let beyond = Uuid::now_v7();
    write(
        &mut tx,
        &alice,
        vec![(
            folder(beyond),
            "parent",
            SubjectRef::new("files/folder", deepest),
        )],
    )
    .await;
    assert!(!can(&mut tx, &bob, "view", &folder(beyond)).await);
}
