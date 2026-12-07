//! Folder listing (files task 7.1, design D5 and D27): ordering, sealed cursors and the
//! visibility filter.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{
    app, begin, call, context, engine, household, linked_file, linked_folder, member, migrated,
};
use http::{Method, StatusCode};
use stube_files::folders::{self, ChildrenQuery, Order, Sort};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::{PageRequest, Principal};
use uuid::Uuid;

/// The caller's home root, creating the home on first use.
async fn home(ctx: &stube_sdk::ModuleCtx, principal: &Principal) -> (Uuid, Uuid) {
    let spaces = stube_files::spaces::list(ctx, principal).await.unwrap();
    let home = spaces
        .into_iter()
        .find(|s| s.kind == stube_files::spaces::SpaceKind::Home)
        .unwrap();
    (
        home.id,
        Uuid::parse_str(home.root.rsplit(':').next().unwrap()).unwrap(),
    )
}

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
