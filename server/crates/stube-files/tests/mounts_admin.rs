//! The instance-admin mount API (files task 36.2, design D25): an instance admin lists the
//! configured mounts with the households each allows, and replaces the admin-set list that
//! lets a household attach a mount the configuration gave to nobody.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{FakeBlobs, app_with_tokens, call, context_with_section, household, member, migrated};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_sdk::principal::{Jti, PrincipalKind};
use stube_sdk::scope::TxScope;
use stube_sdk::{AccountId, HouseholdId, ModuleCtx, Principal};
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

const OWNER: &str = "owner-token";
const ADMIN: &str = "admin-token";

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    admin: Principal,
    ctx: ModuleCtx,
    path: PathBuf,
    missing: PathBuf,
    _dir: TempDir,
    _other: TempDir,
}

impl World {
    /// A world with one `media` mount, allowed to the households in `configured`, and one
    /// `gone` mount whose path does not exist.
    async fn new(configured: &[&str]) -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let other = tempfile::tempdir().unwrap();
        let missing = other.path().canonicalize().unwrap().join("not-mounted");
        let section = json!({
            "external_mounts": {
                "media": {"path": path, "read_only": true, "households": configured},
                "gone": {"path": missing, "read_only": true},
            }
        });
        let ctx = context_with_section(db.db(), Arc::new(FakeBlobs::default()), section);
        Self {
            db,
            household,
            owner,
            admin: instance_admin(),
            ctx,
            path,
            missing,
            _dir: dir,
            _other: other,
        }
    }

    fn app(&self) -> axum::Router {
        app_with_tokens(
            &self.db,
            self.ctx.clone(),
            &[(OWNER, self.owner.clone()), (ADMIN, self.admin.clone())],
        )
    }

    /// `GET /api/v1/admin/files/mounts` as the instance admin.
    async fn admin_mounts(&self) -> (StatusCode, Value) {
        call(
            self.app(),
            Method::GET,
            "/api/v1/admin/files/mounts",
            ADMIN,
            None,
            None,
        )
        .await
    }

    /// `PUT /api/v1/admin/files/mounts/{id}/households`.
    async fn put_households(&self, id: &str, households: Value) -> (StatusCode, Value) {
        call(
            self.app(),
            Method::PUT,
            &format!("/api/v1/admin/files/mounts/{id}/households"),
            ADMIN,
            None,
            Some(&json!({"households": households}).to_string()),
        )
        .await
    }

    /// The `media` entry of the admin listing.
    async fn media(&self) -> Value {
        let (status, body) = self.admin_mounts().await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "media")
            .cloned()
            .unwrap()
    }

    /// The mount ids `GET /mounts/available` offers the owner.
    async fn available(&self) -> Vec<String> {
        let (status, body) = call(
            self.app(),
            Method::GET,
            "/api/files/v1/mounts/available",
            OWNER,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["config_id"].as_str().unwrap().to_owned())
            .collect()
    }

    /// `POST /mounts` for `config_id` below the home root.
    async fn attach(&self, config_id: &str) -> (StatusCode, Value) {
        let (_, root) = common::home(&self.ctx, &self.owner).await;
        call(
            self.app(),
            Method::POST,
            "/api/files/v1/mounts",
            OWNER,
            None,
            Some(
                &json!({
                    "config_id": config_id,
                    "parent": format!("stube:files:folder:{root}"),
                    "name": "Media",
                })
                .to_string(),
            ),
        )
        .await
    }
}

/// An instance administrator: `instance:admin`, an account and no household.
fn instance_admin() -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["instance:admin"].into_iter().collect(),
    )
    .with_account_id(AccountId::new())
    .with_auth_time(OffsetDateTime::now_utc())
}

fn problem_type(body: &Value) -> &str {
    body["type"].as_str().unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn instance_admin_lists_mounts_with_effective_households() {
    let world = World::new(&[]).await;
    let other = Uuid::now_v7().to_string();

    let (status, body) = world.put_households("media", json!([other])).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let media = world.media().await;
    assert_eq!(media["id"], "media");
    assert_eq!(media["path"], world.path.to_string_lossy().as_ref());
    assert_eq!(media["read_only"], true);
    assert_eq!(media["configured_households"], json!([]));
    assert_eq!(media["admin_households"], json!([other]));
    assert_eq!(media["effective_households"], json!([other]));
    assert_eq!(media["state_at_startup"], "present");

    let (_, body) = world.admin_mounts().await;
    let gone = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "gone")
        .unwrap();
    assert_eq!(gone["state_at_startup"], "missing");
    assert_eq!(gone["path"], world.missing.to_string_lossy().as_ref());
}

#[tokio::test(flavor = "multi_thread")]
async fn put_households_lets_household_attach() {
    let world = World::new(&[]).await;
    let household = world.household.uuid().to_string();

    // Configured for nobody: the household sees no mount and cannot attach it.
    assert!(!world.available().await.contains(&"media".to_owned()));
    let (status, body) = world.attach("media").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let (status, body) = world.put_households("media", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["effective_households"], json!([household]));

    assert!(world.available().await.contains(&"media".to_owned()));
    let (status, body) = world.attach("media").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["config_id"], "media");
}

#[tokio::test(flavor = "multi_thread")]
async fn household_admin_on_instance_mount_route_is_forbidden() {
    let world = World::new(&["*"]).await;

    let (status, body) = call(
        world.app(),
        Method::GET,
        "/api/v1/admin/files/mounts",
        OWNER,
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn put_households_for_unknown_mount_is_not_found() {
    let world = World::new(&[]).await;

    let (status, body) = world.put_households("nope", json!(["*"])).await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_put_keeps_same_list() {
    let world = World::new(&["*"]).await;
    let household = world.household.uuid().to_string();

    let (status, first) = world.put_households("media", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) = world.put_households("media", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{second}");

    assert_eq!(first, second);
    let media = world.media().await;
    assert_eq!(media["admin_households"], json!([household]));
    // The configured `["*"]` still grants everyone; the admin list adds the household once.
    assert_eq!(media["effective_households"], json!(["*"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_households_are_rejected_with_a_pointer() {
    let world = World::new(&[]).await;
    let other = Uuid::now_v7().to_string();

    for (households, pointer) in [
        (json!(["Family"]), "/households/0"),
        (json!(["*", other]), "/households/0"),
        (json!([other, other]), "/households/1"),
        (json!(42), "/households"),
        (json!(["not-a-uuid"]), "/households/0"),
    ] {
        let (status, body) = world.put_households("media", households.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{households}: {body}");
        assert_eq!(
            problem_type(&body),
            "urn:stube:problem:validation",
            "{households}: {body}"
        );
        assert_eq!(
            body["errors"][0]["pointer"], pointer,
            "{households}: {body}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn put_replaces_the_admin_list() {
    let world = World::new(&[]).await;
    let (a, b) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());

    for (households, expected_admin, expected_effective) in [
        (json!([a]), json!([a]), json!([a])),
        (json!([b]), json!([b]), json!([b])),
        (json!([]), json!([]), json!([])),
    ] {
        let (status, body) = world.put_households("media", households).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["admin_households"], expected_admin);
        let media = world.media().await;
        assert_eq!(media["admin_households"], expected_admin);
        assert_eq!(media["effective_households"], expected_effective);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn effective_households_are_unique() {
    let household = Uuid::now_v7().to_string();
    let other = Uuid::now_v7().to_string();
    // The configuration may repeat an entry; the union with the admin list is deduplicated.
    let world = World::new(&[household.as_str(), household.as_str(), other.as_str()]).await;

    let (status, body) = world.put_households("media", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let media = world.media().await;
    let effective = media["effective_households"].as_array().unwrap().clone();
    assert_eq!(effective.len(), 2, "{media}");
    assert!(effective.contains(&json!(household)), "{media}");
    assert!(effective.contains(&json!(other)), "{media}");
}

#[tokio::test(flavor = "multi_thread")]
async fn state_at_startup_keeps_what_startup_saw() {
    let world = World::new(&[]).await;
    assert_eq!(world.media().await["state_at_startup"], "present");

    // The directory the configuration names for `gone` appears after startup: the listing
    // still reports the missing dataset, and the present one that vanished too.
    std::fs::create_dir(&world.missing).unwrap();
    std::fs::remove_dir(&world.path).unwrap();

    let (_, body) = world.admin_mounts().await;
    let entry = |id: &str| {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .cloned()
            .unwrap()
    };
    assert_eq!(entry("gone")["state_at_startup"], "missing", "{body}");
    assert_eq!(entry("media")["state_at_startup"], "present", "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn household_removed_by_admin_becomes_unavailable_within_five_minutes() {
    let world = World::new(&[]).await;
    let household = world.household.uuid().to_string();
    let (status, body) = world.put_households("media", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = world.attach("media").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["state"], "scanning");

    // The admin takes the household off the list; the five-minute recovery pass marks
    // its attachment unavailable, without deleting anything.
    let (status, body) = world.put_households("media", json!([])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let scope = TxScope::from_principal(&world.owner).unwrap();
    let changed = stube_files::mounts::recover_attachments(&world.ctx, &scope)
        .await
        .unwrap();
    assert_eq!(changed, 1);

    let (status, body) = call(
        world.app(),
        Method::GET,
        "/api/files/v1/mounts",
        OWNER,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["state"], "unavailable", "{body}");
}
