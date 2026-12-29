//! Folders a server admin adds inside a top folder of the settings file: who may do it,
//! which folders are taken, and what a household can do with one (manage-mounts D6).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::Arc;

use common::{
    MemoryInstanceSettings, SERVER_FOLDER, app_with_tokens, call_with,
    context_with_instance_settings, household, instance_admin, member, migrated,
};
use http::{HeaderMap, Method, StatusCode};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_sdk::scope::TxScope;
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use tempfile::TempDir;

/// The job that scans mounts.
const SCAN_JOB: &str = "files.mount-scan";
const OWNER: &str = "owner-token";
const ADMIN: &str = "admin-token";
/// What a scan answers when its folder is not offered.
const GONE: &str = "urn:stube:problem:not-found";
const MOUNTS: &str = "/api/v1/admin/files/mounts";
const ROOTS: &str = "/api/v1/admin/files/mount-roots";

struct World {
    settings: Arc<MemoryInstanceSettings>,
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    ctx: ModuleCtx,
    /// The top folder `disk`.
    disk: PathBuf,
    /// A folder beside it that nothing may reach.
    outside: PathBuf,
    _dir: TempDir,
}

impl World {
    /// `disk` with `films/a.txt` and `films/old`, beside `outside/secret.txt`.
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        let (disk, outside) = (top.join("disk"), top.join("outside"));
        std::fs::create_dir_all(disk.join("films/old")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(disk.join("films/a.txt"), b"a").unwrap();
        std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
        let settings = Arc::new(MemoryInstanceSettings::default());
        let section = json!({
            "external_mounts": {"media": {"path": outside, "read_only": true}},
            "mount_roots": {"disk": {"path": disk}},
        });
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
            ctx,
            disk,
            outside,
            _dir: dir,
        }
    }

    async fn call(
        &self,
        token: &str,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> (StatusCode, HeaderMap, Value) {
        let app = app_with_tokens(
            &self.db,
            self.ctx.clone(),
            &[(OWNER, self.owner.clone()), (ADMIN, instance_admin())],
        );
        let key = (method == Method::POST).then(|| format!("\"{}\"", uuid::Uuid::now_v7()));
        let body = body.map(|body| body.to_string());
        call_with(
            app,
            method,
            path,
            token,
            key.as_deref(),
            headers,
            body.as_deref(),
        )
        .await
    }

    async fn admin(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let (status, _, body) = self.call(ADMIN, method, path, &[], body).await;
        (status, body)
    }

    async fn add(&self, path: &str) -> (StatusCode, Value) {
        let body = json!({"root": "disk", "path": path, "label": "Films"});
        self.admin(Method::POST, MOUNTS, Some(body)).await
    }

    /// Adds `films` and offers it to the household; its id.
    async fn films(&self) -> String {
        let (status, body) = self.add("films").await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let id = body["id"].as_str().unwrap().to_owned();
        let households = json!({"households": [self.household.uuid().to_string()]});
        let (status, body) = self
            .admin(
                Method::PUT,
                &format!("{MOUNTS}/{id}/households"),
                Some(households),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        id
    }

    async fn folders(&self, query: &str) -> (StatusCode, HeaderMap, Value) {
        let path = format!("{ROOTS}/disk/folders{query}");
        self.call(ADMIN, Method::GET, &path, &[], None).await
    }

    async fn available(&self) -> Value {
        let path = "/api/files/v1/mounts/available";
        let (status, _, body) = self.call(OWNER, Method::GET, path, &[], None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["items"].clone()
    }

    /// Attaches `id`; the attachment.
    async fn attach(&self, id: &str) -> (StatusCode, Value) {
        let (_, root) = common::home(&self.ctx, &self.owner).await;
        let parent = format!("stube:files:folder:{root}");
        let body = json!({"config_id": id, "parent": parent, "name": "Films"});
        let (status, _, body) = self
            .call(OWNER, Method::POST, "/api/files/v1/mounts", &[], Some(body))
            .await;
        (status, body)
    }

    /// Scans the attachment and lists the names of what it holds.
    async fn scan(&self, attachment: &Value) -> Result<Vec<String>, String> {
        let id = attachment["id"].as_str().unwrap();
        let mount = id.rsplit(':').next().unwrap().parse().unwrap();
        let scope = TxScope::for_job(self.household, SCAN_JOB);
        stube_files::scan::scan_attachment(&self.ctx, &scope, mount, None)
            .await
            .map_err(|problem| problem.type_uri().to_owned())?;
        let mut tx = common::begin(self.db.db(), self.household).await;
        let names = sqlx::query_scalar(
            "SELECT ext_path FROM m_files.nodes WHERE household_id = core.current_household() \
             AND mount_id = $1 AND ext_path <> '' ORDER BY ext_path",
        )
        .bind(mount)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Ok(names)
    }

    /// The household's periodic tick, and whether the attachment is watched after it.
    async fn watched_after_a_tick(&self, attachment: &Value) -> bool {
        let id = attachment["id"].as_str().unwrap();
        let mount = id.rsplit(':').next().unwrap().parse().unwrap();
        let scope = TxScope::for_job(self.household, SCAN_JOB);
        stube_files::scan::periodic(&self.ctx, &scope)
            .await
            .unwrap();
        stube_files::watch::is_armed(self.household, mount)
    }

    fn audited(&self) -> Vec<(String, Value)> {
        let audit = self.settings.audit.lock().unwrap();
        audit
            .iter()
            .map(|entry| (entry.action().to_owned(), entry.details().clone()))
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_household_owner_reaches_none_of_the_routes() {
    let world = World::new().await;
    let id = world.films().await;
    let (_, before) = world.admin(Method::GET, MOUNTS, None).await;
    let one = format!("{MOUNTS}/{id}");
    for (method, path, body) in [
        (Method::GET, ROOTS.to_owned(), None),
        (Method::GET, format!("{ROOTS}/disk/folders"), None),
        (
            Method::POST,
            MOUNTS.to_owned(),
            Some(json!({"root": "disk", "path": "films/old", "label": "x"})),
        ),
        (Method::PUT, one.clone(), Some(json!({"label": "x"}))),
        (Method::POST, format!("{one}/confirm"), None),
        (Method::DELETE, one.clone(), None),
    ] {
        let (status, _, answer) = world.call(OWNER, method.clone(), &path, &[], body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
        assert_eq!(answer["type"], "urn:stube:problem:forbidden");
        let text = answer.to_string();
        assert!(!text.contains("films") && !text.contains("disk/"), "{text}");
    }
    assert_eq!(world.admin(Method::GET, MOUNTS, None).await.1, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_added_folder_is_attached_and_scanned_under_its_label() {
    let world = World::new().await;
    let id = world.films().await;

    let offered = world.available().await;
    assert_eq!(offered[0]["config_id"], id);
    assert_eq!(offered[0]["label"], "Films");
    assert!(!offered.to_string().contains("disk"), "no path: {offered}");

    let (status, attachment) = world.attach(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{attachment}");
    assert_eq!(world.scan(&attachment).await.unwrap(), ["a.txt", "old"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_may_use_a_folder_before_a_household_is_chosen() {
    let world = World::new().await;
    let (_, body) = world.add("films").await;
    assert_eq!(world.available().await, json!([]));
    let (status, _) = world.attach(body["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_plain_folder_inside_the_top_folder_is_added() {
    let world = World::new().await;
    symlink(&world.outside, world.disk.join("link")).unwrap();
    symlink(world.disk.join("films"), world.disk.join("inside")).unwrap();
    std::fs::create_dir_all(world.disk.join(".hidden/x")).unwrap();
    std::fs::create_dir_all(world.disk.join("server").join(SERVER_FOLDER)).unwrap();
    let absolute = world.outside.to_str().unwrap();

    for path in [
        "",
        ".",
        "..",
        "../outside",
        "films/../../outside",
        absolute,
        "link",
        "link/x",
        "inside",
        "inside/old",
        ".hidden",
        ".hidden/x",
        "films/a.txt",
        "missing",
        "server",
    ] {
        let (status, body) = world.add(path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        assert_eq!(body["errors"][0]["pointer"], "/path", "{path}: {body}");
        assert!(!body.to_string().contains("outside/"), "{body}");
    }
    let body = json!({"root": "media", "path": "films", "label": "x"});
    let (status, body) = world.admin(Method::POST, MOUNTS, Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(world.audited(), Vec::new());
}

/// A folder bound from elsewhere is on the same disk, so only the kernel tells it apart.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_bound_from_elsewhere_is_neither_added_nor_scanned() {
    use stube_testkit::own_mounts::{bind, in_own_mounts};

    if !in_own_mounts("a_folder_bound_from_elsewhere_is_neither_added_nor_scanned") {
        return;
    }
    let world = World::new().await;
    std::fs::create_dir_all(world.outside.join("below")).unwrap();
    let id = world.films().await;
    let (_, attachment) = world.attach(&id).await;
    assert_eq!(world.scan(&attachment).await.unwrap(), ["a.txt", "old"]);

    bind(&world.outside, &world.disk.join("films/old"));

    for path in ["films/old", "films/old/below"] {
        let (status, body) = world.add(path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        assert_eq!(body["errors"][0]["pointer"], "/path", "{path}: {body}");
    }
    let (status, _, body) = world.folders("?path=films/old").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let names = world.scan(&attachment).await.unwrap();
    assert!(
        !names.iter().any(|name| name.ends_with("secret.txt")),
        "{names:?}"
    );

    // The added folder itself becomes another one after it was scanned.
    bind(&world.outside, &world.disk.join("films"));
    let names = world.scan(&attachment).await.unwrap();
    assert!(
        !names.iter().any(|name| name.ends_with("secret.txt")),
        "{names:?}"
    );
    let path = format!(
        "/api/files/v1/mounts/{}",
        attachment["id"].as_str().unwrap()
    );
    let (_, _, shown) = world.call(OWNER, Method::GET, &path, &[], None).await;
    assert_eq!(shown["state"], "unavailable", "{shown}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_swapped_for_a_link_after_adding_shows_nothing_of_the_other() {
    let world = World::new().await;
    let id = world.films().await;
    let (_, attachment) = world.attach(&id).await;
    assert_eq!(world.scan(&attachment).await.unwrap(), ["a.txt", "old"]);

    std::fs::rename(world.disk.join("films"), world.disk.join("moved")).unwrap();
    symlink(&world.outside, world.disk.join("films")).unwrap();

    assert_eq!(world.scan(&attachment).await.unwrap(), ["a.txt", "old"]);
    let path = format!(
        "/api/files/v1/mounts/{}",
        attachment["id"].as_str().unwrap()
    );
    let (_, _, shown) = world.call(OWNER, Method::GET, &path, &[], None).await;
    assert_eq!(shown["state"], "unavailable", "{shown}");
    assert_eq!(shown["problem"], "missing", "{shown}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_swapped_before_the_first_scan_shows_nothing_of_the_other() {
    let world = World::new().await;
    let id = world.films().await;
    std::fs::rename(world.disk.join("films"), world.disk.join("moved")).unwrap();
    symlink(&world.outside, world.disk.join("films")).unwrap();

    let (status, attachment) = world.attach(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{attachment}");
    assert_eq!(attachment["state"], "unavailable", "{attachment}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listing_shows_plain_folders_and_is_not_cached() {
    let world = World::new().await;
    symlink(&world.outside, world.disk.join("link")).unwrap();
    std::fs::create_dir(world.disk.join(".hidden")).unwrap();
    std::fs::create_dir(world.disk.join("Books")).unwrap();
    std::fs::create_dir_all(world.disk.join("server").join(SERVER_FOLDER)).unwrap();
    std::fs::write(world.disk.join("file.txt"), b"x").unwrap();

    let (status, headers, body) = world.folders("").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(
        body,
        json!({
            "items": [{"name": "Books", "path": "Books"}, {"name": "films", "path": "films"}],
            "more": false,
        })
    );

    let (_, _, body) = world.folders("?path=films").await;
    assert_eq!(body["items"], json!([{"name": "old", "path": "films/old"}]));

    for (path, wanted) in [
        ("link", StatusCode::NOT_FOUND),
        ("server", StatusCode::NOT_FOUND),
        ("missing", StatusCode::NOT_FOUND),
        ("..", StatusCode::BAD_REQUEST),
        ("/etc", StatusCode::BAD_REQUEST),
        (".hidden", StatusCode::BAD_REQUEST),
    ] {
        let (status, _, body) = world.folders(&format!("?path={path}")).await;
        assert_eq!(status, wanted, "{path}: {body}");
    }
    let (status, _) = world
        .admin(Method::GET, &format!("{ROOTS}/other/folders"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_added_once_and_fifty_at_most() {
    let world = World::new().await;
    world.films().await;
    let (status, body) = world.add("films").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["type"], "urn:stube:problem:files:folder-added");

    for index in 1..50 {
        std::fs::create_dir(world.disk.join(format!("f{index}"))).unwrap();
        let (status, body) = world.add(&format!("f{index}")).await;
        assert_eq!(status, StatusCode::CREATED, "{index}: {body}");
    }
    let (status, body) = world.add("films/old").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["type"], "urn:stube:problem:files:too-many-folders");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rename_from_an_old_list_is_refused() {
    let world = World::new().await;
    let id = world.films().await;
    let one = format!("{MOUNTS}/{id}");
    let (_, headers, _) = world.call(ADMIN, Method::GET, MOUNTS, &[], None).await;
    let old = headers["etag"].to_str().unwrap().to_owned();
    let condition = [("if-match", old.as_str())];

    let rename = |label: &str| Some(json!({"label": label}));
    let (status, _, body) = world
        .call(ADMIN, Method::PUT, &one, &condition, rename(" Old films "))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["label"], "Old films");
    assert_eq!(body["admin_households"].as_array().unwrap().len(), 1);

    for (method, body) in [(Method::PUT, rename("Late")), (Method::DELETE, None)] {
        let (status, _, _) = world.call(ADMIN, method, &one, &condition, body).await;
        assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    }
    for label in ["", "  ", "a\nb", &"x".repeat(81)] {
        let (status, _) = world.admin(Method::PUT, &one, rename(label)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{label:?}");
    }
    assert_eq!(world.available().await[0]["label"], "Old films");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_folder_is_unavailable_and_nothing_on_the_disk_changes() {
    let world = World::new().await;
    let id = world.films().await;
    let (_, attachment) = world.attach(&id).await;
    world.scan(&attachment).await.unwrap();

    let one = format!("{MOUNTS}/{id}");
    let (status, _) = world.admin(Method::DELETE, &one, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    assert_eq!(world.available().await, json!([]));
    assert_eq!(world.scan(&attachment).await.unwrap_err(), GONE);
    assert_eq!(std::fs::read(world.disk.join("films/a.txt")).unwrap(), b"a");
    for (method, path, body) in [
        (Method::DELETE, one.clone(), None),
        (Method::PUT, one.clone(), Some(json!({"label": "x"}))),
        (Method::POST, format!("{one}/confirm"), None),
        (
            Method::PUT,
            format!("{one}/households"),
            Some(json!({"households": ["*"]})),
        ),
    ] {
        let (status, _) = world.admin(method, &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }

    // Added again, it is another folder that the old attachment does not follow.
    let again = world.films().await;
    assert_ne!(again, id);
    assert_eq!(world.scan(&attachment).await.unwrap_err(), GONE);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_nobody_may_use_any_more_is_not_watched() {
    let world = World::new().await;
    let id = world.films().await;
    let (_, attachment) = world.attach(&id).await;
    assert!(world.watched_after_a_tick(&attachment).await);

    *world.settings.restore.lock().unwrap() = Some("restore-1".to_owned());
    assert!(!world.watched_after_a_tick(&attachment).await, "withheld");
    let one = format!("{MOUNTS}/{id}");
    world
        .admin(Method::POST, &format!("{one}/confirm"), None)
        .await;
    assert!(world.watched_after_a_tick(&attachment).await, "confirmed");

    let households = format!("{one}/households");
    let list = |households: Value| Some(json!({"households": households}));
    world.admin(Method::PUT, &households, list(json!([]))).await;
    assert!(!world.watched_after_a_tick(&attachment).await, "withdrawn");
    world
        .admin(Method::PUT, &households, list(json!(["*"])))
        .await;
    assert!(world.watched_after_a_tick(&attachment).await, "allowed");

    world.admin(Method::DELETE, &one, None).await;
    assert!(!world.watched_after_a_tick(&attachment).await, "removed");
    assert_eq!(stube_files::watch::stored_count(world.household), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_of_the_settings_file_is_changed_there() {
    let world = World::new().await;
    let one = format!("{MOUNTS}/media");
    for (method, path, body) in [
        (Method::DELETE, one.clone(), None),
        (Method::PUT, one.clone(), Some(json!({"label": "x"}))),
        (Method::POST, format!("{one}/confirm"), None),
    ] {
        let (status, body) = world.admin(method, &path, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}");
        assert_eq!(body["type"], "urn:stube:problem:files:folder-configured");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restore_an_added_folder_waits_for_the_server_admin() {
    let world = World::new().await;
    let id = world.films().await;
    let (_, attachment) = world.attach(&id).await;
    world.scan(&attachment).await.unwrap();

    *world.settings.restore.lock().unwrap() = Some("restore-1".to_owned());

    assert_eq!(world.available().await, json!([]));
    assert_eq!(world.scan(&attachment).await.unwrap_err(), GONE);
    let (_, body) = world.admin(Method::GET, MOUNTS, None).await;
    let shown = |body: &Value| {
        let items = body["items"].as_array().unwrap();
        items.iter().find(|item| item["id"] == id).unwrap()["added"].clone()
    };
    assert_eq!(shown(&body)["withheld"], "restored");

    let one = format!("{MOUNTS}/{id}/confirm");
    let (status, body) = world.admin(Method::POST, &one, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["added"]["withheld"], Value::Null);
    assert_eq!(world.available().await[0]["config_id"], id);
    assert_eq!(world.scan(&attachment).await.unwrap(), ["a.txt", "old"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_change_is_in_the_audit_log_without_the_request() {
    let world = World::new().await;
    let id = world.films().await;
    let one = format!("{MOUNTS}/{id}");
    world
        .admin(Method::PUT, &one, Some(json!({"label": "Old"})))
        .await;
    world
        .admin(Method::POST, &format!("{one}/confirm"), None)
        .await;
    world.admin(Method::DELETE, &one, None).await;

    let folder = |label: &str| json!({"root": "disk", "path": "films", "label": label});
    let households = json!({"households": [world.household.uuid().to_string()]});
    assert_eq!(
        world.audited(),
        [
            ("mount.added".to_owned(), folder("Films")),
            ("mount.households".to_owned(), households),
            ("mount.renamed".to_owned(), folder("Old")),
            ("mount.confirmed".to_owned(), folder("Old")),
            ("mount.removed".to_owned(), folder("Old")),
        ]
    );
}
