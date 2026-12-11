//! Rename and move (files tasks 10.1 and 10.2, design D5, D6 and D27).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{
    account_of, app, begin, call, call_with, context, grant, home, household, linked_file,
    linked_folder, member, migrated, space as new_space,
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
async fn concurrent_move_and_trash_observe_a_consistent_parent() {
    let db = migrated().await;
    let h = household(db.db(), "Home").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    let origin = linked_folder(&mut tx, &alice, space, root, "Origin").await;
    let target = linked_folder(&mut tx, &alice, space, root, "Target").await;
    let file = linked_file(&mut tx, &alice, space, origin, "draft").await;
    tx.commit().await.unwrap();

    let app = app(&db, ctx, alice, "test");
    let path = format!("/api/files/v1/nodes/{file}");
    let body = serde_json::json!({"parent": folder_gid(target)}).to_string();
    let ((moved, _), (trashed, _)) = tokio::join!(
        call(app.clone(), Method::PATCH, &path, "test", None, Some(&body)),
        call(app, Method::DELETE, &path, "test", None, None),
    );
    let mut tx = begin(db.db(), h).await;
    let (parent, trash_parent): (Option<Uuid>, Option<Uuid>) =
        sqlx::query_as("SELECT parent_id, trash_parent_id FROM m_files.nodes WHERE id = $1")
            .bind(file)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    if trashed == StatusCode::PRECONDITION_FAILED {
        assert_eq!(moved, StatusCode::OK);
        assert_eq!((parent, trash_parent), (Some(target), None));
    } else {
        assert_eq!(trashed, StatusCode::NO_CONTENT);
        assert!(
            matches!(moved, StatusCode::OK | StatusCode::NOT_FOUND),
            "{moved}"
        );
        assert_eq!(
            trash_parent,
            Some(if moved == StatusCode::OK {
                target
            } else {
                origin
            })
        );
    }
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
    let count: i64 = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE id = ANY($1)")
            .bind(vec![moving, child, grandchild])
            .fetch_one(tx.conn())
            .await
            .unwrap()
    };
    assert_eq!(
        count, 3,
        "the moved folder and both descendants still exist"
    );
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

#[tokio::test(flavor = "multi_thread")]
async fn root_rename_is_not_found_for_a_member_who_cannot_see_it() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, alice_root) = home(&ctx, &alice).await;
    let _ = home(&ctx, &bob).await;
    let app = app(&db, ctx, bob, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{alice_root}"),
        "test",
        None,
        Some(r#"{"name":"Mine now"}"#),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn root_rename_is_forbidden_for_the_owner() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{root}"),
        "test",
        None,
        Some(r#"{"name":"Mine now"}"#),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_without_edit_on_the_parent_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &bob).await;
    let file = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &bob, space, root, "Theirs").await;
        let file = linked_file(&mut tx, &bob, space, folder, "theirs.txt").await;
        grant(
            &mut tx,
            &bob,
            vec![
                (
                    ObjectRef::new("files/folder", folder),
                    "viewer",
                    account_of(&alice),
                ),
                (
                    ObjectRef::new("files/file", file),
                    "editor",
                    account_of(&alice),
                ),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        file
    };
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        Some(r#"{"name":"mine.txt"}"#),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn consecutive_moves_keep_one_parent_tuple() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (file, b, c) = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "moving.txt").await;
        let b = linked_folder(&mut tx, &alice, space, root, "B").await;
        let c = linked_folder(&mut tx, &alice, space, root, "C").await;
        tx.commit().await.unwrap();
        (file, b, c)
    };
    let app = app(&db, ctx, alice.clone(), "test");
    let path = format!("/api/files/v1/nodes/{file}");

    for target in [b, c] {
        let (status, body) = call(
            app.clone(),
            Method::PATCH,
            &path,
            "test",
            None,
            Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(target))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    let tuples: Vec<Uuid> = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar(
            "SELECT subject_id FROM core.authz_tuples \
             WHERE object_type = 'files/file' AND object_id = $1 AND relation = 'parent'",
        )
        .bind(file)
        .fetch_all(tx.conn())
        .await
        .unwrap()
    };
    assert_eq!(tuples, [c], "only the live parent tuple remains");
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_conflict_keeps_the_file_extension() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (a, b) = {
        let mut tx = begin(db.db(), h).await;
        let a = linked_file(&mut tx, &alice, space, root, "A.pdf").await;
        let b = linked_file(&mut tx, &alice, space, root, "B.pdf").await;
        tx.commit().await.unwrap();
        (a, b)
    };
    let _ = b;
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{a}"),
        "test",
        None,
        Some(r#"{"name":"B.pdf","on_conflict":"rename"}"#),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "B (1).pdf");
}

#[tokio::test(flavor = "multi_thread")]
async fn cross_space_folder_move_is_refused() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, other_root, other_space) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Cross").await;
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
        (folder, other_root, other_space)
    };
    let _ = other_space;
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{folder}"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(other_root))),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:cross-space-move");
}

#[tokio::test(flavor = "multi_thread")]
async fn cross_space_file_move_changes_space() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (file, other_root) = {
        let mut tx = begin(db.db(), h).await;
        let file = linked_file(&mut tx, &alice, space, root, "cross.txt").await;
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
        (file, other_root)
    };
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{file}"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(other_root))),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let space_id: Uuid = {
        let mut tx = begin(db.db(), h).await;
        sqlx::query_scalar("SELECT space_id FROM m_files.nodes WHERE id = $1")
            .bind(file)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    };
    assert_ne!(space_id, space);
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_disjoint_moves_cannot_close_a_cycle() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    // root holds A and C; C holds B. A -> B and C -> A would close A -> B -> C -> A.
    let (a, b, c) = {
        let mut tx = begin(db.db(), h).await;
        let a = linked_folder(&mut tx, &alice, space, root, "A").await;
        let c = linked_folder(&mut tx, &alice, space, root, "C").await;
        let b = linked_folder(&mut tx, &alice, space, c, "B").await;
        tx.commit().await.unwrap();
        (a, b, c)
    };
    let app = app(&db, ctx, alice, "test");
    let first = {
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
    let second = async move {
        call(
            app,
            Method::PATCH,
            &format!("/api/files/v1/nodes/{c}"),
            "test",
            None,
            Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(a))),
        )
        .await
    };

    let ((first, first_body), (second, second_body)) = tokio::join!(first, second);
    let successes = [first, second].iter().filter(|s| s.is_success()).count();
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
async fn move_past_the_depth_limit_is_refused() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (leaf, moving) = {
        let mut tx = begin(db.db(), h).await;
        // A chain of 31 folders puts `leaf` at depth 31; a two-level move below it
        // would reach depth 33.
        let mut parent = root;
        for n in 0..31 {
            parent = linked_folder(&mut tx, &alice, space, parent, &format!("d{n}")).await;
        }
        let leaf = parent;
        let moving = linked_folder(&mut tx, &alice, space, root, "Moving").await;
        let _child = linked_folder(&mut tx, &alice, space, moving, "Child").await;
        tx.commit().await.unwrap();
        (leaf, moving)
    };
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{moving}"),
        "test",
        None,
        Some(&format!(r#"{{"parent":"{}"}}"#, folder_gid(leaf))),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:too-deep");
}
