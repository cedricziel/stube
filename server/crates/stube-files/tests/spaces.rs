//! Spaces (files tasks 6.2 and 6.3, design D3): home creation on first use, the listing,
//! and the shared spaces a household administrator manages.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{app, begin, call, context, folder, household, member, migrated};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_files::spaces::{self, Audience, NewSpace, RenameSpace, Space, SpaceKind, SpaceRole};
use stube_sdk::GlobalId;
use stube_sdk::{HouseholdId, IdempotencyMode, Jti, ModuleCtx, Principal, Scopes};
use uuid::Uuid;

/// `{"name": ..., "audience": ..., "role": ...}`.
fn new_space(name: &str, audience: Audience, role: SpaceRole) -> NewSpace {
    NewSpace {
        name: name.to_owned(),
        audience,
        role,
    }
}

async fn list(ctx: &ModuleCtx, principal: &Principal) -> Vec<Space> {
    spaces::list(ctx, principal).await.unwrap()
}

fn names(spaces: &[Space]) -> Vec<&str> {
    spaces.iter().map(|s| s.name.as_str()).collect()
}

/// `(id, kind)` of every space row of `household`.
async fn space_rows(db: &TestDb, household: HouseholdId) -> Vec<(Uuid, String)> {
    let mut tx = begin(db.db(), household).await;
    sqlx::query_as("SELECT id, kind FROM m_files.spaces ORDER BY kind, id")
        .fetch_all(tx.conn())
        .await
        .unwrap()
}

#[tokio::test]
async fn first_listing_creates_home_once_under_concurrency() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());

    let (first, second) = tokio::join!(spaces::list(&ctx, &alice), spaces::list(&ctx, &alice));
    let (first, second) = (first.unwrap(), second.unwrap());

    for spaces in [&first, &second] {
        assert_eq!(spaces.len(), 1);
        assert_eq!(spaces[0].kind, SpaceKind::Home);
        assert_eq!(spaces[0].name, "Home");
    }
    // Both requests saw the same home, and the database holds exactly one.
    assert_eq!(first, second);
    let rows = space_rows(&db, h).await;
    assert_eq!(rows.len(), 1, "{rows:?}");

    // A later call reuses it.
    assert_eq!(list(&ctx, &alice).await, first);
}

#[tokio::test]
async fn link_principal_gets_no_home() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let ctx = context(db.db());
    let link = Principal::mint_link(
        GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
        h,
        Jti::new("link"),
        Scopes::default(),
    );

    assert_eq!(list(&ctx, &link).await, []);
    assert_eq!(space_rows(&db, h).await, []);
}

#[tokio::test]
async fn guest_sees_only_everyone_spaces() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let guest = member(db.db(), h, "guest").await;
    let ctx = context(db.db());
    spaces::create(
        &ctx,
        &admin,
        new_space("Family", Audience::Members, SpaceRole::Editor),
    )
    .await
    .unwrap();
    spaces::create(
        &ctx,
        &admin,
        new_space("Public", Audience::Everyone, SpaceRole::Viewer),
    )
    .await
    .unwrap();

    let guest_spaces = list(&ctx, &guest).await;
    let seen = names(&guest_spaces);
    assert!(seen.contains(&"Home"), "{seen:?}");
    assert!(seen.contains(&"Public"), "{seen:?}");
    assert!(!seen.contains(&"Family"), "{seen:?}");

    let admin_spaces = list(&ctx, &admin).await;
    let seen = names(&admin_spaces);
    for name in ["Home", "Family", "Public"] {
        assert!(seen.contains(&name), "{seen:?}");
    }
}

#[tokio::test]
async fn member_cannot_create_shared_space() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());

    let error = spaces::create(
        &ctx,
        &bob,
        new_space("Family", Audience::Members, SpaceRole::Editor),
    )
    .await
    .unwrap_err();

    assert_eq!(error.type_uri(), "urn:stube:problem:forbidden");
    assert_eq!(space_rows(&db, h).await, []);
}

#[tokio::test]
async fn duplicate_space_name_conflicts() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    spaces::create(
        &ctx,
        &admin,
        new_space("Family", Audience::Members, SpaceRole::Editor),
    )
    .await
    .unwrap();

    let error = spaces::create(
        &ctx,
        &admin,
        new_space("family", Audience::Members, SpaceRole::Editor),
    )
    .await
    .unwrap_err();

    assert_eq!(error.type_uri(), "urn:stube:problem:files:name-conflict");
    assert_eq!(space_rows(&db, h).await.len(), 1);
}

#[tokio::test]
async fn deleting_non_empty_space_conflicts() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let family = spaces::create(
        &ctx,
        &admin,
        new_space("Family", Audience::Members, SpaceRole::Editor),
    )
    .await
    .unwrap();
    let mut tx = begin(db.db(), h).await;
    let child = folder(&mut tx, family.id, family.root, "Taxes").await;
    tx.commit().await.unwrap();

    let error = spaces::delete_space(&ctx, &admin, family.id)
        .await
        .unwrap_err();
    assert_eq!(error.type_uri(), "urn:stube:problem:files:space-not-empty");

    let mut tx = begin(db.db(), h).await;
    sqlx::query("DELETE FROM m_files.nodes WHERE id = $1")
        .bind(child)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    spaces::delete_space(&ctx, &admin, family.id).await.unwrap();
    assert_eq!(space_rows(&db, h).await, []);
}

#[tokio::test]
async fn rename_changes_the_name_and_rejects_a_taken_one() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let family = spaces::create(
        &ctx,
        &admin,
        new_space("Family", Audience::Members, SpaceRole::Editor),
    )
    .await
    .unwrap();
    spaces::create(
        &ctx,
        &admin,
        new_space("Archive", Audience::Everyone, SpaceRole::Viewer),
    )
    .await
    .unwrap();

    let renamed = spaces::rename(
        &ctx,
        &admin,
        family.id,
        RenameSpace {
            name: "House".to_owned(),
        },
    )
    .await
    .unwrap();
    assert_eq!(renamed.name, "House");

    let error = spaces::rename(
        &ctx,
        &admin,
        family.id,
        RenameSpace {
            name: "archive".to_owned(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.type_uri(), "urn:stube:problem:files:name-conflict");

    // A home space has no editable name.
    let home = list(&ctx, &admin)
        .await
        .into_iter()
        .find(|s| s.kind == SpaceKind::Home)
        .unwrap();
    let error = spaces::rename(
        &ctx,
        &admin,
        home.id,
        RenameSpace {
            name: "X".to_owned(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.type_uri(), "urn:stube:problem:not-found");
}

/// `POST /spaces` through the gateway: a retried key replays the stored 201 and the
/// household holds one space.
#[tokio::test(flavor = "multi_thread")]
async fn space_creation_retry_with_same_key_creates_one() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let app = app(&db, context(db.db()), admin, "test");
    let body = r#"{"name":"Family","audience":"members","role":"editor"}"#;
    let path = "/api/files/v1/spaces";

    let (status, first) = call(
        app.clone(),
        Method::POST,
        path,
        "test",
        Some("\"space-1\""),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, second) = call(
        app.clone(),
        Method::POST,
        path,
        "test",
        Some("\"space-1\""),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second, first);

    let mut tx = begin(db.db(), h).await;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_files.spaces WHERE kind = 'shared'")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(count, 1);

    // The same body without a key is a real second request and conflicts.
    let (status, problem) = call(app, Method::POST, path, "test", None, Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["type"], "urn:stube:problem:files:name-conflict");
}

/// `GET /spaces` through the gateway creates the caller's home on first use.
#[tokio::test(flavor = "multi_thread")]
async fn list_route_creates_the_home_and_a_member_cannot_post() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let member_principal = member(db.db(), h, "member").await;
    let app = app(&db, context(db.db()), member_principal, "test");

    let (status, body) = call(
        app.clone(),
        Method::GET,
        "/api/files/v1/spaces",
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["kind"], "home");

    let (status, problem) = call(
        app,
        Method::POST,
        "/api/files/v1/spaces",
        "test",
        None,
        Some(r#"{"name":"Family","audience":"members","role":"editor"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(problem["type"], "urn:stube:problem:forbidden");
}

#[test]
fn space_routes_are_mounted_and_the_create_route_replays() {
    let routes = spaces::routes();
    let paths: Vec<(&str, &str)> = routes.iter().map(|r| (r.method.as_str(), r.path)).collect();
    for (method, path) in [
        ("GET", "/spaces"),
        ("POST", "/spaces"),
        ("PATCH", "/spaces/{id}"),
        ("DELETE", "/spaces/{id}"),
    ] {
        assert!(paths.contains(&(method, path)), "{paths:?}");
    }
    // The gateway replays a retried `POST /spaces` with the same `Idempotency-Key`
    // instead of creating a second space (its own tests cover the replay itself).
    let create = routes.iter().find(|r| r.method.as_str() == "POST").unwrap();
    assert_eq!(create.meta.idempotency, IdempotencyMode::Replay);
}
