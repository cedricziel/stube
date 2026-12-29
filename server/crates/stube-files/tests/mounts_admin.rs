//! The instance-admin mount API (files task 36.2, design D25): an instance admin lists the
//! configured mounts with the households each allows, and replaces the admin-set list that
//! lets a household attach a mount the configuration gave to nobody.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{
    MemoryInstanceSettings, app_with_tokens, call, call_with, context_with_instance_settings,
    household, member, migrated,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_sdk::principal::{Jti, PrincipalKind};
use stube_sdk::{AccountId, HouseholdId, ModuleCtx, Principal};
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

const OWNER: &str = "owner-token";
const ADMIN: &str = "admin-token";

struct World {
    settings: Arc<MemoryInstanceSettings>,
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
                "other": {"path": path, "read_only": true, "households": configured},
                "gone": {"path": missing, "read_only": true},
            }
        });
        let settings = Arc::new(MemoryInstanceSettings::default());
        let ctx = context_with_instance_settings(
            db.db(),
            section,
            Arc::<MemoryInstanceSettings>::clone(&settings),
        );
        Self {
            settings,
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

    /// `POST /mounts` for `config_id` below the home root, named `name`.
    async fn attach_named(&self, config_id: &str, name: &str) -> (StatusCode, Value) {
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
                    "name": name,
                })
                .to_string(),
            ),
        )
        .await
    }

    /// `POST /mounts` for `config_id` under the name `Media`.
    async fn attach(&self, config_id: &str) -> (StatusCode, Value) {
        self.attach_named(config_id, "Media").await
    }

    /// Runs the module's contributed `files.mount-recover` handler once, as the host's
    /// job loop does after `Module::start` remembered the context.
    async fn recover(&self) {
        // The kind and its handler as the module contributes them, not a fresh build.
        let contributions = common::contributions();
        let (_, kind) = contributions
            .get::<stube_sdk::jobs::JobKind>()
            .find(|(_, kind)| kind.kind == "files.mount-recover")
            .unwrap();
        let job = stube_sdk::jobs::JobCtx::new(
            stube_sdk::Id::new(),
            &kind.kind,
            Some(self.household),
            1,
            Arc::new(Complete),
        );
        let outcome = kind.handler.run(job, "{}".to_owned()).await;
        assert!(
            matches!(outcome, stube_sdk::jobs::JobOutcome::Done),
            "{outcome:?}"
        );
    }

    /// The `state` and `unavailable_since` of the `config_id` attachment.
    async fn attachment(&self, config_id: &str) -> (String, Option<OffsetDateTime>) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let row: (String, Option<OffsetDateTime>) = sqlx::query_as(
            "SELECT state, unavailable_since FROM m_files.mounts \
             WHERE household_id = core.current_household() AND config_id = $1",
        )
        .bind(config_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    /// Sets the `config_id` attachment's `created_at` to now, whatever the setup took.
    async fn make_fresh(&self, config_id: &str) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET created_at = now() \
             WHERE household_id = core.current_household() AND config_id = $1",
        )
        .bind(config_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Sets the `config_id` attachment's `created_at` to `seconds` ago.
    async fn age(&self, config_id: &str, seconds: i32) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET created_at = now() - make_interval(secs => $2) \
             WHERE household_id = core.current_household() AND config_id = $1",
        )
        .bind(config_id)
        .bind(f64::from(seconds))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

/// The job control a handler under test runs with: it never completes into a transaction
/// and never cancels.
struct Complete;

impl stube_sdk::jobs::JobControl for Complete {
    fn cancelled(&self) -> stube_sdk::BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(
        &'a self,
        _tx: &'a mut stube_sdk::HouseholdTx,
    ) -> stube_sdk::BoxFuture<'a, Result<(), stube_sdk::jobs::JobError>> {
        Box::pin(async { Ok(()) })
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

/// Two server admins have the list open; the second one does not undo the first.
#[tokio::test(flavor = "multi_thread")]
async fn a_put_from_an_old_list_is_refused_and_not_audited() {
    let world = World::new(&[]).await;
    let household = world.household.uuid().to_string();
    let put = async |if_match: &str| {
        call_with(
            world.app(),
            Method::PUT,
            "/api/v1/admin/files/mounts/media/households",
            ADMIN,
            None,
            &[("if-match", if_match)],
            Some(&json!({"households": [household]}).to_string()),
        )
        .await
    };
    let (_, listed, _) = call_with(
        world.app(),
        Method::GET,
        "/api/v1/admin/files/mounts",
        ADMIN,
        None,
        &[],
        None,
    )
    .await;
    let read = listed["etag"].to_str().unwrap();

    let (status, changed, body) = put(read).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, body) = put(read).await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:precondition-failed");

    let audit = world.settings.audit.lock().unwrap().clone();
    assert_eq!(audit.len(), 1, "{audit:?}");
    assert_eq!(audit[0].action(), "mount.households");
    assert_eq!(audit[0].object_id(), "media");
    assert_eq!(audit[0].details(), &json!({"households": [household]}));

    let (status, _, body) = put(changed["etag"].to_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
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
async fn the_server_admin_sees_which_folder_overlaps_the_servers_own() {
    let world = World::new(&["*"]).await;
    assert_eq!(world.media().await["overlaps_server_folders"], false);

    std::fs::create_dir(world.path.join(common::SERVER_FOLDER)).unwrap();

    assert_eq!(world.media().await["overlaps_server_folders"], true);
    let (_, body) = world.admin_mounts().await;
    let gone = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "gone")
        .unwrap();
    assert_eq!(gone["overlaps_server_folders"], false, "a missing folder");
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
    use stube_sdk::Module as _;

    let world = World::new(&[]).await;
    let household = world.household.uuid().to_string();
    let (status, body) = world.put_households("media", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = world.put_households("other", json!([household])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = world.attach("media").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = world.attach_named("other", "Other").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // The host starts the module, which hands its job handlers this context.
    stube_files::Files::default()
        .start(world.ctx.clone())
        .await
        .unwrap();

    // The admin takes the household off `media` alone. The attachment is younger than
    // the settings' five-second visibility bound, so this pass leaves it to the next.
    world.make_fresh("media").await;
    let (status, body) = world.put_households("media", json!([])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    world.recover().await;
    assert_eq!(world.attachment("media").await.0, "scanning");

    world.age("media", 60).await;
    world.age("other", 60).await;
    world.recover().await;

    // Only the revoked mount's attachment changed, with the time it happened; the
    // other mount stays attached.
    let (state, since) = world.attachment("media").await;
    assert_eq!(state, "unavailable");
    let since = since.expect("unavailable_since is set");
    assert_eq!(world.attachment("other").await.0, "scanning");

    // A second pass changes nothing, so the timestamp stays.
    world.recover().await;
    assert_eq!(
        world.attachment("media").await,
        ("unavailable".to_owned(), Some(since))
    );
}
