//! Folder listing (files task 7.1, design D5 and D27): ordering, sealed cursors and the
//! visibility filter.

pub mod common;

use std::collections::HashMap;

use common::{
    account_of, app, begin, call, context, engine, grant, home, household, linked_file,
    linked_folder, member, migrated,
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
        name: None,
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
            name: None,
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

/// What a listed folder says it holds, by name: `(without a leading dot, with one)`, the
/// second absent once the first is at the cap.
#[expect(clippy::unwrap_used, reason = "a fixture fails the test by panicking")]
async fn counts(
    ctx: &stube_sdk::ctx::ModuleCtx,
    principal: &stube_sdk::Principal,
    folder: Uuid,
) -> std::collections::BTreeMap<String, Option<(u32, Option<u32>)>> {
    folders::children(ctx, principal, folder, query(None, 200))
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.name, item.child_count.map(|c| (c.shown, c.hidden))))
        .collect()
}

#[tokio::test]
async fn a_folder_says_how_much_is_in_it_without_the_trash() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        let full = linked_folder(&mut tx, &alice, space, root, "full").await;
        linked_folder(&mut tx, &alice, space, root, "empty").await;
        linked_file(&mut tx, &alice, space, root, "note.txt").await;
        let sub = linked_folder(&mut tx, &alice, space, full, "sub").await;
        linked_file(&mut tx, &alice, space, full, "a.txt").await;
        linked_file(&mut tx, &alice, space, full, ".DS_Store").await;
        // What is below a child folder is not in this one.
        linked_file(&mut tx, &alice, space, sub, "deeper.txt").await;
        let gone = linked_file(&mut tx, &alice, space, full, "gone.txt").await;
        sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
            .bind(gone)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let said = counts(&ctx, &alice, root).await;

    assert_eq!(said["full"], Some((2, Some(1))));
    assert_eq!(said["empty"], Some((0, Some(0))));
    assert_eq!(said["note.txt"], None);
}

#[tokio::test]
async fn a_count_stops_at_a_thousand_and_then_leaves_hidden_names_uncounted() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        for (name, shown, hidden) in [("over", 1005, 3), ("at", 1000, 3), ("under", 999, 5)] {
            let folder = linked_folder(&mut tx, &alice, space, root, name).await;
            sqlx::query(
                "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
                 name_key, origin) \
                 SELECT core.current_household(), gen_random_uuid(), 'folder', $1, $2, \
                        p.prefix || i, p.prefix || i, 'managed' \
                 FROM (VALUES ('n', $3::int), ('.h', $4::int)) p(prefix, many), \
                      generate_series(1, p.many) i",
            )
            .bind(space)
            .bind(folder)
            .bind(shown)
            .bind(hidden)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    let said = counts(&ctx, &alice, root).await;

    assert_eq!(said["over"], Some((1000, None)));
    assert_eq!(said["at"], Some((1000, None)));
    assert_eq!(said["under"], Some((999, Some(5))));
}

#[tokio::test]
async fn someone_who_may_see_only_a_subfolder_learns_nothing_about_its_parent() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (parent, shared) = {
        let mut tx = begin(db.db(), h).await;
        let parent = linked_folder(&mut tx, &alice, space, root, "parent").await;
        let shared = linked_folder(&mut tx, &alice, space, parent, "shared").await;
        linked_folder(&mut tx, &alice, space, parent, "private").await;
        let inner = linked_folder(&mut tx, &alice, space, shared, "inner").await;
        linked_file(&mut tx, &alice, space, inner, "a.txt").await;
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
        (parent, shared)
    };

    let denied = folders::children(&ctx, &bob, parent, query(None, 200))
        .await
        .unwrap_err();
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let said = counts(&ctx, &bob, shared).await;
    assert_eq!(
        said.into_iter().collect::<Vec<_>>(),
        [("inner".to_owned(), Some((1, Some(0))))]
    );
}

#[tokio::test]
async fn an_empty_mounted_folder_gives_no_number() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    {
        let mut tx = begin(db.db(), h).await;
        for name in ["unread", "read"] {
            let folder = linked_folder(&mut tx, &alice, space, root, name).await;
            sqlx::query(
                "UPDATE m_files.nodes SET origin = 'external', mount_id = $2, ext_path = name \
                 WHERE id = $1",
            )
            .bind(folder)
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap();
            if name == "read" {
                linked_file(&mut tx, &alice, space, folder, "a.txt").await;
            }
        }
        tx.commit().await.unwrap();
    }

    let said = counts(&ctx, &alice, root).await;

    assert_eq!(said["unread"], None);
    assert_eq!(said["read"], Some((1, Some(0))));
}

#[tokio::test]
async fn a_name_finds_the_one_child_that_has_it() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    let below = linked_folder(&mut tx, &alice, space, root, "Paperwork").await;
    linked_file(&mut tx, &alice, space, root, "Paperwork 2.pdf").await;
    linked_file(&mut tx, &alice, space, below, "Letter.pdf").await;
    tx.commit().await.unwrap();
    let named = async |name: &str| {
        let query = ChildrenQuery {
            name: Some(name.to_owned()),
            ..query(None, 50)
        };
        let page = folders::children(&ctx, &alice, root, query).await.unwrap();
        assert_eq!(page.next_cursor, None);
        page.items
            .into_iter()
            .map(|item| item.name)
            .collect::<Vec<_>>()
    };

    assert_eq!(named("Paperwork").await, ["Paperwork"]);
    // As names are compared when one is taken: whatever the case.
    assert_eq!(named("PAPERWORK").await, ["Paperwork"]);
    assert_eq!(named("Paper").await, [""; 0]);
    assert_eq!(named("Letter.pdf").await, [""; 0], "in another folder");
}

#[tokio::test]
async fn names_are_listed_as_people_count_across_pages() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let counted = [
        ".hidden",
        "2024-9-1",
        "2024-10-01",
        "Ärger",
        "IMG_1",
        "img_0002",
        "Scan 2",
        "scan 10",
        "Scan 100",
        "zebra",
    ];
    let mut tx = begin(db.db(), h).await;
    let mut ids = HashMap::new();
    for name in counted.iter().rev() {
        ids.insert(*name, linked_file(&mut tx, &alice, space, root, name).await);
    }
    tx.commit().await.unwrap();

    for order in [Order::Asc, Order::Desc] {
        let mut seen = Vec::new();
        let mut cursor = None;
        loop {
            let query = ChildrenQuery {
                order,
                ..query(cursor, 3)
            };
            let page = folders::children(&ctx, &alice, root, query).await.unwrap();
            seen.extend(page.items.into_iter().map(|item| item.name));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        if order == Order::Desc {
            seen.reverse();
        }
        assert_eq!(seen, counted);
    }

    let app = app(&db, ctx, alice, "alice");
    let (_, rows) = placed(&app, "alice", root, &[ids["scan 10"]], "").await;
    let before = format!("stube:files:file:{}", ids["Scan 2"]);
    assert_eq!(rows, [("scan 10".to_owned(), Some(before))]);
}

/// The answer of the placed route for `ids` in `folder`: each name with the ID before it, or
/// "unknown" where the answer leaves it out.
async fn placed(
    app: &axum::Router,
    token: &str,
    folder: Uuid,
    ids: &[Uuid],
    order: &str,
) -> (StatusCode, Vec<(String, Option<String>)>) {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let path = format!(
        "/api/files/v1/folders/{folder}/children/placed?ids={}&{order}",
        ids.join(",")
    );
    let (status, body) = call(app.clone(), Method::GET, &path, token, None, None).await;
    let rows = body["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    (
                        item["name"].as_str().unwrap_or_default().to_owned(),
                        item.get("previous")
                            .map_or(Some("unknown"), serde_json::Value::as_str)
                            .map(str::to_owned),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (status, rows)
}

#[tokio::test]
async fn a_changed_child_says_what_comes_before_it() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (theirs, their_root) = home(&ctx, &bob).await;
    let mut tx = begin(db.db(), h).await;
    let folder = linked_folder(&mut tx, &alice, space, root, "z folder").await;
    let a = linked_file(&mut tx, &alice, space, root, "a").await;
    let b = linked_file(&mut tx, &alice, space, root, "b").await;
    let c = linked_file(&mut tx, &alice, space, root, "c").await;
    let below = linked_file(&mut tx, &alice, space, folder, "below").await;
    let foreign = linked_file(&mut tx, &bob, theirs, their_root, "foreign").await;
    tx.commit().await.unwrap();
    let app = common::app_with_tokens(&db, ctx, &[("alice", alice), ("bob", bob)]);
    let file = |id: Uuid| Some(format!("stube:files:file:{id}"));
    let row = |name: &str, before: Option<String>| (name.to_owned(), before);

    // In the order of the list, whatever order was asked in. What is elsewhere, what the
    // caller may not see and what does not exist are all left out alike.
    let asked = [c, b, folder, below, foreign, Uuid::now_v7()];
    let (status, rows) = placed(&app, "alice", root, &asked, "sort=name&order=asc").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        rows,
        [row("z folder", None), row("b", file(a)), row("c", file(b))]
    );

    let (_, rows) = placed(&app, "alice", root, &[c, a], "sort=name&order=desc").await;
    assert_eq!(
        rows,
        [
            row("c", Some(format!("stube:files:folder:{folder}"))),
            row("a", file(b))
        ]
    );

    // A folder the caller may not see answers like one that does not exist.
    let (status, _) = placed(&app, "bob", root, &[a], "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = placed(&app, "alice", a, &[b], "").await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_place_after_a_child_the_caller_may_not_view_is_not_told() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    let a = linked_file(&mut tx, &alice, space, root, "a").await;
    // Without its link to the folder nobody may view it.
    let hidden = common::file(&mut tx, space, root, "b").await;
    let c = linked_file(&mut tx, &alice, space, root, "c").await;
    tx.commit().await.unwrap();
    let app = app(&db, ctx, alice, "alice");

    let (status, rows) = placed(&app, "alice", root, &[a, hidden, c], "").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        rows,
        [
            ("a".to_owned(), None),
            ("c".to_owned(), Some("unknown".to_owned()))
        ]
    );
}

#[tokio::test]
async fn a_hidden_name_is_answered_like_one_that_is_not_there() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    linked_file(&mut tx, &alice, space, root, "Seen.md").await;
    // Without its link to the folder nobody may view it.
    common::file(&mut tx, space, root, "Hidden.md").await;
    tx.commit().await.unwrap();
    let app = app(&db, ctx, alice, "alice");
    let ask = async |name: &str| {
        let path = format!("/api/files/v1/folders/{root}/children?name={name}");
        let (status, mut body) = call(app.clone(), Method::GET, &path, "alice", None, None).await;
        // The state is sealed anew for every answer, so no two are equal.
        let state = body.as_object_mut().and_then(|body| body.remove("state"));
        (status, body, state.is_some_and(|state| state.is_string()))
    };

    let (status, seen, _) = ask("Seen.md").await;
    assert_eq!(
        (status, &seen["items"][0]["name"]),
        (StatusCode::OK, &json!("Seen.md"))
    );
    let missing = ask("Missing.md").await;
    assert_eq!(
        missing,
        (
            StatusCode::OK,
            json!({ "items": [], "next_cursor": null }),
            true
        )
    );
    assert_eq!(ask("Hidden.md").await, missing);
}

#[tokio::test]
async fn a_placed_request_takes_at_most_a_hundred_ids() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (_, root) = home(&ctx, &alice).await;
    let app = app(&db, ctx, alice, "alice");
    let ids: Vec<Uuid> = (0..101).map(|_| Uuid::now_v7()).collect();

    assert_eq!(
        placed(&app, "alice", root, &ids[..100], "").await.0,
        StatusCode::OK
    );
    for query in [
        ids.iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(","),
        "not-an-id".to_owned(),
        String::new(),
    ] {
        let path = format!("/api/files/v1/folders/{root}/children/placed?ids={query}");
        let (status, _) = call(app.clone(), Method::GET, &path, "alice", None, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}

/// Prints how long the first and a late page of a long folder take for each sort. Run it with
/// `LONG_FOLDER=20000 cargo test -p stube-files --test folders long_folder_timings -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "prints measurements, asserts nothing"]
#[expect(clippy::print_stdout, reason = "the measurements are the result")]
async fn long_folder_timings() {
    let rows: i32 = std::env::var("LONG_FOLDER").map_or(20_000, |n| n.parse().unwrap());
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    linked_file(&mut tx, &alice, space, root, "first").await;
    for sql in [
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
           origin, blob_hash, size, media_type, modified_at) \
         SELECT core.current_household(), gen_random_uuid(), 'file', $1, $2, n, n, 'managed', \
           decode(repeat('00', 32), 'hex'), (random() * 1e7)::bigint, 'image/jpeg', \
           now() - random() * interval '3000 days' \
         FROM (SELECT 'img_' || lpad(i::text, 6, '0') || '.jpg' AS n \
               FROM generate_series(1, $3) i ORDER BY random()) s",
        "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, relation, \
           subject_type, subject_id) \
         SELECT gen_random_uuid(), core.current_household(), 'files/file', id, 'parent', \
           'files/folder', $2 FROM m_files.nodes \
         WHERE parent_id = $2 AND name <> 'first' AND space_id = $1 AND $3 > 0",
    ] {
        sqlx::query(sql)
            .bind(space)
            .bind(root)
            .bind(rows)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    sqlx::query("ANALYZE m_files.nodes")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for sort in [Sort::Name, Sort::Modified, Sort::Size] {
        let order = Order::Asc;
        let read = |ctx: stube_sdk::ModuleCtx, cursor: Option<String>| {
            let alice = &alice;
            async move {
                let page = PageRequest {
                    cursor,
                    limit: Some(200),
                };
                let started = std::time::Instant::now();
                let page = folders::children(
                    &ctx,
                    alice,
                    root,
                    ChildrenQuery {
                        page,
                        sort,
                        order,
                        name: None,
                    },
                )
                .await
                .unwrap();
                (started.elapsed().as_millis(), page.next_cursor)
            }
        };
        let (cold, _) = read(context(db.db()), None).await;
        let (warm, mut cursor) = read(ctx.clone(), None).await;
        for _ in 0..rows / 200 - 2 {
            cursor = read(ctx.clone(), cursor).await.1;
        }
        let (late_cold, _) = read(context(db.db()), cursor.clone()).await;
        let mut late = Vec::new();
        for _ in 0..5 {
            late.push(read(ctx.clone(), cursor.clone()).await.0);
        }
        println!(
            "{rows} {sort:?}: first {cold} ms ({warm} with rights known), late {late_cold} ms ({late:?} with rights known)"
        );
    }
}
