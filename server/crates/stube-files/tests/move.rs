//! Rename and move (files tasks 10.1 and 10.2, design D5, D6 and D27).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{
    account_of, app, begin, call, call_with, context, grant, home, household, linked_file,
    linked_folder, member, migrated,
};
use http::{Method, StatusCode, header};
use stube_sdk::authz::ObjectRef;
use uuid::Uuid;

fn folder_gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

/// The current `ETag` of node `id` through the app.
async fn etag(app: axum::Router, id: Uuid) -> String {
    let path = format!("/api/files/v1/nodes/{id}");
    let (status, headers, body) = call_with(app, Method::GET, &path, "test", None, &[], None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    headers[header::ETAG].to_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_bumps_version() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_file(&mut tx, &alice, space, root, "draft.txt").await;
        tx.commit().await.unwrap();
        id
    };
    let app = app(&db, ctx, alice, "test");
    let before = etag(app.clone(), file).await;
    let path = format!("/api/files/v1/nodes/{file}");

    let (status, _, body) = call_with(
        app.clone(),
        Method::PATCH,
        &path,
        "test",
        None,
        &[("if-match", &before)],
        Some(r#"{"name":"final.txt"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "final.txt");
    let after: i64 = body["version"].as_i64().unwrap();
    assert!(after > 1, "the version rose: {body}");
    // The stale tag of the old version is refused.
    let (status, _, body) = call_with(
        app,
        Method::PATCH,
        &path,
        "test",
        None,
        &[("if-match", &before)],
        Some(r#"{"name":"again.txt"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn move_into_descendant_is_cycle() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (outer, inner) = {
        let mut tx = begin(db.db(), h).await;
        let outer = linked_folder(&mut tx, &alice, space, root, "Outer").await;
        let inner = linked_folder(&mut tx, &alice, space, outer, "Inner").await;
        tx.commit().await.unwrap();
        (outer, inner)
    };
    let app = app(&db, ctx, alice, "test");
    let path = format!("/api/files/v1/nodes/{outer}");

    let (status, body) = call(
        app,
        Method::PATCH,
        &path,
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(inner))),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:cycle");
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_opposite_moves_one_wins() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (a, b) = {
        let mut tx = begin(db.db(), h).await;
        let a = linked_folder(&mut tx, &alice, space, root, "A").await;
        let b = linked_folder(&mut tx, &alice, space, root, "B").await;
        tx.commit().await.unwrap();
        (a, b)
    };
    let app = app(&db, ctx, alice, "test");
    let move_a = {
        let app = app.clone();
        async move {
            call(
                app,
                Method::PATCH,
                &format!("/api/files/v1/nodes/{a}"),
                "test",
                None,
                Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(b))),
            )
            .await
        }
    };
    let move_b = async move {
        call(
            app,
            Method::PATCH,
            &format!("/api/files/v1/nodes/{b}"),
            "test",
            None,
            Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(a))),
        )
        .await
    };

    let ((first, first_body), (second, second_body)) = tokio::join!(move_a, move_b);
    let statuses = [first, second];
    let successes = statuses.iter().filter(|s| s.is_success()).count();
    assert_eq!(successes, 1, "{first_body} / {second_body}");
    let failed = if first.is_success() {
        (second, second_body)
    } else {
        (first, first_body)
    };
    assert_eq!(failed.0, StatusCode::CONFLICT);
    assert_eq!(failed.1["type"], "urn:stube:problem:files:cycle");
}

#[tokio::test(flavor = "multi_thread")]
async fn move_of_folder_does_not_touch_descendant_rows() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (moving, target, child, grandchild) = {
        let mut tx = begin(db.db(), h).await;
        let moving = linked_folder(&mut tx, &alice, space, root, "Moving").await;
        let target = linked_folder(&mut tx, &alice, space, root, "Target").await;
        let child = linked_folder(&mut tx, &alice, space, moving, "Child").await;
        let grandchild = linked_file(&mut tx, &alice, space, child, "deep.txt").await;
        tx.commit().await.unwrap();
        (moving, target, child, grandchild)
    };
    let versions = {
        let mut tx = begin(db.db(), h).await;
        let rows: Vec<(Uuid, i64, Option<Uuid>)> = sqlx::query_as(
            "SELECT id, version, parent_id FROM m_files.nodes \
             WHERE id = ANY($1) ORDER BY id",
        )
        .bind(vec![moving, child, grandchild])
        .fetch_all(tx.conn())
        .await
        .unwrap();
        rows
    };
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{moving}"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(target))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let after: Vec<(Uuid, i64, Option<Uuid>)> = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_as(
            "SELECT id, version, parent_id FROM m_files.nodes WHERE id = ANY($1) ORDER BY id",
        )
        .bind(vec![moving, child, grandchild])
        .fetch_all(tx.conn())
        .await
        .unwrap()
    };
    for (before, now) in versions.iter().zip(&after) {
        assert_eq!(before.0, now.0);
        if before.0 == moving {
            assert_eq!(now.2, Some(target));
            assert!(now.1 > before.1, "the moved folder's version rose");
        } else {
            assert_eq!(before.1, now.1, "a descendant row is untouched");
            assert_eq!(before.2, now.2, "a descendant keeps its parent");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn move_into_view_only_folder_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (alice_space, alice_root) = home(&ctx, &alice).await;
    let (bob_space, bob_root) = home(&ctx, &bob).await;
    let (mine, theirs) = {
        let mut tx = begin(db.db(), h).await;
        let mine = linked_file(&mut tx, &alice, alice_space, alice_root, "mine.txt").await;
        let theirs = linked_folder(&mut tx, &bob, bob_space, bob_root, "Theirs").await;
        grant(
            &mut tx,
            &bob,
            vec![(
                ObjectRef::new("files/folder", theirs),
                "viewer",
                account_of(&alice),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (mine, theirs)
    };
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{mine}"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(theirs))),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn move_out_of_shared_folder_revokes_sharee_view() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (_shared, private, child) = {
        let mut tx = begin(db.db(), h).await;
        let shared = linked_folder(&mut tx, &alice, space, root, "Shared").await;
        let private = linked_folder(&mut tx, &alice, space, root, "Private").await;
        let child = linked_file(&mut tx, &alice, space, shared, "inside.txt").await;
        grant(
            &mut tx,
            &alice,
            vec![(
                ObjectRef::new("files/folder", shared),
                "viewer",
                account_of(&bob),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        (shared, private, child)
    };
    let alice_app = app(&db, ctx.clone(), alice, "alice");
    let bob_app = app(&db, ctx, bob, "bob");
    let child_path = format!("/api/files/v1/nodes/{child}");
    let (status, _, body) = call_with(
        bob_app.clone(),
        Method::GET,
        &child_path,
        "bob",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(
        alice_app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{child}"),
        "alice",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(private))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, _, body) =
        call_with(bob_app, Method::GET, &child_path, "bob", None, &[], None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn move_retry_with_same_key_moves_once() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (file, target) = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "retry.txt").await;
        let target = linked_folder(&mut tx, &alice, space, root, "Target").await;
        tx.commit().await.unwrap();
        (file, target)
    };
    let app = app(&db, ctx, alice.clone(), "test");
    let path = format!("/api/files/v1/nodes/{file}");
    let body = format!(r#"{{"parent":"{}"}}"#, folder_gid(target));

    let (first_status, first) = call(
        app.clone(),
        Method::PATCH,
        &path,
        "test",
        Some("\"move-1\""),
        Some(&body),
    )
    .await;
    let (second_status, second) = call(
        app,
        Method::PATCH,
        &path,
        "test",
        Some("\"move-1\""),
        Some(&body),
    )
    .await;

    assert_eq!(first_status, StatusCode::OK, "{first}");
    assert_eq!(second_status, first_status);
    assert_eq!(second, first);

    let parents: i64 = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples \
             WHERE object_type = 'files/file' AND object_id = $1 AND relation = 'parent'",
        )
        .bind(file)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    };
    assert_eq!(parents, 1, "the file has exactly one parent tuple");
}
