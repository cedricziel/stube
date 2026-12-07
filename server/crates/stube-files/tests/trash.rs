//! Trash, restore and purge (files tasks 11.1 and 11.2, design D9).

pub mod common;

use common::{
    account_of, app, begin, call, context, grant, home, household, linked_file, linked_folder,
    member, migrated, space as new_space,
};
use http::{Method, StatusCode};
use stube_sdk::authz::ObjectRef;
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
