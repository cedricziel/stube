//! Trash, restore and purge (files tasks 11.1 to 11.4, design D9).

pub mod common;

use std::sync::Arc;

use common::{
    FakeJobs, FixedSettings, Storage, account_of, app, begin, call, context, context_with_services,
    grant, home, household, linked_file, linked_folder, member, migrated, space as new_space,
};
use http::{Method, StatusCode};
use serde_json::json;
use stube_files::Files;
use stube_files::purge::PurgeRequest;
use stube_sdk::authz::ObjectRef;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::scope::TxScope;
use stube_sdk::{Module, ModuleCtx, Principal};
use uuid::Uuid;

fn file_gid(id: Uuid) -> String {
    format!("stube:files:file:{id}")
}

fn folder_gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

#[tokio::test(flavor = "multi_thread")]
async fn trashed_folder_hides_descendants() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, child) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Old").await;
        let child = linked_file(&mut tx, &alice, space, folder, "inside.txt").await;
        tx.commit().await.unwrap();
        (folder, child)
    };
    let app = app(&db, ctx, alice, "test");

    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = call(
        app.clone(),
        Method::GET,
        &format!("/api/files/v1/nodes/{child}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let (status, body) = call(
        app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], folder_gid(folder));
    assert_eq!(items[0]["name"], "Old");
}

#[tokio::test(flavor = "multi_thread")]
async fn space_root_is_not_trashable() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{root}"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:not-trashable");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_without_delete_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &bob).await;
    let (folder, file) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &bob, space, root, "Shared").await;
        let file = linked_file(&mut tx, &bob, space, folder, "theirs.txt").await;
        grant(
            &mut tx,
            &bob,
            vec![(
                ObjectRef::new("files/folder", folder),
                "viewer",
                account_of(&alice),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (folder, file)
    };
    let _ = folder;
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_listing_filters_by_view() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root, visible, hidden) = {
        let mut tx = begin(db.db(), h).await;
        let (space, root) = new_space(&mut tx).await;
        grant(
            &mut tx,
            &alice,
            vec![
                (
                    ObjectRef::new("files/folder", root),
                    "editor",
                    account_of(&alice),
                ),
                (
                    ObjectRef::new("files/folder", root),
                    "viewer",
                    account_of(&bob),
                ),
            ],
        )
        .await;
        let visible = linked_file(&mut tx, &alice, space, root, "visible.txt").await;
        let hidden = linked_file(&mut tx, &alice, space, root, "hidden.txt").await;
        tx.commit().await.unwrap();
        (space, root, visible, hidden)
    };
    let _ = root;
    let alice_app = app(&db, ctx.clone(), alice.clone(), "alice");
    for id in [visible, hidden] {
        let (status, _) = call(
            alice_app.clone(),
            Method::DELETE,
            &format!("/api/files/v1/nodes/{id}"),
            "alice",
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    // Revoke the hidden file's share of the root by removing its structural tuple; the
    // row stays trashed, but Bob can no longer view it.
    {
        use stube_sdk::authz::{SubjectRef, TupleKey};
        let mut tx = begin(db.db(), h).await;
        common::engine()
            .write(
                &mut tx,
                &alice,
                &[],
                &[TupleKey::new(
                    ObjectRef::new("files/file", hidden),
                    "parent",
                    SubjectRef::new("files/folder", root),
                )],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let bob_app = app(&db, ctx, bob, "bob");

    let (status, body) = call(
        bob_app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "bob",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["id"], file_gid(visible));
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_listing_shows_original_path_from_the_root() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (outer, inner, leaf, file) = {
        let mut tx = begin(db.db(), h).await;
        let outer = linked_folder(&mut tx, &alice, space, root, "Outer").await;
        let inner = linked_folder(&mut tx, &alice, space, outer, "Inner").await;
        let leaf = linked_folder(&mut tx, &alice, space, inner, "Leaf").await;
        let file = linked_file(&mut tx, &alice, space, leaf, "deep.txt").await;
        tx.commit().await.unwrap();
        (outer, inner, leaf, file)
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = call(
        app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["id"], file_gid(file));
    assert_eq!(items[0]["original_path"], "Home/Outer/Inner/Leaf/");
    assert_eq!(
        items[0]["original_ancestor_ids"],
        serde_json::json!([
            folder_gid(root),
            folder_gid(outer),
            folder_gid(inner),
            folder_gid(leaf),
        ])
    );
    assert_eq!(items[0]["parent"], folder_gid(leaf));
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_listing_cuts_original_path_at_invisible_folders() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root, outer, inner, file, leaf) = {
        let mut tx = begin(db.db(), h).await;
        let (space, root) = new_space(&mut tx).await;
        grant(
            &mut tx,
            &alice,
            vec![
                (
                    ObjectRef::new("files/folder", root),
                    "editor",
                    account_of(&alice),
                ),
                (
                    ObjectRef::new("files/folder", root),
                    "viewer",
                    account_of(&bob),
                ),
            ],
        )
        .await;
        let outer = linked_folder(&mut tx, &alice, space, root, "Outer").await;
        let inner = linked_folder(&mut tx, &alice, space, outer, "Inner").await;
        let leaf = linked_folder(&mut tx, &alice, space, inner, "Leaf").await;
        let file = linked_file(&mut tx, &alice, space, leaf, "deep.txt").await;
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", inner),
                "viewer",
                account_of(&bob),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (space, root, outer, inner, file, leaf)
    };
    let alice_app = app(&db, ctx.clone(), alice.clone(), "alice");
    let (status, _) = call(
        alice_app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "alice",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Remove Outer's structural parent tuple; Bob still sees Inner directly and root
    // directly, but not Outer between them.
    {
        use stube_sdk::authz::{SubjectRef, TupleKey};
        let mut tx = begin(db.db(), h).await;
        common::engine()
            .write(
                &mut tx,
                &alice,
                &[],
                &[TupleKey::new(
                    ObjectRef::new("files/folder", outer),
                    "parent",
                    SubjectRef::new("files/folder", root),
                )],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let bob_app = app(&db, ctx, bob, "bob");

    let (status, body) = call(
        bob_app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "bob",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["id"], file_gid(file));
    assert_eq!(items[0]["original_path"], "…/Inner/Leaf/");
    assert_eq!(
        items[0]["original_ancestor_ids"],
        serde_json::json!([folder_gid(inner), folder_gid(leaf)])
    );
    assert_eq!(items[0]["parent"], folder_gid(leaf));
    assert!(
        !items[0]["original_path"]
            .as_str()
            .unwrap()
            .contains("Outer"),
        "{body}"
    );
    assert!(!body.to_string().contains(&outer.to_string()), "{body}");
    assert!(!body.to_string().contains(&root.to_string()), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_listing_hides_invisible_immediate_parent() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root, outer, file) = {
        let mut tx = begin(db.db(), h).await;
        let (space, root) = new_space(&mut tx).await;
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", root),
                "editor",
                account_of(&alice),
            )],
        )
        .await;
        let outer = linked_folder(&mut tx, &alice, space, root, "Outer").await;
        let file = linked_file(&mut tx, &alice, space, outer, "secret.txt").await;
        grant(
            &mut tx,
            &alice,
            vec![
                (
                    ObjectRef::new("files/folder", root),
                    "viewer",
                    account_of(&bob),
                ),
                (
                    ObjectRef::new("files/file", file),
                    "viewer",
                    account_of(&bob),
                ),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        (space, root, outer, file)
    };
    let alice_app = app(&db, ctx.clone(), alice.clone(), "alice");
    let (status, _) = call(
        alice_app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "alice",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Disconnect Outer from the root: Bob sees the root and the file directly, not Outer.
    {
        use stube_sdk::authz::{SubjectRef, TupleKey};
        let mut tx = begin(db.db(), h).await;
        common::engine()
            .write(
                &mut tx,
                &alice,
                &[],
                &[TupleKey::new(
                    ObjectRef::new("files/folder", outer),
                    "parent",
                    SubjectRef::new("files/folder", root),
                )],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let bob_app = app(&db, ctx, bob, "bob");

    let (status, body) = call(
        bob_app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "bob",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["id"], file_gid(file));
    assert_eq!(items[0]["original_path"], "…/");
    assert_eq!(items[0]["original_ancestor_ids"], serde_json::json!([]));
    assert!(
        items[0]
            .get("parent")
            .is_none_or(serde_json::Value::is_null),
        "{body}"
    );
    assert!(!body.to_string().contains("Outer"), "{body}");
    assert!(!body.to_string().contains(&outer.to_string()), "{body}");
    assert!(!body.to_string().contains(&root.to_string()), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_listing_distinguishes_same_name_ancestor_paths() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let old_folder = {
        let mut tx = begin(db.db(), h).await;
        let old_folder = linked_folder(&mut tx, &alice, space, root, "Shared").await;
        tx.commit().await.unwrap();
        old_folder
    };
    let app = app(&db, ctx, alice.clone(), "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{old_folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (new_folder, sub, deep) = {
        let mut tx = begin(db.db(), h).await;
        let new_folder = linked_folder(&mut tx, &alice, space, root, "Shared").await;
        let sub = linked_folder(&mut tx, &alice, space, new_folder, "Inner").await;
        let deep = linked_file(&mut tx, &alice, space, sub, "deep.txt").await;
        tx.commit().await.unwrap();
        (new_folder, sub, deep)
    };
    for id in [deep, new_folder] {
        let (status, _) = call(
            app.clone(),
            Method::DELETE,
            &format!("/api/files/v1/nodes/{id}"),
            "test",
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    let (status, body) = call(
        app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{body}");
    let item = |id: Uuid| {
        items
            .iter()
            .find(|item| item["id"] == folder_gid(id) || item["id"] == file_gid(id))
            .unwrap_or_else(|| panic!("missing {id}: {body}"))
    };
    let old_item = item(old_folder);
    let new_item = item(new_folder);
    let deep_item = item(deep);
    assert_eq!(old_item["original_path"], "Home/");
    assert_eq!(new_item["original_path"], "Home/");
    assert_eq!(deep_item["original_path"], "Home/Shared/Inner/");
    for folder in [old_folder, new_folder] {
        assert_eq!(
            item(folder)["original_ancestor_ids"],
            serde_json::json!([folder_gid(root)])
        );
        assert_eq!(item(folder)["parent"], folder_gid(root));
    }
    assert_eq!(
        deep_item["original_ancestor_ids"],
        serde_json::json!([folder_gid(root), folder_gid(new_folder), folder_gid(sub),])
    );
    assert_eq!(deep_item["parent"], folder_gid(sub));
    assert!(
        !deep_item["original_ancestor_ids"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(folder_gid(old_folder))),
        "only the item's own twin ancestry is listed: {body}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_returns_to_original_folder() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, file) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Docs").await;
        let file = linked_file(&mut tx, &alice, space, folder, "report.txt").await;
        tx.commit().await.unwrap();
        (folder, file)
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{file}/restore"),
        "test",
        None,
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], file_gid(file));
    assert_eq!(body["parent"].as_str(), Some(folder_gid(folder).as_str()));
    assert_eq!(body["name"], "report.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_falls_back_to_space_root() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, file) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Gone").await;
        let file = linked_file(&mut tx, &alice, space, folder, "orphan.txt").await;
        tx.commit().await.unwrap();
        (folder, file)
    };
    let app = app(&db, ctx, alice, "test");
    for id in [file, folder] {
        let (status, _) = call(
            app.clone(),
            Method::DELETE,
            &format!("/api/files/v1/nodes/{id}"),
            "test",
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    // The original parent itself is now trashed, so the restore target is the root.
    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{file}/restore"),
        "test",
        None,
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["parent"].as_str(), Some(folder_gid(root).as_str()));
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_renames_on_conflict() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "report.pdf").await;
        tx.commit().await.unwrap();
        file
    };
    let app = app(&db, ctx, alice.clone(), "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    {
        let mut tx = begin(db.db(), h).await;
        let _replacement = linked_file(&mut tx, &alice, space, root, "report.pdf").await;
        tx.commit().await.unwrap();
    }

    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{file}/restore"),
        "test",
        None,
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "report (1).pdf");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_retry_with_same_key_restores_once() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "retry.txt").await;
        tx.commit().await.unwrap();
        file
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let path = format!("/api/files/v1/trash/{file}/restore");

    let (first_status, first) = call(
        app.clone(),
        Method::POST,
        &path,
        "test",
        Some("\"restore-1\""),
        Some("{}"),
    )
    .await;
    let (second_status, second) = call(
        app,
        Method::POST,
        &path,
        "test",
        Some("\"restore-1\""),
        Some("{}"),
    )
    .await;

    assert_eq!(first_status, StatusCode::OK, "{first}");
    assert_eq!(second_status, first_status);
    assert_eq!(second, first);
    let trashed: i64 = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes WHERE id = $1 AND trashed_at IS NOT NULL",
        )
        .bind(file)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    };
    assert_eq!(trashed, 0, "the node is restored once");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_records_one_destroyed_change() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Old").await;
        let _child = linked_file(&mut tx, &alice, space, folder, "inside.txt").await;
        tx.commit().await.unwrap();
        folder
    };
    let state = {
        let mut tx = begin(db.db(), h).await;
        stube_files::changes::state_of_node(&ctx, &mut tx, &alice, folder)
            .await
            .unwrap()
    };
    let app = app(&db, ctx.clone(), alice.clone(), "test");
    let (status, _) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let mut tx = begin(db.db(), h).await;
    let changes = stube_files::changes::changes_in(&ctx, &mut tx, &alice, space, &state, 500)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let folder_global = stube_sdk::GlobalId::from_parts("files", "folder", folder).unwrap();
    assert_eq!(changes.destroyed, vec![folder_global]);
    assert_eq!(changes.created, Vec::<stube_sdk::GlobalId>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_across_spaces_for_a_folder_is_refused() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, other_root) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Cross").await;
        let _child = linked_file(&mut tx, &alice, space, folder, "inside.txt").await;
        let (_other_space, other_root) = new_space(&mut tx).await;
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", other_root),
                "editor",
                account_of(&alice),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (folder, other_root)
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{folder}/restore"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(other_root))),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:cross-space-move");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_across_spaces_for_a_file_moves_space() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (file, other_root, other_space) = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "cross.txt").await;
        let (other_space, other_root) = new_space(&mut tx).await;
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", other_root),
                "editor",
                account_of(&alice),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (file, other_root, other_space)
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{file}/restore"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(other_root))),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let restored_space: Uuid = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar("SELECT space_id FROM m_files.nodes WHERE id = $1")
            .bind(file)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    };
    assert_eq!(restored_space, other_space);
}

#[tokio::test(flavor = "multi_thread")]
async fn permanent_delete_revokes_share_links() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Linked").await;
        tx.commit().await.unwrap();
        folder
    };
    let app = app(&db, ctx, alice.clone(), "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let link = Uuid::now_v7();
    {
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
               token_hash, expires_at, created_by) \
             VALUES ($1, $2, 'files/folder', $3, 'viewer', $4, now() + interval '1 day', $5)",
        )
        .bind(link)
        .bind(h)
        .bind(folder)
        .bind([7u8; 32].to_vec())
        .bind(alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    {
        let mut tx = begin(db.db(), h).await;
        sqlx::query(
            "INSERT INTO m_files.link_uploads (household_id, link_id, id, folder_id, \
               idempotency_key, content_hash) \
             VALUES (core.current_household(), $1, $2, $3, 'key', $4)",
        )
        .bind(link.to_string())
        .bind(Uuid::now_v7())
        .bind(folder)
        .bind([7u8; 32].to_vec())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/trash/{folder}"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (rows, revoked): (i64, i64) = {
        let mut tx = begin(db.db(), h).await;
        let rows = sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE id = $1")
            .bind(folder)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let revoked = sqlx::query_scalar(
            "SELECT count(*) FROM core.share_links WHERE id = $1 AND revoked_at IS NOT NULL",
        )
        .bind(link)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let remembered: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.link_uploads")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(remembered, 0, "what the link delivered is forgotten too");
        tx.commit().await.unwrap();
        (rows, revoked)
    };
    assert_eq!(rows, 0, "the folder row is gone");
    assert_eq!(revoked, 1, "its share link was revoked");
}

#[tokio::test(flavor = "multi_thread")]
async fn permanent_delete_without_delete_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &bob).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &bob, space, root, "Shared").await;
        let file = linked_file(&mut tx, &bob, space, folder, "theirs.txt").await;
        grant(
            &mut tx,
            &bob,
            vec![(
                ObjectRef::new("files/folder", folder),
                "viewer",
                account_of(&alice),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        file
    };
    let bob_app = app(&db, ctx.clone(), bob, "bob");
    let (status, _) = call(
        bob_app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "bob",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let alice_app = app(&db, ctx, alice, "alice");

    let (status, body) = call(
        alice_app,
        Method::DELETE,
        &format!("/api/files/v1/trash/{file}"),
        "alice",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_trash_of_20000_nodes_returns_202_and_hides_items() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let jobs = Arc::new(FakeJobs::default());
    let ctx = context_with_services(
        db.db(),
        Arc::new(common::FakeBlobs::default()),
        serde_json::Value::Null,
        Arc::new(FixedSettings::default()),
        jobs.clone(),
    );
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Big").await;
        let ids: Vec<Uuid> = (0..19_999).map(|_| Uuid::now_v7()).collect();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
               name_key, origin, blob_hash, size) \
             SELECT core.current_household(), u, 'file', $1, $2, 'f' || u, 'f' || u, 'managed', \
               $3, 1 FROM unnest($4::uuid[]) AS u",
        )
        .bind(space)
        .bind(folder)
        .bind([0_u8; 32].to_vec())
        .bind(&ids)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        folder
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = call(
        app.clone(),
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 1, "{body}");

    let (status, body) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert!(
        body["job"]
            .as_str()
            .is_some_and(|job| job.starts_with("stube:core:job:"))
    );

    let (status, body) = call(
        app,
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 0, "{body}");
    let purging: bool = {
        let mut tx = begin(db.db(), h).await;
        let purging = sqlx::query_scalar("SELECT purging FROM m_files.nodes WHERE id = $1")
            .bind(folder)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        purging
    };
    assert!(purging, "the accepted root is marked purging");
    // Trashing the folder also enqueued its subtree events (D10); this assertion is
    // about the purge.
    let enqueued: Vec<_> = jobs
        .enqueued()
        .into_iter()
        .filter(|request| request.kind == stube_files::purge::PURGE_KIND)
        .collect();
    assert_eq!(enqueued.len(), 1);
    assert_eq!(enqueued[0].payload, "{}");
}

#[tokio::test(flavor = "multi_thread")]
async fn permanent_delete_of_a_live_node_is_not_found() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "live.txt").await;
        tx.commit().await.unwrap();
        file
    };
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/trash/{file}"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_after_permanent_delete_is_not_found() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, earlier) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Big").await;
        let earlier = linked_file(&mut tx, &alice, space, folder, "earlier.txt").await;
        let ids: Vec<Uuid> = (0..600).map(|_| Uuid::now_v7()).collect();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
               name_key, origin, blob_hash, size) \
             SELECT core.current_household(), u, 'file', $1, $2, 'f' || u, 'f' || u, 'managed', \
               $3, 1 FROM unnest($4::uuid[]) AS u",
        )
        .bind(space)
        .bind(folder)
        .bind([0_u8; 32].to_vec())
        .bind(&ids)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (folder, earlier)
    };
    let app = app(&db, ctx, alice, "test");
    // An explicitly trashed child is accepted with the parent and hidden with it.
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{earlier}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/trash/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let (status, body) = call(
        app.clone(),
        Method::GET,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["items"].as_array().unwrap().len(),
        0,
        "the accepted child is hidden with its parent: {body}"
    );

    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{folder}/restore"),
        "test",
        None,
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_trash_without_delete_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, _root) = {
        let mut tx = begin(db.db(), h).await;
        let (space, root) = new_space(&mut tx).await;
        grant(
            &mut tx,
            &bob,
            vec![
                (
                    ObjectRef::new("files/folder", root),
                    "editor",
                    account_of(&bob),
                ),
                (
                    ObjectRef::new("files/folder", root),
                    "viewer",
                    account_of(&alice),
                ),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        (space, root)
    };
    let app = app(&db, ctx, alice, "alice");

    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/spaces/{space}/trash"),
        "alice",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_trash_retry_returns_same_job() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "old.txt").await;
        tx.commit().await.unwrap();
        file
    };
    let app = app(&db, ctx, alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let path = format!("/api/files/v1/spaces/{space}/trash");

    let (first_status, first) = call(
        app.clone(),
        Method::DELETE,
        &path,
        "test",
        Some("\"empty-1\""),
        None,
    )
    .await;
    let (second_status, second) = call(
        app,
        Method::DELETE,
        &path,
        "test",
        Some("\"empty-1\""),
        None,
    )
    .await;

    assert_eq!(first_status, StatusCode::ACCEPTED, "{first}");
    assert_eq!(second_status, first_status);
    assert_eq!(second, first);
}

#[tokio::test(flavor = "multi_thread")]
async fn trashing_a_folder_with_a_mount_is_not_trashable() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, mount_folder) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Attached").await;
        let mount_folder = common::folder(&mut tx, space, folder, "Music").await;
        sqlx::query(
            "INSERT INTO m_files.mounts (household_id, id, config_id, folder_id, state, \
               created_by) VALUES (core.current_household(), $1, 'music', $2, 'ready', $3)",
        )
        .bind(Uuid::now_v7())
        .bind(mount_folder)
        .bind(alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (folder, mount_folder)
    };
    let _ = mount_folder;
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:not-trashable");
}

#[tokio::test(flavor = "multi_thread")]
async fn purge_job_resumes_after_crash() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let storage = Storage::unlimited(db.db());
    let ctx = context_with_services(
        db.db(),
        storage.handle(),
        serde_json::Value::Null,
        Arc::new(FixedSettings::default()),
        Arc::new(FakeJobs::default()),
    );
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Big").await;
        let ids: Vec<Uuid> = (0..1_200).map(|_| Uuid::now_v7()).collect();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
               name_key, origin, blob_hash, size) \
             SELECT core.current_household(), u, 'file', $1, $2, 'f' || u, 'f' || u, 'managed', \
               $3, 1 FROM unnest($4::uuid[]) AS u",
        )
        .bind(space)
        .bind(folder)
        .bind([0_u8; 32].to_vec())
        .bind(&ids)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        folder
    };
    let app = app(&db, ctx.clone(), alice, "test");
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = call(
        app,
        Method::DELETE,
        &format!("/api/files/v1/trash/{folder}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let scope = TxScope::for_job(h, stube_files::purge::PURGE_KIND);
    let request = PurgeRequest { root: Some(folder) };

    let done = stube_files::purge::purge_step(&ctx, &scope, &request)
        .await
        .unwrap();
    let after_crash: i64 = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE parent_id = $1")
            .bind(folder)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    };
    assert!(!done, "one batch cannot finish 1200 nodes");
    assert!(
        after_crash > 0 && after_crash < 1_200,
        "{after_crash} nodes left"
    );
    for _ in 0..10 {
        if stube_files::purge::purge_step(&ctx, &scope, &request)
            .await
            .unwrap()
        {
            break;
        }
    }
    let left: i64 = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE id = $1 OR parent_id = $1")
            .bind(folder)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    };
    assert_eq!(left, 0, "the resumed job deleted the whole subtree");
}

#[tokio::test(flavor = "multi_thread")]
async fn item_older_than_retention_is_purged() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let storage = Storage::unlimited(db.db());
    let jobs = Arc::new(FakeJobs::default());
    // Seven days, not the 30-day default: a hard-coded cutoff would keep the old item.
    let ctx = context_with_services(
        db.db(),
        storage.handle(),
        serde_json::Value::Null,
        Arc::new(FixedSettings {
            household: serde_json::json!({"trash_retention_days": 7}),
        }),
        jobs.clone(),
    );
    let (space, root) = home(&ctx, &alice).await;
    let (old, fresh) = {
        let mut tx = begin(db.db(), h).await;
        let old = linked_file(&mut tx, &alice, space, root, "old.txt").await;
        let fresh = linked_file(&mut tx, &alice, space, root, "fresh.txt").await;
        tx.commit().await.unwrap();
        (old, fresh)
    };
    let app = app(&db, ctx.clone(), alice, "test");
    for id in [old, fresh] {
        let (status, _) = call(
            app.clone(),
            Method::DELETE,
            &format!("/api/files/v1/nodes/{id}"),
            "test",
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    {
        let mut tx = begin(db.db(), h).await;
        sqlx::query(
            "UPDATE m_files.nodes SET trashed_at = now() - interval '8 days' WHERE id = $1",
        )
        .bind(old)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let scope = TxScope::for_job(h, stube_files::purge::RETENTION_KIND);

    stube_files::purge::expire(&ctx, &scope).await.unwrap();
    assert!(
        jobs.enqueued()
            .iter()
            .any(|request| request.kind == stube_files::purge::PURGE_KIND),
        "the retention run enqueues a purge"
    );
    let request = PurgeRequest::default();
    for _ in 0..5 {
        if stube_files::purge::purge_step(&ctx, &scope, &request)
            .await
            .unwrap()
        {
            break;
        }
    }
    let (gone, kept): (i64, i64) = {
        let mut tx = begin(db.db(), h).await;
        let gone = sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE id = $1")
            .bind(old)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let kept = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes WHERE id = $1 AND trashed_at IS NOT NULL",
        )
        .bind(fresh)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (gone, kept)
    };
    assert_eq!(gone, 0, "the item past the seven-day retention is purged");
    assert_eq!(kept, 1, "the item inside it stays in the trash");
}

struct RestoreTargetCall<'a> {
    principal: &'a Principal,
    scope: TxScope,
}

impl ToolCallCtx for RestoreTargetCall<'_> {
    fn principal(&self) -> &Principal {
        self.principal
    }

    fn scope(&self) -> &TxScope {
        &self.scope
    }

    fn progress(&self, _done: f64, _total: Option<f64>, _message: Option<&str>) {}

    fn is_cancelled(&self) -> bool {
        false
    }
}

#[expect(clippy::unwrap_used, reason = "test helper setup fails the test")]
async fn restore_target(files: &Files, principal: &Principal, args: serde_json::Value) -> String {
    let call = RestoreTargetCall {
        principal,
        scope: TxScope::from_principal(principal).unwrap(),
    };
    files
        .call_target(&call, "restore", &args)
        .await
        .unwrap_or_default()
}

#[expect(clippy::unwrap_used, reason = "test helper setup fails the test")]
fn restore_files(ctx: &ModuleCtx) -> Files {
    let files = Files::default();
    files.worker_context_ready(ctx.clone()).unwrap();
    files
}

#[expect(clippy::unwrap_used, reason = "test helper setup fails the test")]
async fn share_object(
    db: &stube_db::Db,
    household: stube_sdk::HouseholdId,
    owner: &Principal,
    account: &Principal,
    object: ObjectRef,
) {
    let mut tx = begin(db, household).await;
    grant(
        &mut tx,
        owner,
        vec![(object, "editor", account_of(account))],
    )
    .await;
    tx.commit().await.unwrap();
}

async fn trash_node(app: &axum::Router, id: Uuid) {
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{id}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_approval_names_visible_item_and_destination() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (_, target, report, gone, orphan) = {
        let mut tx = begin(db.db(), h).await;
        let docs = linked_folder(&mut tx, &alice, space, root, "Docs").await;
        let target = linked_folder(&mut tx, &alice, space, root, "Target").await;
        let report = linked_file(&mut tx, &alice, space, docs, "report.txt").await;
        let gone = linked_folder(&mut tx, &alice, space, root, "Gone").await;
        let orphan = linked_file(&mut tx, &alice, space, gone, "orphan.txt").await;
        tx.commit().await.unwrap();
        (docs, target, report, gone, orphan)
    };
    let app = app(&db, ctx.clone(), alice.clone(), "test");
    for id in [report, orphan, gone] {
        trash_node(&app, id).await;
    }
    let files = restore_files(&ctx);

    let fallback = restore_target(
        &files,
        &alice,
        json!({"id": format!("stube:files:file:{report}")}),
    )
    .await;
    assert!(
        fallback.contains("report.txt")
            && fallback.contains("into Docs")
            && fallback.contains("Home main folder")
            && fallback.contains("gone before you confirm")
            && fallback.contains("Anyone who can view the destination folder can see this item.")
            && !fallback.contains(';'),
        "{fallback}"
    );

    let explicit = restore_target(
        &files,
        &alice,
        json!({
            "id": format!("stube:files:file:{report}"),
            "parent": format!("stube:files:folder:{target}")
        }),
    )
    .await;
    assert_eq!(
        explicit,
        "report.txt into Target. Anyone who can view the destination folder can see this item."
    );

    let root_fallback = restore_target(
        &files,
        &alice,
        json!({"id": format!("stube:files:file:{orphan}")}),
    )
    .await;
    assert!(
        root_fallback.contains("orphan.txt")
            && root_fallback.contains("into Home (main folder).")
            && root_fallback
                .contains("Anyone who can view the destination folder can see this item.")
            && !root_fallback.contains(';'),
        "{root_fallback}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_approval_hides_invisible_names() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (_, target, report, secret) = {
        let mut tx = begin(db.db(), h).await;
        let docs = linked_folder(&mut tx, &alice, space, root, "Docs").await;
        let target = linked_folder(&mut tx, &alice, space, root, "Drop").await;
        let report = linked_file(&mut tx, &alice, space, docs, "report.txt").await;
        let secret = linked_file(&mut tx, &alice, space, docs, "secret.txt").await;
        tx.commit().await.unwrap();
        (docs, target, report, secret)
    };
    let app = app(&db, ctx.clone(), alice.clone(), "test");
    trash_node(&app, report).await;
    trash_node(&app, secret).await;
    let files = restore_files(&ctx);
    let hidden_without = restore_target(
        &files,
        &bob,
        json!({"id": format!("stube:files:file:{report}")}),
    )
    .await;
    let hidden_with = restore_target(
        &files,
        &bob,
        json!({
            "id": format!("stube:files:file:{report}"),
            "parent": format!("stube:files:folder:{target}")
        }),
    )
    .await;
    assert_eq!(hidden_without, "A trashed item");
    assert_eq!(hidden_with, hidden_without);

    // A directly shared item shows its own name, but never a hidden destination name.
    share_object(
        db.db(),
        h,
        &alice,
        &bob,
        ObjectRef::new("files/file", report),
    )
    .await;
    let item_visible = restore_target(
        &files,
        &bob,
        json!({
            "id": format!("stube:files:file:{report}"),
            "parent": format!("stube:files:folder:{target}")
        }),
    )
    .await;
    assert!(item_visible.contains("report.txt"), "{item_visible}");
    assert!(!item_visible.contains("Drop"), "{item_visible}");
    assert!(item_visible.contains("into a folder."), "{item_visible}");
    assert!(!item_visible.contains(';'), "{item_visible}");

    // Even a shared destination is not resolved when the item itself is hidden.
    share_object(
        db.db(),
        h,
        &alice,
        &bob,
        ObjectRef::new("files/folder", target),
    )
    .await;
    let still_hidden = restore_target(
        &files,
        &bob,
        json!({
            "id": format!("stube:files:file:{secret}"),
            "parent": format!("stube:files:folder:{target}")
        }),
    )
    .await;
    assert_eq!(still_hidden, "A trashed item");

    let unknown_without = restore_target(
        &files,
        &bob,
        json!({"id": format!("stube:files:file:{}", Uuid::now_v7())}),
    )
    .await;
    let unknown_with = restore_target(
        &files,
        &bob,
        json!({
            "id": format!("stube:files:file:{}", Uuid::now_v7()),
            "parent": format!("stube:files:folder:{target}")
        }),
    )
    .await;
    assert_eq!(unknown_without, "A trashed item");
    assert_eq!(unknown_with, unknown_without);
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_approval_bounds_long_unicode_names() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let long_dest = "é".repeat(115);
    let long_item = format!("{}.txt", "é".repeat(115));
    let (dest, item) = {
        let mut tx = begin(db.db(), h).await;
        let dest = linked_folder(&mut tx, &alice, space, root, &long_dest).await;
        let item = linked_file(&mut tx, &alice, space, dest, &long_item).await;
        tx.commit().await.unwrap();
        (dest, item)
    };
    let app = app(&db, ctx.clone(), alice.clone(), "test");
    trash_node(&app, item).await;
    let files = restore_files(&ctx);
    let target = restore_target(
        &files,
        &alice,
        json!({
            "id": format!("stube:files:file:{item}"),
            "parent": format!("stube:files:folder:{dest}")
        }),
    )
    .await;
    let item_prefix = format!("{}…", "é".repeat(27));
    let dest_prefix = format!("{}…", "é".repeat(60));
    assert!(target.chars().count() <= 240, "{target}");
    assert!(!target.contains(';'), "{target}");
    assert!(target.starts_with(&item_prefix), "{target}");
    assert!(target.contains(&dest_prefix), "{target}");

    let implicit = restore_target(
        &files,
        &alice,
        json!({"id": format!("stube:files:file:{item}")}),
    )
    .await;
    assert!(implicit.chars().count() <= 240, "{implicit}");
    assert!(!implicit.contains(';'), "{implicit}");
    assert!(implicit.starts_with(&item_prefix), "{implicit}");
    assert!(implicit.contains(&dest_prefix), "{implicit}");
    assert!(implicit.contains("Home main folder"), "{implicit}");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_approval_explicit_hidden_ancestor_is_invariant() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (outer, inner, nested, docs, report) = {
        let mut tx = begin(db.db(), h).await;
        let outer = linked_folder(&mut tx, &alice, space, root, "Outer").await;
        let inner = linked_folder(&mut tx, &alice, space, outer, "Inner").await;
        let nested = linked_file(&mut tx, &alice, space, inner, "nested.txt").await;
        let docs = linked_folder(&mut tx, &alice, space, root, "Docs").await;
        let report = linked_file(&mut tx, &alice, space, docs, "report.txt").await;
        tx.commit().await.unwrap();
        (outer, inner, nested, docs, report)
    };
    share_object(
        db.db(),
        h,
        &alice,
        &bob,
        ObjectRef::new("files/folder", inner),
    )
    .await;
    let app = app(&db, ctx.clone(), alice.clone(), "test");
    trash_node(&app, nested).await;
    trash_node(&app, report).await;
    trash_node(&app, docs).await;
    let files = restore_files(&ctx);

    let explicit = json!({
        "id": format!("stube:files:file:{nested}"),
        "parent": format!("stube:files:folder:{inner}")
    });
    let explicit_before = restore_target(&files, &bob, explicit.clone()).await;
    assert_eq!(
        explicit_before,
        "nested.txt into Inner. Anyone who can view the destination folder can see this item."
    );
    trash_node(&app, outer).await;
    let explicit_after = restore_target(&files, &bob, explicit).await;
    assert_eq!(explicit_before, explicit_after);

    let trashed_target = restore_target(
        &files,
        &alice,
        json!({
            "id": format!("stube:files:file:{report}"),
            "parent": format!("stube:files:folder:{docs}")
        }),
    )
    .await;
    assert_eq!(
        trashed_target,
        "report.txt into a folder. Anyone who can view the destination folder can see this item."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_approval_shared_space_fallback_keeps_long_name() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let space_name = "Shared space name longer than twelve";
    let (space, root, old, report) = {
        let mut tx = begin(db.db(), h).await;
        let space = Uuid::now_v7();
        let root = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_files.spaces (household_id, id, kind, name, name_key, root_id) \
             VALUES (core.current_household(), $1, 'shared', $2, $3, $4)",
        )
        .bind(space)
        .bind(space_name)
        .bind(stube_files::names::name_key(space_name))
        .bind(root)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
             VALUES (core.current_household(), $1, 'folder', $2, $3, $4, 'managed')",
        )
        .bind(root)
        .bind(space)
        .bind(space_name)
        .bind(stube_files::names::name_key(space_name))
        .execute(tx.conn())
        .await
        .unwrap();
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", root),
                "editor",
                account_of(&alice),
            )],
        )
        .await;
        let old = linked_folder(&mut tx, &alice, space, root, "Old").await;
        let report = linked_file(&mut tx, &alice, space, old, "report.txt").await;
        tx.commit().await.unwrap();
        (space, root, old, report)
    };
    let _ = (space, root);
    let app = app(&db, ctx.clone(), alice.clone(), "test");
    trash_node(&app, report).await;
    trash_node(&app, old).await;
    let files = restore_files(&ctx);
    let target = restore_target(
        &files,
        &alice,
        json!({"id": format!("stube:files:file:{report}")}),
    )
    .await;
    assert_eq!(
        target,
        format!(
            "report.txt into {space_name} (main folder). Anyone who can view the destination folder can see this item."
        )
    );
}
