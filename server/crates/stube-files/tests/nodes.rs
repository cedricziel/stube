//! Node stat, batch stat and path (files task 7.2, design D27).

pub mod common;

use common::{
    app, begin, call, call_with, context, engine, home, household, linked_folder, member, migrated,
};
use http::{Method, StatusCode, header};
use serde_json::json;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use uuid::Uuid;

fn gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

#[tokio::test(flavor = "multi_thread")]
async fn stat_if_none_match_returns_304() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &alice, space, root, "Taxes").await;
        tx.commit().await.unwrap();
        id
    };
    let app = app(&db, ctx, alice, "test");
    let path = format!("/api/files/v1/nodes/{folder}");

    let (status, headers, body) =
        call_with(app.clone(), Method::GET, &path, "test", None, &[], None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Taxes");
    let etag = headers[header::ETAG].to_str().unwrap().to_owned();

    let (status, _, body) = call_with(
        app,
        Method::GET,
        &path,
        "test",
        None,
        &[("if-none-match", &etag)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_stat_hides_invisible_and_missing_alike() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (alice_space, alice_root) = home(&ctx, &alice).await;
    let (bob_space, bob_root) = home(&ctx, &bob).await;
    let mine = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &alice, alice_space, alice_root, "Mine").await;
        tx.commit().await.unwrap();
        id
    };
    let theirs = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &bob, bob_space, bob_root, "Theirs").await;
        tx.commit().await.unwrap();
        id
    };
    let missing = Uuid::now_v7();
    let app = app(&db, ctx, alice, "test");
    let ids = [gid(mine), gid(theirs), gid(missing)];

    let (status, body) = call(
        app,
        Method::POST,
        "/api/files/v1/nodes/stat",
        "test",
        None,
        Some(&json!({"ids": ids}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "Mine");
    // Bob's folder and the missing id are indistinguishable.
    assert_eq!(body["not_found"], json!([gid(theirs), gid(missing)]));
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_stat_over_100_is_validation_error() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let app = app(&db, context(db.db()), alice, "test");
    let ids: Vec<String> = (0..101).map(|_| gid(Uuid::now_v7())).collect();

    let (status, body) = call(
        app,
        Method::POST,
        "/api/files/v1/nodes/stat",
        "test",
        None,
        Some(&json!({"ids": ids}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:validation");
}

#[tokio::test(flavor = "multi_thread")]
async fn path_and_stat_stop_at_the_highest_visible_ancestor() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (trips, year) = {
        let mut tx = begin(db.db(), h).await;
        let trips = linked_folder(&mut tx, &alice, space, root, "Trips").await;
        let year = linked_folder(&mut tx, &alice, space, trips, "2026").await;
        tx.commit().await.unwrap();
        (trips, year)
    };
    let bob_app = app(&db, context(db.db()), bob.clone(), "test");
    // Bob sees 2026 (and, below it, the year's files), not Trips or the root.
    {
        let mut tx = begin(db.db(), h).await;
        engine()
            .write(
                &mut tx,
                &alice,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/folder", year),
                    "viewer",
                    SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let (status, body) = call(
        bob_app.clone(),
        Method::GET,
        &format!("/api/files/v1/nodes/{year}/path"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["items"],
        json!([{"id": gid(year), "kind": "folder", "name": "2026"}])
    );

    let (status, body) = call(
        bob_app,
        Method::GET,
        &format!("/api/files/v1/nodes/{year}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["parent"], serde_json::Value::Null);

    // Alice still sees the whole chain.
    let alice_app = app(&db, context(db.db()), alice, "test");
    let (status, body) = call(
        alice_app,
        Method::GET,
        &format!("/api/files/v1/nodes/{year}/path"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let names: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Home", "Trips", "2026"]);
    let _ = trips;
}
