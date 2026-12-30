//! Opening the content of a mounted file (files tasks 24.1 to 24.3): only the file the
//! scan recorded, only while its mount is there and offered, and what changed is scanned.
//! Each way to a file's bytes refuses whoever may not see the file.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use std::io::Read as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_zip::base::read::seek::ZipFileReader;
use common::{
    FakeBlobs, RecordedJobs, Storage, account_of, app_with_tokens, context_with_recorders, grant,
    home, household, link_to, member, migrated, revoke, send,
};
use futures_lite::io::{AsyncReadExt as _, Cursor};
use http::{HeaderMap, Method, StatusCode, header};
use stube_db::Db;
use stube_db::testing::TestDb;
use stube_files::external;
use stube_sdk::authz::ObjectRef;
use stube_sdk::principal::Jti;
use stube_sdk::scope::TxScope;
use stube_sdk::{ByteRange, GlobalId, HouseholdId, ModuleCtx, Principal, Problem};
use tempfile::TempDir;
use uuid::Uuid;

const SCAN: &str = "files.mount-scan";
const OWNER: &str = "owner";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
/// Answers with the document it was given. It starts beside the copied file.
const LAUNCHER: &str = r#"#!/bin/sh
printf '{"blocks":[{"kind":"paragraph","text":"%s"}],"truncated":false}' "$(cat ../source)"
"#;

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    ctx: ModuleCtx,
    _storage: Storage,
    jobs: Arc<RecordedJobs>,
    mount: Uuid,
    path: PathBuf,
    /// What was on the disk before anything was attached.
    untouched: Vec<OnDisk>,
    _dir: TempDir,
}

/// The path, content, modification time and rights of a file or folder.
type OnDisk = (PathBuf, Option<Vec<u8>>, std::time::SystemTime, [u32; 3]);

/// Everything at and below `path`.
fn state_of(path: &Path) -> Vec<OnDisk> {
    use std::os::unix::fs::MetadataExt as _;
    let about = std::fs::symlink_metadata(path).unwrap();
    let content = about.is_file().then(|| std::fs::read(path).unwrap());
    let rights = [about.mode(), about.uid(), about.gid()];
    let mut all = vec![(path.to_owned(), content, about.modified().unwrap(), rights)];
    if about.is_dir() {
        let entries = std::fs::read_dir(path).unwrap();
        let mut below: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
        below.sort();
        all.extend(below.iter().flat_map(|path| state_of(path)));
    }
    all
}

impl World {
    /// `media` with `album/song.txt`, attached and scanned.
    async fn new() -> Self {
        Self::with_storage(Storage::unlimited).await
    }

    async fn with_storage(storage: impl FnOnce(&Db) -> Storage) -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("media");
        std::fs::create_dir_all(path.join("album")).unwrap();
        std::fs::write(path.join("album/song.txt"), b"song").unwrap();
        let untouched = state_of(&path);
        let launcher = dir.path().join("launcher");
        std::fs::write(&launcher, LAUNCHER).unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
        let section = serde_json::json!({
            "sandbox_runner_path": launcher,
            "document_text_path": "/bin/cat",
            "external_mounts": {"media": {
                "path": path, "read_only": true, "households": [household.uuid()], "watch": false,
            }},
        });
        let storage = storage(db.db());
        let (ctx, _, jobs) = context_with_recorders(db.db(), storage.handle(), section);
        let (_, root) = home(&ctx, &owner).await;
        let request = stube_files::mounts::AttachRequest {
            config_id: "media".to_owned(),
            parent: format!("stube:files:folder:{root}"),
            name: "Media".to_owned(),
        };
        let mount = stube_files::mounts::attach(&ctx, &owner, request)
            .await
            .unwrap()
            .id
            .parse::<GlobalId>()
            .unwrap()
            .uuid();
        let world = Self {
            db,
            household,
            owner,
            ctx,
            _storage: storage,
            jobs,
            mount,
            path,
            untouched,
            _dir: dir,
        };
        world.scan().await;
        world
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, SCAN)
    }

    async fn node(&self, rel: &str) -> Uuid {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let id = sqlx::query_scalar(
            "SELECT id FROM m_files.nodes WHERE mount_id = $1 AND ext_path = $2",
        )
        .bind(self.mount)
        .bind(rel)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        id
    }

    async fn read(&self, node: Uuid) -> Result<String, Problem> {
        let mut opened = external::open(&self.ctx, &self.scope(), node).await?;
        let mut text = String::new();
        opened.file.read_to_string(&mut text).unwrap();
        Ok(text)
    }

    /// Opens `file` as the core does for a job of another module.
    async fn open_for_a_job(
        &self,
        file: &GlobalId,
    ) -> Result<stube_sdk::content::ContentRead, Problem> {
        use stube_sdk::content::ContentReader;

        let source = common::contributions();
        let (_, source) = source
            .get::<Box<dyn stube_sdk::ContentSource>>()
            .find(|(_, source)| source.object_type() == "files/file")
            .unwrap();
        let (scope, reader) = (self.scope(), ContentReader::Background);
        source
            .open_for(&self.ctx, &scope, file, ByteRange::Full, reader)
            .await
    }

    async fn read_for_a_job(&self, file: &GlobalId) -> Result<String, Problem> {
        use futures_util::TryStreamExt as _;

        let mut body = self.open_for_a_job(file).await?.body;
        let mut bytes = Vec::new();
        while let Some(piece) = body.try_next().await.unwrap() {
            bytes.extend_from_slice(&piece);
        }
        Ok(String::from_utf8(bytes).unwrap())
    }

    /// `GET` or `HEAD` of `path` as the owner.
    async fn send(
        &self,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, HeaderMap, bytes::Bytes) {
        self.send_as(&self.owner, method, path, headers).await
    }

    async fn send_as(
        &self,
        person: &Principal,
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, HeaderMap, bytes::Bytes) {
        let app = app_with_tokens(&self.db, self.ctx.clone(), &[(OWNER, person.clone())]);
        send(app, method, path, OWNER, headers, None).await
    }

    /// What `files_read` answers `person`.
    async fn tool(&self, person: &Principal, node: Uuid) -> Result<serde_json::Value, Problem> {
        self.call(person, "read", node).await
    }

    /// What the tool `name` answers `person` about `node`.
    async fn call(
        &self,
        person: &Principal,
        name: &str,
        node: Uuid,
    ) -> Result<serde_json::Value, Problem> {
        use stube_sdk::Module as _;
        let files = stube_files::Files::default();
        files.worker_context_ready(self.ctx.clone()).unwrap();
        let caller = ToolCaller(person, TxScope::from_principal(person)?);
        let args = serde_json::json!({"id": format!("stube:files:file:{node}")});
        files.call_tool(&caller, name, args).await
    }

    /// What the MCP resource of `node` answers `person`.
    async fn resource(&self, person: &Principal, node: Uuid) -> Result<(), Problem> {
        use stube_sdk::Module as _;
        let files = stube_files::Files::default();
        files.worker_context_ready(self.ctx.clone()).unwrap();
        let caller = ToolCaller(person, TxScope::from_principal(person)?);
        files.read_resource(&caller, file_id(node)).await.map(drop)
    }

    async fn scan(&self) {
        stube_files::scan::scan_attachment(&self.ctx, &self.scope(), self.mount, None)
            .await
            .unwrap();
    }

    /// Asks for the attachment to go, which leaves its rows for [`Self::detached`].
    async fn detach(&self) {
        let mount = format!("stube:files:mount:{}", self.mount);
        stube_files::mounts::detach(&self.ctx, &self.owner, &mount)
            .await
            .unwrap();
    }

    /// Finishes [`Self::detach`].
    async fn detached(&self) {
        while !stube_files::mounts::detach_step(&self.ctx, &self.scope(), self.mount)
            .await
            .unwrap()
        {}
    }

    /// A member who was given nothing, and the owner of another household.
    async fn strangers(&self) -> [Principal; 2] {
        let other = household(self.db.db(), "Other").await;
        [
            member(self.db.db(), self.household, "member").await,
            member(self.db.db(), other, "owner").await,
        ]
    }

    /// A visitor with a share link to `node`.
    async fn link(&self, node: Uuid) -> Principal {
        let id = Uuid::now_v7();
        link_to(self.db.db(), &self.owner, id, node).await;
        share_link(self, id)
    }

    /// The scans of one folder asked for since `before`.
    fn scans(&self, before: usize) -> Vec<String> {
        self.jobs.of_kind(SCAN)[before..]
            .iter()
            .map(|request| request.dedup_key.clone().unwrap())
            .collect()
    }
}

struct ToolCaller<'a>(&'a Principal, TxScope);

impl stube_sdk::mcp::ToolCallCtx for ToolCaller<'_> {
    fn principal(&self) -> &Principal {
        self.0
    }
    fn scope(&self) -> &TxScope {
        &self.1
    }
    fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn file_id(node: Uuid) -> GlobalId {
    GlobalId::from_parts("files", "file", node).unwrap()
}

fn share_link(world: &World, id: Uuid) -> Principal {
    Principal::mint_link(
        GlobalId::from_parts("core", "link", id).unwrap(),
        world.household,
        Jti::new("link"),
        ["files:read"].into_iter().collect(),
    )
}

fn item(node: Uuid) -> String {
    format!("/api/files/v1/nodes/{node}")
}

fn content(node: Uuid) -> String {
    format!("/api/files/v1/files/{node}/content")
}

fn unavailable(problem: &Problem) {
    assert_eq!(problem.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(problem.type_uri().ends_with("mount-unavailable"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scanned_file_is_read_and_a_changed_one_is_read_as_it_is_now() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let before = world.jobs.of_kind(SCAN).len();
    assert_eq!(world.read(song).await.unwrap(), "song");
    assert_eq!(world.scans(before), Vec::<String>::new());

    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();
    assert_eq!(world.read(song).await.unwrap(), "longer song");
    assert_eq!(
        world.scans(before),
        [format!("scan:{}:dir:album", world.mount)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn replaced_inode_returns_not_found_and_queues_rescan() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let before = world.jobs.of_kind(SCAN).len();
    std::fs::write(world.path.join("new"), b"other").unwrap();
    std::fs::rename(world.path.join("new"), world.path.join("album/song.txt")).unwrap();

    let problem = world.read(song).await.unwrap_err();

    assert_eq!(problem.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        world.scans(before),
        [format!("scan:{}:dir:album", world.mount)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_swapped_for_a_link_reads_nothing_outside() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let outside = world.path.with_file_name("outside");
    std::fs::rename(world.path.join("album"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, world.path.join("album")).unwrap();

    let problem = world.read(song).await.unwrap_err();

    assert_eq!(problem.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disk_that_is_away_is_unavailable_before_any_scan_noticed() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let gone = world.path.with_file_name("gone");
    std::fs::rename(&world.path, &gone).unwrap();
    unavailable(&world.read(song).await.unwrap_err());

    // An unmounted disk leaves its empty mount point.
    std::fs::create_dir(&world.path).unwrap();
    unavailable(&world.read(song).await.unwrap_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mount_without_a_recorded_root_is_unavailable() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query("UPDATE m_files.mounts SET root_dev = NULL, root_ino = NULL WHERE id = $1")
        .bind(world.mount)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    unavailable(&world.read(song).await.unwrap_err());
}

/// The answer can change while the server runs, for example by a bind mount.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_overlaps_the_servers_own_is_not_opened() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    world.read(song).await.unwrap();
    std::fs::create_dir(world.path.join(common::SERVER_FOLDER)).unwrap();

    unavailable(&world.read(song).await.unwrap_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn another_household_opens_nothing() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let other = household(world.db.db(), "Other").await;

    let problem = external::open(&world.ctx, &TxScope::for_job(other, SCAN), song)
        .await
        .unwrap_err();

    assert_eq!(problem.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_no_longer_offered_is_unavailable() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    // The same database under settings that offer the folder to nobody.
    let section = serde_json::json!({"external_mounts": {"media": {
        "path": world.path, "read_only": true, "households": [],
    }}});
    let (ctx, _, _) =
        context_with_recorders(world.db.db(), Arc::new(FakeBlobs::default()), section);

    unavailable(
        &external::open(&ctx, &world.scope(), song)
            .await
            .unwrap_err(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn external_download_supports_ranges() {
    let world = World::new().await;
    // Longer than one read from the disk.
    let bytes: Vec<u8> = (0..600_000_u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(world.path.join("album/song.txt"), &bytes).unwrap();
    world.scan().await;
    let song = world.node("album/song.txt").await;
    let path = content(song);

    let (status, headers, body) = world.send(Method::GET, &path, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(body.as_ref() == bytes.as_slice());
    assert_eq!(headers[header::CONTENT_LENGTH], "600000");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let tag = headers[header::ETAG].to_str().unwrap().to_owned();
    let (_, listed) = common::call(
        app_with_tokens(
            &world.db,
            world.ctx.clone(),
            &[(OWNER, world.owner.clone())],
        ),
        Method::GET,
        &item(song),
        OWNER,
        None,
        None,
    )
    .await;
    assert_eq!(tag, format!("\"{}\"", listed["content_version"]));

    let resumed = [("range", "bytes=599990-"), ("if-range", tag.as_str())];
    let (status, headers, body) = world.send(Method::GET, &path, &resumed).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body.as_ref(), &bytes[599_990..]);
    assert_eq!(headers[header::CONTENT_RANGE], "bytes 599990-599999/600000");

    let beyond = [("range", "bytes=600000-")];
    let (status, headers, _) = world.send(Method::GET, &path, &beyond).await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(headers[header::CONTENT_RANGE], "bytes */600000");

    let known = [("if-none-match", tag.as_str())];
    let (status, _, _) = world.send(Method::GET, &path, &known).await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_resumed_after_a_change_starts_again() {
    let world = World::new().await;
    let path = content(world.node("album/song.txt").await);
    let (_, headers, _) = world.send(Method::GET, &path, &[]).await;
    let tag = headers[header::ETAG].to_str().unwrap().to_owned();
    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();

    let resumed = [("range", "bytes=2-"), ("if-range", tag.as_str())];
    let (status, headers, body) = world.send(Method::GET, &path, &resumed).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"longer song");
    assert_ne!(headers[header::ETAG], tag.as_str());
    let (status, _, _) = world
        .send(Method::GET, &path, &[("if-match", tag.as_str())])
        .await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
}

#[tokio::test(flavor = "multi_thread")]
async fn webdav_reads_a_mounted_file_like_rest() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let dav = "/dav/files/home/Media/album/song.txt";
    let range = [("range", "bytes=1-2")];
    let (_, rest, _) = world.send(Method::GET, &content(song), &range).await;

    let (status, headers, body) = world.send(Method::GET, dav, &range).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body.as_ref(), b"on");
    for name in [header::CONTENT_RANGE, header::ETAG, header::LAST_MODIFIED] {
        assert_eq!(headers[&name], rest[&name], "{name}");
    }
    let (status, headers, body) = world.send(Method::HEAD, dav, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_LENGTH], "4");
    assert!(body.is_empty());

    std::fs::rename(&world.path, world.path.with_file_name("gone")).unwrap();
    let (status, headers, _) = world.send(Method::GET, dav, &[]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers[header::RETRY_AFTER], "300");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_read_answers_a_mounted_file() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;

    let answer = world.tool(&world.owner, song).await.unwrap();

    assert_eq!(answer["content"], "song");
    let (_, headers, _) = world.send(Method::GET, &content(song), &[]).await;
    assert_eq!(
        headers[header::ETAG],
        answer["content_etag"].as_str().unwrap()
    );
    world.resource(&world.owner, song).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_cannot_see_a_mounted_file_reads_none_of_it() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let before = world.jobs.of_kind(SCAN).len();
    // A change on the disk is noticed by whoever opens the file, so none may be noticed.
    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();

    for stranger in world.strangers().await {
        for method in [Method::GET, Method::HEAD] {
            let (status, headers, body) =
                world.send_as(&stranger, method, &content(song), &[]).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert!(!headers.contains_key(header::ETAG));
            assert!(!String::from_utf8_lossy(&body).contains("song"));
        }
        let dav = format!(
            "/dav/files/home-{}/Media/album/song.txt",
            world.owner.account_id().unwrap().uuid()
        );
        for path in [dav.as_str(), "/dav/files/home/Media/album/song.txt"] {
            let (status, _, _) = world.send_as(&stranger, Method::GET, path, &[]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        let problem = world.tool(&stranger, song).await.unwrap_err();
        assert_eq!(problem.type_uri(), NOT_FOUND);
        let problem = world.resource(&stranger, song).await.unwrap_err();
        assert_eq!(problem.type_uri(), NOT_FOUND);
    }
    assert_eq!(world.scans(before), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_text_of_a_mounted_document_is_read_by_whoever_sees_it() {
    let world = World::new().await;
    std::fs::write(world.path.join("album/letter.docx"), b"Class trip").unwrap();
    world.scan().await;
    let letter = world.node("album/letter.docx").await;
    let text = format!("/api/files/v1/files/{letter}/text");

    let (status, _, body) = world.send(Method::GET, &text, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let rest: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(rest["blocks"][0]["text"], "Class trip");
    let tool = world.call(&world.owner, "read_text", letter).await;
    assert_eq!(tool.unwrap(), rest);

    // A changed file is noticed by whoever opens it, so a refusal must not notice it.
    let before = world.jobs.of_kind(SCAN).len();
    std::fs::write(world.path.join("album/letter.docx"), b"A longer trip").unwrap();
    let link = world.link(letter).await;
    for person in world.strangers().await.iter().chain([&link]) {
        let (status, _, body) = world.send_as(person, Method::GET, &text, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!String::from_utf8_lossy(&body).contains("trip"));
        let refused = world.call(person, "read_text", letter).await;
        assert_eq!(refused.unwrap_err().type_uri(), NOT_FOUND);
    }
    assert_eq!(world.scans(before), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_link_does_not_read_a_mounted_file() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let link = world.link(song).await;

    let (status, _, _) = world.send_as(&link, Method::GET, &item(song), &[]).await;
    assert_eq!(status, StatusCode::OK, "the link shows the file");
    let (status, _, _) = world.send_as(&link, Method::GET, &content(song), &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// The core's service for the module `reader`, which may read files, with `engine` as its
/// permissions.
fn content_service(
    world: &World,
    engine: stube_authz::engine::Engine,
) -> stube_blobs::ContentService {
    let service = stube_blobs::ContentService::new(
        Arc::new(common::contributions()),
        &[stube_sdk::Manifest::new("reader", "0.1.0").content_reads(&["files/file"])],
        Arc::new(common::AllModules),
        Arc::new(engine),
        world.db.db().clone(),
        &stube_sdk::ctx::SharedMetrics::default(),
    );
    service.register(&world.ctx);
    service
}

#[tokio::test(flavor = "multi_thread")]
async fn other_modules_read_a_mounted_file_for_a_person_and_never_for_a_link() {
    use futures_util::StreamExt as _;
    use stube_sdk::content::ContentReader;

    let world = World::new().await;
    let song = file_id(world.node("album/song.txt").await);
    let service = content_service(&world, common::engine());
    let reader = service.bind("reader");
    // Whoever opens a changed file asks for a scan, so a refusal must ask for none.
    let before = world.jobs.of_kind(SCAN).len();
    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();

    let [member, other] = world.strangers().await;
    let link = world.link(song.uuid()).await;
    for person in [&member, &other, &link] {
        let scope = TxScope::from_principal(person).unwrap();
        let problem = reader.read(&scope, &song, ByteRange::Full).await;
        assert_eq!(problem.unwrap_err().type_uri(), NOT_FOUND);
    }
    // What a host does that does not say who reads.
    let source = common::contributions();
    let (_, source) = source
        .get::<Box<dyn stube_sdk::ContentSource>>()
        .find(|(_, source)| source.object_type() == "files/file")
        .unwrap();
    let (ctx, scope) = (&world.ctx, world.scope());
    for read in [
        source.open(ctx, &scope, &song, ByteRange::Full),
        source.open_for(ctx, &scope, &song, ByteRange::Full, ContentReader::Link),
    ] {
        assert_eq!(read.await.unwrap_err().type_uri(), NOT_FOUND);
    }
    assert_eq!(world.scans(before), Vec::<String>::new());

    let owner = TxScope::from_principal(&world.owner).unwrap();
    let part = ByteRange::Bounded { first: 0, last: 5 };
    let mut read = reader.read(&owner, &song, part).await.unwrap();
    assert_eq!((read.meta.size, read.range.clone()), (11, 0..6));
    assert!(read.grant.is_none(), "there is no blob to share");
    assert_eq!(read.body.next().await.unwrap().unwrap(), "longer");
    let changed = read.meta.etag;
    world.scan().await;
    let read = reader.read(&owner, &song, ByteRange::Full).await.unwrap();
    let scanned = read.meta.etag;
    assert_ne!(scanned, changed, "a listing has another validator now");
    let read = reader.read(&owner, &song, ByteRange::Full).await.unwrap();
    assert_eq!(read.meta.etag, scanned);

    std::fs::rename(&world.path, world.path.with_file_name("gone")).unwrap();
    let away = reader.read(&owner, &song, ByteRange::Full).await;
    assert_eq!(away.unwrap_err().status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn photos_style_job_reads_external_file_via_ctx_content() {
    let world = World::new().await;
    let song = file_id(world.node("album/song.txt").await);
    assert_eq!(world.read_for_a_job(&song).await.unwrap(), "song");

    std::fs::rename(&world.path, world.path.with_file_name("gone")).unwrap();
    unavailable(&world.read_for_a_job(&song).await.unwrap_err());
}

#[tokio::test]
async fn a_mount_switched_off_opens_no_further_file() {
    let world = World::new().await;
    let song = file_id(world.node("album/song.txt").await);
    let id = format!("stube:files:mount:{}", world.mount);
    let switch = async |background_reading| {
        let change = stube_files::mounts::ChangeMount { background_reading };
        stube_files::mounts::change(&world.ctx, &world.owner, &id, change).await
    };

    assert!(!switch(false).await.unwrap().background_reading);
    unavailable(&world.read_for_a_job(&song).await.unwrap_err());
    assert_eq!(world.read(song.uuid()).await.unwrap(), "song", "people do");
    world.scan().await;
    unavailable(&world.read_for_a_job(&song).await.unwrap_err());

    assert!(switch(true).await.unwrap().background_reading);
    assert_eq!(world.read_for_a_job(&song).await.unwrap(), "song");
}

/// Photos shares originals like this: whoever sees the photo in an album may open its file.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_album_opens_a_mounted_original_until_it_is_taken_back() {
    use stube_sdk::authz::{AuthzTypeDef, SubjectRef, SubjectType, TupleKey, TupleWrite};

    let world = World::new().await;
    let song = file_id(world.node("album/song.txt").await);
    let reader_types = [
        AuthzTypeDef::new("album")
            .relation("viewer", SubjectType::SHAREES_AND_LINK)
            .permission("view", ["viewer"])
            .visibility("view"),
        AuthzTypeDef::new("photo")
            .relation("source", [SubjectType::type_("files/file")])
            .relation("in_album", [SubjectType::type_("reader/album")])
            .permission("view", ["in_album->view"])
            .visibility("view"),
    ];
    let engine = || common::engine_with("reader", &reader_types);
    let service = content_service(&world, engine());
    let reader = service.bind("reader");
    let photo = GlobalId::from_parts("reader", "photo", Uuid::now_v7()).unwrap();
    let album = GlobalId::from_parts("reader", "album", Uuid::now_v7()).unwrap();
    let bob = member(world.db.db(), world.household, "member").await;
    let link = Uuid::now_v7();
    link_to(world.db.db(), &world.owner, link, song.uuid()).await;
    let visitor = share_link(&world, link);
    let write = async |add: &[TupleKey], remove: &[TupleKey]| {
        let add: Vec<_> = add.iter().cloned().map(TupleWrite::permanent).collect();
        let mut tx = common::begin(world.db.db(), world.household).await;
        let written = engine().write(&mut tx, &world.owner, &add, remove).await;
        written.unwrap();
        tx.commit().await.unwrap();
    };
    let open = async |person: &Principal| {
        let scope = TxScope::from_principal(person).unwrap();
        let read = reader.read_for(&scope, &song, &photo, ByteRange::Full);
        read.await
            .map(|read| read.meta.size)
            .map_err(|problem| problem.type_uri().to_owned())
    };
    let shown_to = |who| TupleKey::new(ObjectRef::from(&album), "viewer", who);
    let of_photo = |relation: &str, to: &GlobalId| {
        TupleKey::new(ObjectRef::from(&photo), relation, SubjectRef::from(to))
    };
    write(
        &[of_photo("source", &song), of_photo("in_album", &album)],
        &[],
    )
    .await;
    let refused = Err(NOT_FOUND.to_owned());
    assert_eq!(open(&bob).await, refused, "before the album is shared");

    let shared = [
        shown_to(account_of(&bob)),
        shown_to(SubjectRef::new("core/link", link)),
    ];
    write(&shared, &[]).await;

    assert_eq!(open(&bob).await, Ok(4));
    let (status, _, _) = world
        .send_as(&bob, Method::GET, &content(song.uuid()), &[])
        .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "Files itself shows them nothing"
    );
    let mut tx = common::begin(world.db.db(), world.household).await;
    let photo_ref = ObjectRef::from(&photo);
    let sees = engine().check(&mut tx, &visitor, "view", &photo_ref).await;
    assert!(sees.unwrap(), "the visitor sees the photo");
    tx.rollback().await.unwrap();
    assert_eq!(open(&visitor).await, refused, "and not its original");

    write(&[], &shared).await;
    assert_eq!(open(&bob).await, refused, "after the album is taken back");
}

/// A file that gets shorter while it is read must not look like a whole one.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_short_during_a_download_breaks_it() {
    use futures_util::StreamExt as _;
    use tower::ServiceExt as _;

    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let file = world.path.join("album/song.txt");
    std::fs::write(&file, vec![b'a'; 600_000]).unwrap();
    let app = app_with_tokens(
        &world.db,
        world.ctx.clone(),
        &[(OWNER, world.owner.clone())],
    );
    let request = http::Request::get(content(song))
        .header(header::AUTHORIZATION, format!("Bearer {OWNER}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let mut body = app
        .oneshot(request)
        .await
        .unwrap()
        .into_body()
        .into_data_stream();
    body.next().await.unwrap().unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(10)
        .unwrap();

    let mut rest = Vec::new();
    while let Some(piece) = body.next().await {
        rest.push(piece.is_ok());
    }
    assert_eq!(rest.last(), Some(&false));
}

/// A file on a disk is as little trusted as an upload.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_on_a_mounted_disk_never_runs_in_the_shell() {
    let world = World::new().await;
    for name in ["page.html", "drawing.svg"] {
        std::fs::write(world.path.join(name), b"<script>alert(1)</script>").unwrap();
    }
    world.scan().await;

    for name in ["page.html", "drawing.svg"] {
        let path = format!("{}?disposition=inline", content(world.node(name).await));
        for range in [&[][..], &[("range", "bytes=0-3")]] {
            let (status, headers, _) = world.send(Method::GET, &path, range).await;
            assert!(status.is_success(), "{name}: {status}");
            let shown = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
            assert!(shown.starts_with("attachment;"), "{name}: {shown}");
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
            assert!(
                policy.starts_with("sandbox; default-src 'none'"),
                "{policy}"
            );
            assert_eq!(headers["cross-origin-resource-policy"], "same-origin");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_film_ends_at_the_next_range_once_its_folder_or_the_right_to_see_it_is_gone() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let path = content(song);
    let guest = member(world.db.db(), world.household, "member").await;
    let shared = || {
        let file = ObjectRef::new("files/file", song);
        vec![(file, "viewer", account_of(&guest))]
    };
    let mut tx = common::begin(world.db.db(), world.household).await;
    grant(&mut tx, &world.owner, shared()).await;
    tx.commit().await.unwrap();
    let (first, next) = ([("range", "bytes=0-1")], [("range", "bytes=2-3")]);
    for person in [&guest, &world.owner] {
        let (status, _, _) = world.send_as(person, Method::GET, &path, &first).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    }

    let mut tx = common::begin(world.db.db(), world.household).await;
    revoke(&mut tx, &world.owner, shared()).await;
    tx.commit().await.unwrap();
    let (status, _, _) = world.send_as(&guest, Method::GET, &path, &next).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    world.detach().await;
    let (status, _, _) = world.send(Method::GET, &path, &next).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    world.detached().await;
    let (status, _, _) = world.send(Method::GET, &path, &next).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn attaching_opening_and_detaching_change_nothing_on_the_disk() {
    let world = World::new().await;
    assert_eq!(state_of(&world.path), world.untouched, "after attaching");

    let song = world.node("album/song.txt").await;
    let (status, _, body) = world.send(Method::GET, &content(song), &[]).await;
    assert_eq!((status, body.as_ref()), (StatusCode::OK, &b"song"[..]));
    let dav = "/dav/files/home/Media/album/song.txt";
    let (status, _, _) = world.send(Method::GET, dav, &[]).await;
    assert_eq!(status, StatusCode::OK);
    world.tool(&world.owner, song).await.unwrap();
    assert_eq!(state_of(&world.path), world.untouched, "after opening");

    world.detach().await;
    world.detached().await;
    assert_eq!(state_of(&world.path), world.untouched, "after detaching");
}

/// The folder the mount appears as.
async fn mounted_as(world: &World) -> Uuid {
    let mut tx = common::begin(world.db.db(), world.household).await;
    let folder = sqlx::query_scalar("SELECT folder_id FROM m_files.mounts WHERE id = $1")
        .bind(world.mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    folder
}

/// The entries of the ZIP of the folder the mount is in, as `person` gets it.
async fn archive(world: &World, person: &Principal) -> Vec<(String, Vec<u8>)> {
    let folder = mounted_as(world).await;
    let path = format!("/api/files/v1/folders/{folder}/archive");
    let (status, _, body) = world.send_as(person, Method::GET, &path, &[]).await;
    if status != StatusCode::OK {
        assert_eq!(status, StatusCode::NOT_FOUND);
        return Vec::new();
    }
    let mut zip = ZipFileReader::new(Cursor::new(body)).await.unwrap();
    let count = zip.file().entries().len();
    let mut entries = Vec::new();
    for index in 0..count {
        let mut reader = zip.reader_with_entry(index).await.unwrap();
        let name = reader.entry().filename().as_str().unwrap().to_owned();
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        entries.push((name, bytes));
    }
    entries
}

fn entry<'a>(entries: &'a [(String, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    entries
        .iter()
        .find(|(found, _)| found == name)
        .map(|(_, bytes)| bytes.as_slice())
}

#[tokio::test(flavor = "multi_thread")]
async fn archive_reads_external_file_via_opener() {
    let world = World::new().await;
    // The archive holds what is on the disk now.
    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();

    let entries = archive(&world, &world.owner).await;

    assert_eq!(entry(&entries, "album/song.txt"), Some(&b"longer song"[..]));
    assert_eq!(entry(&entries, "_stube-skipped.txt"), None);
    for stranger in world.strangers().await {
        assert_eq!(archive(&world, &stranger).await, Vec::new());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn archive_lists_external_open_failures() {
    let world = World::new().await;
    let song = world.path.join("album/song.txt");
    let outside = world.path.with_file_name("outside.txt");
    std::fs::rename(&song, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &song).unwrap();
    let left_out = Some(&b"album/song.txt\n"[..]);

    let entries = archive(&world, &world.owner).await;
    assert_eq!(entry(&entries, "album/song.txt"), None);
    assert_eq!(entry(&entries, "_stube-skipped.txt"), left_out);

    std::fs::rename(&world.path, world.path.with_file_name("gone")).unwrap();
    let entries = archive(&world, &world.owner).await;
    assert_eq!(entry(&entries, "_stube-skipped.txt"), left_out);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_links_archive_leaves_mounted_files_out() {
    let world = World::new().await;
    let folder = mounted_as(&world).await;
    let id = Uuid::now_v7();
    common::link_to_folder(world.db.db(), &world.owner, id, folder).await;
    let link = share_link(&world, id);

    let entries = archive(&world, &link).await;

    assert_eq!(entry(&entries, "album/song.txt"), None);
    assert_eq!(
        entry(&entries, "_stube-skipped.txt"),
        Some(&b"album/song.txt\n"[..])
    );
}

/// A folder in the owner's home, outside the mount.
async fn plain_folder(world: &World, name: &str) -> Uuid {
    let (space, root) = home(&world.ctx, &world.owner).await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    let folder = common::linked_folder(&mut tx, &world.owner, space, root, name).await;
    tx.commit().await.unwrap();
    folder
}

/// Asks to copy `node` into `parent`.
async fn copy(
    world: &World,
    person: &Principal,
    node: Uuid,
    parent: Uuid,
) -> (StatusCode, serde_json::Value) {
    let app = app_with_tokens(&world.db, world.ctx.clone(), &[(OWNER, person.clone())]);
    let body = serde_json::json!({"parent": format!("stube:files:folder:{parent}")}).to_string();
    let key = format!("\"{}\"", Uuid::now_v7());
    let key = [
        ("idempotency-key", key.as_str()),
        ("content-type", "application/json"),
    ];
    let path = format!("/api/files/v1/nodes/{node}/copy");
    let (status, _, body) =
        send(app, Method::POST, &path, OWNER, &key, Some(body.as_bytes())).await;
    (status, serde_json::from_slice(&body).unwrap())
}

/// Every file below `folder` with its bytes; `None` for one that is not a managed file.
async fn copied(world: &World, folder: Uuid) -> Vec<(String, Option<String>)> {
    let mut tx = common::begin(world.db.db(), world.household).await;
    let files: Vec<(Uuid, String, String)> = sqlx::query_as(
        "WITH RECURSIVE tree AS ( \
           SELECT id, kind, origin, ''::text AS path FROM m_files.nodes WHERE id = $1 \
           UNION ALL \
           SELECT n.id, n.kind, n.origin, tree.path || '/' || n.name FROM m_files.nodes n \
             JOIN tree ON n.parent_id = tree.id) \
         SELECT id, path, origin FROM tree WHERE kind = 'file'",
    )
    .bind(folder)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let mut read = Vec::new();
    for (id, path, origin) in files {
        let (_, _, body) = world.send(Method::GET, &content(id), &[]).await;
        let text = String::from_utf8(body.to_vec()).unwrap();
        read.push((path, (origin == "managed").then_some(text)));
    }
    read.sort();
    read
}

fn listed(files: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), Some((*text).to_owned())))
        .collect()
}

/// The one queued copy, and the job's scope.
fn queued(world: &World) -> (stube_files::copy::CopyPayload, TxScope) {
    let jobs = world.jobs.of_kind("files.copy-tree");
    assert_eq!(jobs.len(), 1);
    (
        serde_json::from_str(&jobs[0].payload).unwrap(),
        TxScope::for_job(world.household, "files.copy-tree"),
    )
}

/// How many blobs the household holds.
async fn stored(world: &World) -> i64 {
    let mut tx = common::begin(world.db.db(), world.household).await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM core.blobs WHERE household_id = core.current_household()",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn finish(world: &World) -> Uuid {
    let (payload, scope) = queued(world);
    while !stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap()
    {}
    payload.target
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_external_into_home_creates_blob() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let target = plain_folder(&world, "Mine").await;
    // The copy holds what is on the disk now.
    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();

    let (status, copy) = copy(&world, &world.owner, song, target).await;

    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["origin"], "managed");
    assert_eq!(copy["size"], 11);
    std::fs::remove_file(world.path.join("album/song.txt")).unwrap();
    let expected = listed(&[("/song.txt", "longer song")]);
    assert_eq!(copied(&world, target).await, expected);
}

/// Music tells by the hash whether a song from before its migration 0007 lies on a mount.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_file_that_files_stores_names_a_hash() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let target = plain_folder(&world, "Mine").await;
    let (status, copy) = copy(&world, &world.owner, song, target).await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let stored: GlobalId = copy["id"].as_str().unwrap().parse().unwrap();
    let mounted = GlobalId::from_parts("files", "file", song).unwrap();

    let stored = world.open_for_a_job(&stored).await.unwrap();
    let mounted = world.open_for_a_job(&mounted).await.unwrap();

    assert!(stored.meta.hash.is_some());
    assert!(mounted.meta.hash.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_cannot_see_a_mounted_file_copies_none_of_it() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    for stranger in world.strangers().await {
        let (_, root) = home(&world.ctx, &stranger).await;
        for node in [song, mounted_as(&world).await] {
            let (status, problem) = copy(&world, &stranger, node, root).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
        }
    }
    let target = plain_folder(&world, "Mine").await;
    let link = world.link(song).await;
    let (status, _) = copy(&world, &link, song, target).await;
    assert!(status.is_client_error(), "{status}");
    assert_eq!(copied(&world, target).await, listed(&[]));
    assert_eq!(stored(&world).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mounted_file_that_cannot_be_read_is_not_copied() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let target = plain_folder(&world, "Mine").await;
    std::fs::rename(&world.path, world.path.with_file_name("gone")).unwrap();

    let (status, problem) = copy(&world, &world.owner, song, target).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{problem}");
    assert_eq!(copied(&world, target).await, listed(&[]));
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_folder_with_external_descendant_uses_safe_opener() {
    let world = World::new().await;
    let secret = world.path.with_file_name("outside");
    std::fs::create_dir(&secret).unwrap();
    std::fs::write(secret.join("song.txt"), b"secret").unwrap();
    for (name, text) in [("B.txt", "big"), ("b.txt", "small"), (" edge ", "edge")] {
        std::fs::write(world.path.join(name), text).unwrap();
    }
    stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, None)
        .await
        .unwrap();
    std::fs::rename(world.path.join("album"), world.path.with_file_name("old")).unwrap();
    std::os::unix::fs::symlink(&secret, world.path.join("album")).unwrap();
    let target = plain_folder(&world, "Mine").await;

    let (status, answer) = copy(&world, &world.owner, mounted_as(&world).await, target).await;

    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    let folder = finish(&world).await;
    let mut found = copied(&world, folder).await;
    let renamed: Vec<_> = found
        .extract_if(.., |(path, _)| path.to_lowercase().starts_with("/b"))
        .collect();
    let texts: std::collections::BTreeSet<_> = renamed.into_iter().map(|(_, text)| text).collect();
    assert_eq!(
        texts,
        [Some("big".to_owned()), Some("small".to_owned())].into()
    );
    let expected = listed(&[
        ("/_stube-skipped.txt", "album/song.txt: could not be read\n"),
        ("/edge", "edge"),
    ]);
    assert_eq!(found, expected);
    // The job may run again after it finished.
    finish(&world).await;
    assert_eq!(copied(&world, folder).await.len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_ends_when_there_is_no_room_for_the_list_of_what_it_left_out() {
    let world = World::with_storage(|db| Storage::with_household_quota(db, 4)).await;
    std::fs::write(world.path.join("big.txt"), b"does not fit").unwrap();
    world.scan().await;
    let (target, media) = (plain_folder(&world, "Mine").await, mounted_as(&world).await);

    let (status, answer) = copy(&world, &world.owner, media, target).await;

    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    let folder = finish(&world).await;
    let expected = listed(&[("/album/song.txt", "song")]);
    assert_eq!(copied(&world, folder).await, expected);
    // The job may run again after it finished.
    finish(&world).await;
    assert_eq!(copied(&world, folder).await, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn webdav_says_when_there_is_no_room_for_the_list_of_what_a_copy_left_out() {
    let world = World::with_storage(|db| Storage::with_household_quota(db, 4)).await;
    std::fs::write(world.path.join("big.txt"), b"does not fit").unwrap();
    world.scan().await;
    let target = plain_folder(&world, "Mine").await;
    let headers = [
        ("host", "files.test"),
        ("destination", "http://files.test/dav/files/home/Mine/Media"),
    ];

    let method = Method::from_bytes(b"COPY").unwrap();
    let (status, _, body) = world.send(method, "/dav/files/home/Media", &headers).await;

    assert_eq!(status, StatusCode::MULTI_STATUS);
    let body = String::from_utf8_lossy(&body);
    assert!(body.contains("507"), "{body}");
    let expected = listed(&[("/Media/album/song.txt", "song")]);
    assert_eq!(copied(&world, target).await, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_leaves_what_it_has_not_read_to_the_next_step() {
    let world = World::new().await;
    for name in ["a.txt", "b.txt"] {
        std::fs::write(world.path.join(name), name).unwrap();
    }
    world.scan().await;
    let target = plain_folder(&world, "Mine").await;
    let (status, answer) = copy(&world, &world.owner, mounted_as(&world).await, target).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    let (payload, scope) = queued(&world);

    let mut read = Vec::new();
    while !stube_files::copy::step_within(&world.ctx, &scope, &payload, 1)
        .await
        .unwrap()
    {
        read.push(stored(&world).await);
    }

    assert_eq!(read, [1, 2, 3], "one file in each step");
    let expected = listed(&[
        ("/a.txt", "a.txt"),
        ("/album/song.txt", "song"),
        ("/b.txt", "b.txt"),
    ]);
    assert_eq!(copied(&world, payload.target).await, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_copy_reads_nothing_for_someone_who_lost_access() {
    let world = World::new().await;
    let folder = mounted_as(&world).await;
    let bob = member(world.db.db(), world.household, "member").await;
    let (_, target) = home(&world.ctx, &bob).await;
    let viewer = vec![(
        ObjectRef::new("files/folder", folder),
        "viewer",
        account_of(&bob),
    )];
    let mut tx = common::begin(world.db.db(), world.household).await;
    grant(&mut tx, &world.owner, viewer.clone()).await;
    tx.commit().await.unwrap();
    let (status, answer) = copy(&world, &bob, folder, target).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    let (payload, scope) = queued(&world);
    // The folder is copied first; the file in it is in the second batch.
    assert!(
        !stube_files::copy::step(&world.ctx, &scope, &payload)
            .await
            .unwrap()
    );
    let mut tx = common::begin(world.db.db(), world.household).await;
    revoke(&mut tx, &world.owner, viewer).await;
    tx.commit().await.unwrap();

    let refused = stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap_err();

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(stored(&world).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn webdav_copies_a_mounted_file_and_folder() {
    let world = World::new().await;
    let target = plain_folder(&world, "Mine").await;
    let copy = async |from: &str, to: &str, overwrite: &str| {
        let to = format!("http://files.test/dav/files/home/Mine/{to}");
        let headers = [
            ("host", "files.test"),
            ("destination", to.as_str()),
            ("overwrite", overwrite),
        ];
        let from = format!("/dav/files/home/Media/{from}");
        let method = Method::from_bytes(b"COPY").unwrap();
        world.send(method, &from, &headers).await.0
    };

    assert_eq!(
        copy("album/song.txt", "a.txt", "F").await,
        StatusCode::CREATED
    );
    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();
    let refused = copy("album/song.txt", "a.txt", "F").await;
    assert_eq!(refused, StatusCode::PRECONDITION_FAILED);
    assert_eq!(copied(&world, target).await, listed(&[("/a.txt", "song")]));
    let replaced = copy("album/song.txt", "a.txt", "T").await;
    assert_eq!(replaced, StatusCode::NO_CONTENT);
    assert_eq!(copy("album", "b", "F").await, StatusCode::CREATED);

    let mut found = copied(&world, target).await;
    found.retain(|(_, text)| text.as_deref() == Some("longer song"));
    let expected = listed(&[("/a.txt", "longer song"), ("/b/song.txt", "longer song")]);
    assert_eq!(found, expected);

    let song = world.path.join("album/song.txt");
    std::fs::remove_file(&song).unwrap();
    std::os::unix::fs::symlink(world.path.with_file_name("outside"), &song).unwrap();
    assert_eq!(copy("album", "c", "F").await, StatusCode::CREATED);
    let mut found = copied(&world, target).await;
    found.retain(|(path, text)| path.starts_with("/c/") && text.is_some());
    let expected = listed(&[("/c/_stube-skipped.txt", "song.txt: could not be read\n")]);
    assert_eq!(found, expected);
}
