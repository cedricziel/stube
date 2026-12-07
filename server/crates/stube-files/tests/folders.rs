//! Folder listing (files task 7.1, design D5 and D27): ordering, sealed cursors and the
//! visibility filter.

pub mod common;

use common::{
    app, begin, call, context, engine, home, household, linked_file, linked_folder, member,
    migrated,
};
use http::{Method, StatusCode};
use serde_json::json;
use stube_files::folders::{self, ChildrenQuery, Order, Sort};
use stube_sdk::PageRequest;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use uuid::Uuid;

fn query(cursor: Option<String>, limit: u32) -> ChildrenQuery {
    ChildrenQuery {
        page: PageRequest {
            cursor,
            limit: Some(limit),
        },
        sort: Sort::Name,
        order: Order::Asc,
    }
}

#[tokio::test]
async fn paging_120_children_returns_each_once() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        for n in 0..120 {
            linked_folder(&mut tx, &alice, space, root, &format!("f{n:03}")).await;
        }
        tx.commit().await.unwrap();
    }

    let mut seen: Vec<String> = Vec::new();
    let mut cursor = None;
    for _ in 0..3 {
        let page = folders::children(&ctx, &alice, root, query(cursor, 50))
            .await
            .unwrap();
        assert!(page.items.len() <= 50);
        seen.extend(page.items.iter().map(|item| item.id.clone()));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }

    assert_eq!(seen.len(), 120);
    let unique: std::collections::HashSet<&String> = seen.iter().collect();
    assert_eq!(unique.len(), 120);
    // All folders, so the name order alone decides: `f000` first, `f119` last.
    let first = folders::children(&ctx, &alice, root, query(None, 1))
        .await
        .unwrap();
    assert_eq!(first.items[0].name, "f000");
    let last = folders::children(
        &ctx,
        &alice,
        root,
        ChildrenQuery {
            page: PageRequest {
                cursor: None,
                limit: Some(1),
            },
            sort: Sort::Name,
            order: Order::Desc,
        },
    )
    .await
    .unwrap();
    assert_eq!(last.items[0].name, "f119");
}

#[tokio::test]
async fn folders_come_before_files_and_the_sort_applies_within_them() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        linked_folder(&mut tx, &alice, space, root, "z folder").await;
        linked_file(&mut tx, &alice, space, root, "a file").await;
        tx.commit().await.unwrap();
    }

    let page = folders::children(&ctx, &alice, root, query(None, 50))
        .await
        .unwrap();

    let kinds: Vec<&str> = page.items.iter().map(|item| item.kind).collect();
    assert_eq!(kinds, ["folder", "file"]);
    assert_eq!(page.items[0].name, "z folder");
}

#[tokio::test]
async fn cursor_of_other_caller_is_validation_error() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        for n in 0..3 {
            linked_folder(&mut tx, &alice, space, root, &format!("f{n}")).await;
        }
        tx.commit().await.unwrap();
    }

    // Bob may view the folder, so the cursor is the only thing that can refuse him.
    let mut tx = begin(db.db(), h).await;
    engine()
        .write(
            &mut tx,
            &alice,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", root),
                "viewer",
                SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let page = folders::children(&ctx, &alice, root, query(None, 1))
        .await
        .unwrap();
    let cursor = page.next_cursor.unwrap();

    let error = folders::children(&ctx, &bob, root, query(Some(cursor), 1))
        .await
        .unwrap_err();

    assert_eq!(error.type_uri(), "urn:stube:problem:validation");
}

#[tokio::test]
async fn listing_file_is_not_a_folder() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file_id = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_file(&mut tx, &alice, space, root, "a.txt").await;
        tx.commit().await.unwrap();
        id
    };

    let error = folders::children(&ctx, &alice, file_id, query(None, 10))
        .await
        .unwrap_err();

    assert_eq!(error.type_uri(), "urn:stube:problem:files:not-a-folder");
}

#[tokio::test]
async fn listing_invisible_folder_is_not_found() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let private = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &alice, space, root, "Private").await;
        tx.commit().await.unwrap();
        id
    };

    let error = folders::children(&ctx, &bob, private, query(None, 10))
        .await
        .unwrap_err();
    assert_eq!(error.type_uri(), "urn:stube:problem:not-found");

    // The owner still sees it.
    let page = folders::children(&ctx, &alice, private, query(None, 10))
        .await
        .unwrap();
    assert_eq!(page.items.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn children_route_is_mounted() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        linked_folder(&mut tx, &alice, space, root, "Taxes").await;
        tx.commit().await.unwrap();
    }
    let app = app(&db, ctx, alice, "test");

    let (status, body) = call(
        app,
        Method::GET,
        &format!("/api/files/v1/folders/{root}/children?limit=10"),
        "test",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["name"], "Taxes");
    assert_eq!(body["items"][0]["kind"], "folder");
    assert!(
        body["items"][0]["id"]
            .as_str()
            .unwrap()
            .starts_with("stube:files:folder:")
    );
}

fn gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

#[tokio::test(flavor = "multi_thread")]
async fn ensure_reuses_existing_folders() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, alice, "test");
    let (status, photos) = call(
        app.clone(),
        Method::POST,
        "/api/files/v1/folders",
        "test",
        Some("\"photos\""),
        Some(&json!({"parent": gid(root), "name": "Photos"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{photos}");
    let photos_id = photos["id"].as_str().unwrap().to_owned();
    let body = json!({"space": "home", "path": "Photos/Pixel 9", "ensure": true}).to_string();

    let (status, first) = call(
        app.clone(),
        Method::POST,
        "/api/files/v1/folders",
        "test",
        None,
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["name"], "Pixel 9");
    assert_eq!(first["parent"], photos_id);

    let (status, second) = call(
        app,
        Method::POST,
        "/api/files/v1/folders",
        "test",
        None,
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["id"], first["id"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn viewer_cannot_create_folder() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        engine()
            .write(
                &mut tx,
                &alice,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/folder", root),
                    "viewer",
                    SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let app = app(&db, ctx, bob, "test");

    let (status, problem) = call(
        app,
        Method::POST,
        "/api/files/v1/folders",
        "test",
        None,
        Some(&json!({"parent": gid(root), "name": "Nope"}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn create_folder_retry_returns_stored_response() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, alice, "test");
    let body = json!({"parent": gid(root), "name": "Taxes"}).to_string();

    let (status, first) = call(
        app.clone(),
        Method::POST,
        "/api/files/v1/folders",
        "test",
        Some("\"taxes\""),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, second) = call(
        app,
        Method::POST,
        "/api/files/v1/folders",
        "test",
        Some("\"taxes\""),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second, first);

    let mut tx = begin(db.db(), h).await;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_files.nodes WHERE parent_id = $1 AND name = 'Taxes'",
    )
    .bind(root)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn create_folder_key_reuse_with_other_body_is_422() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_space, root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, alice, "test");
    let first = json!({"parent": gid(root), "name": "One"}).to_string();
    let other = json!({"parent": gid(root), "name": "Two"}).to_string();

    let (status, _) = call(
        app.clone(),
        Method::POST,
        "/api/files/v1/folders",
        "test",
        Some("\"reuse\""),
        Some(&first),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, problem) = call(
        app,
        Method::POST,
        "/api/files/v1/folders",
        "test",
        Some("\"reuse\""),
        Some(&other),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:idempotency-key-reused");
}

#[tokio::test(flavor = "multi_thread")]
async fn create_folder_below_a_file_is_not_a_folder() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let file_id = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_file(&mut tx, &alice, space, root, "a.txt").await;
        tx.commit().await.unwrap();
        id
    };
    let app = app(&db, ctx, alice, "test");

    let (status, problem) = call(
        app,
        Method::POST,
        "/api/files/v1/folders",
        "test",
        None,
        Some(&json!({"parent": format!("stube:files:file:{file_id}"), "name": "Nope"}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:files:not-a-folder");
}

#[tokio::test(flavor = "multi_thread")]
async fn ensure_does_not_reveal_an_invisible_space_with_a_bad_path() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (alice_space, _root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, bob, "test");

    // Alice's space exists, but Bob cannot see it: a malformed path must still be 404,
    // exactly as for a space id that does not exist.
    let (status, problem) = call(
        app.clone(),
        Method::POST,
        "/api/files/v1/folders",
        "test",
        None,
        Some(&json!({"space": alice_space, "path": "..", "ensure": true}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");

    let (status, problem) = call(
        app,
        Method::POST,
        "/api/files/v1/folders",
        "test",
        None,
        Some(&json!({"space": Uuid::now_v7(), "path": "..", "ensure": true}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
}
