//! `WebDAV` read methods (files tasks 21.1 to 21.3, design D13): the `/dav/files/` layout,
//! `OPTIONS`, `PROPFIND` and `GET`/`HEAD`.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use base64::Engine as _;
use common::{
    FakeBlobs, OnePassword, app_with_authenticators, app_with_tokens_and_passwords, call,
    context_with_section, file_with_content, household, linked_folder, member, migrated, request,
    send, send_raw, tokens,
};
use http::{Method, StatusCode, header};
use serde_json::json;
use stube_db::testing::TestDb;
use stube_files::mounts::{self, AttachRequest};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{HouseholdId, Jti, ModuleCtx, Principal};
use tempfile::TempDir;
use uuid::Uuid;

const OWNER: &str = "owner-token";
const GUEST: &str = "guest-token";
const LINK: &str = "link-token";

/// The `DAV:propfind` body asking for every property.
const ALLPROP: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
     <D:propfind xmlns:D=\"DAV:\"><D:allprop/></D:propfind>";

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    guest: Principal,
    link: Principal,
    ctx: ModuleCtx,
    space: Uuid,
    root: Uuid,
    blobs: Arc<FakeBlobs>,
    _dir: TempDir,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let guest = member(db.db(), household, "guest").await;
        let link = Principal::mint_link(
            "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
                .parse()
                .unwrap(),
            household,
            Jti::new("link"),
            ["files:read"].into_iter().collect(),
        );
        let dir = TempDir::new().unwrap();
        let media = dir.path().canonicalize().unwrap();
        let section = json!({
            "external_mounts": {
                "media": {"path": media, "read_only": true, "households": ["*"]}
            }
        });
        let blobs = Arc::new(FakeBlobs::default());
        let ctx = context_with_section(db.db(), blobs.clone(), section);
        let (space, root) = common::home(&ctx, &owner).await;
        Self {
            db,
            household,
            owner,
            guest,
            link,
            ctx,
            space,
            root,
            blobs,
            _dir: dir,
        }
    }

    /// The app with a bearer token per person and an app password for the owner.
    fn app(&self) -> axum::Router {
        app_with_tokens_and_passwords(
            &self.db,
            self.ctx.clone(),
            &[
                (OWNER, self.owner.clone()),
                (GUEST, self.guest.clone()),
                (LINK, self.link.clone()),
            ],
            Arc::new(OnePassword {
                username: "owner".to_owned(),
                password: "app-password".to_owned(),
                principal: self.owner.clone(),
            }),
        )
    }

    /// A managed folder `name` below the home root.
    async fn folder(&self, name: &str) -> Uuid {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let id = linked_folder(&mut tx, &self.owner, self.space, self.root, name).await;
        tx.commit().await.unwrap();
        id
    }

    /// A managed file `name` below `parent`, with `bytes` as its content.
    async fn file(&self, parent: Uuid, name: &str, bytes: &[u8]) -> Uuid {
        let mut hash = [0_u8; 32];
        hash[..bytes.len().min(32)].copy_from_slice(&bytes[..bytes.len().min(32)]);
        hash[31] = u8::try_from(bytes.len()).unwrap_or_default();
        let hash = self.blobs.store(hash, bytes, Some("text/plain"));
        let mut tx = common::begin(self.db.db(), self.household).await;
        let id = file_with_content(
            &mut tx,
            self.space,
            parent,
            name,
            &hash,
            Some("text/plain"),
            i64::try_from(bytes.len()).unwrap(),
        )
        .await;
        grant_parent(&mut tx, &self.owner, id, parent).await;
        tx.commit().await.unwrap();
        id
    }

    /// A dead property `DAV:name` stored for `node`, as an earlier `PROPPATCH` left it.
    async fn stored_property(&self, node: Uuid, name: &str, value: &str) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "INSERT INTO m_files.dav_props (household_id, node_id, namespace, name, value) \
             VALUES (core.current_household(), $1, 'DAV:', $2, $3)",
        )
        .bind(node)
        .bind(name)
        .bind(value)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Attaches the configured `media` mount to the home root; returns the mount folder.
    async fn attach_media(&self) -> (Uuid, Uuid) {
        let request = AttachRequest {
            config_id: "media".to_owned(),
            parent: format!("stube:files:folder:{}", self.root),
            name: "Media".to_owned(),
        };
        let item = mounts::attach(&self.ctx, &self.owner, request)
            .await
            .unwrap();
        let folder = item.folder.rsplit(':').next().unwrap().parse().unwrap();
        let mount = item.id.rsplit(':').next().unwrap().parse().unwrap();
        (mount, folder)
    }

    /// An external child `name` below the mount folder.
    async fn external(&self, mount: Uuid, folder: Uuid, name: &str, size: i64) -> Uuid {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
               name_key, origin, mount_id, ext_path, size) \
             VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'external', $6, $4, $7)",
        )
        .bind(id)
        .bind(self.space)
        .bind(folder)
        .bind(name)
        .bind(stube_files::names::name_key(name))
        .bind(mount)
        .bind(size)
        .execute(tx.conn())
        .await
        .unwrap();
        grant_parent(&mut tx, &self.owner, id, folder).await;
        tx.commit().await.unwrap();
        id
    }

    /// `PROPFIND path` with `depth`, as the owner.
    async fn propfind(&self, path: &str, depth: &str) -> (StatusCode, String) {
        self.propfind_body(path, Some(depth), ALLPROP).await
    }

    /// `PROPFIND path` with `depth` (omitted when `None`) and `body`.
    async fn propfind_body(
        &self,
        path: &str,
        depth: Option<&str>,
        body: &str,
    ) -> (StatusCode, String) {
        let mut headers = vec![("content-type", "application/xml")];
        if let Some(depth) = depth {
            headers.push(("depth", depth));
        }
        let (status, _, body) = send(
            self.app(),
            propfind(),
            path,
            OWNER,
            &headers,
            Some(body.as_bytes()),
        )
        .await;
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// The REST `ETag` of node `id`.
    async fn rest_etag(&self, id: Uuid) -> String {
        let (status, headers, _) = request(
            self.app(),
            Method::GET,
            &format!("/api/files/v1/nodes/{id}"),
            OWNER,
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        headers[header::ETAG].to_str().unwrap().to_owned()
    }

    /// The `ETag` the REST download of `id` answers.
    async fn content_etag(&self, id: Uuid) -> String {
        let (status, headers, _) = send(
            self.app(),
            Method::GET,
            &format!("/api/files/v1/files/{id}/content"),
            OWNER,
            &[],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        headers[header::ETAG].to_str().unwrap().to_owned()
    }

    /// The `stube:id` a depth-0 `PROPFIND` reports for `path`.
    async fn stube_id(&self, path: &str) -> String {
        let (status, body) = self.propfind(path, "0").await;
        assert_eq!(status, StatusCode::MULTI_STATUS, "{path}: {body}");
        let xml = body.replace("&quot;", "\"");
        let element = xml
            .split("<x:id xmlns:x=\"https://stube.dev/ns\">")
            .nth(1)
            .unwrap();
        element[..element.find("</x:id>").unwrap()].to_owned()
    }
}

/// Grants the `parent` tuple of `id` below `parent`.
async fn grant_parent(tx: &mut stube_sdk::HouseholdTx, actor: &Principal, id: Uuid, parent: Uuid) {
    common::grant(
        tx,
        actor,
        vec![(
            stube_sdk::authz::ObjectRef::new("files/file", id),
            "parent",
            stube_sdk::authz::SubjectRef::new("files/folder", parent),
        )],
    )
    .await;
}

/// `PROPFIND`, which `http::Method` does not name.
fn propfind() -> Method {
    Method::from_bytes(b"PROPFIND").unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn options_advertises_dav_1_2_and_ms_author_via() {
    let world = World::new().await;

    let (status, headers, _) =
        request(world.app(), Method::OPTIONS, "/dav/files/", OWNER, &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["dav"], "1, 2");
    assert_eq!(headers["ms-author-via"], "DAV");
    let allow = headers["allow"].to_str().unwrap();
    for method in ["OPTIONS", "PROPFIND", "GET", "HEAD"] {
        assert!(allow.contains(method), "{method} missing in {allow}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_app_password_is_401_with_basic_and_bearer_challenges() {
    let world = World::new().await;
    let wrong = base64::engine::general_purpose::STANDARD.encode("owner:wrong");

    let (status, headers, _) = send_raw(
        world.app(),
        propfind(),
        "/dav/files/",
        &[("authorization", &format!("Basic {wrong}"))],
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let challenges: Vec<String> = headers
        .get_all(header::WWW_AUTHENTICATE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    assert!(
        challenges
            .iter()
            .any(|challenge| challenge.starts_with("Basic realm=\"stube\"")),
        "{challenges:?}"
    );
    assert!(
        challenges
            .iter()
            .any(|challenge| challenge == "Bearer error=\"invalid_token\""),
        "{challenges:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn link_principal_on_dav_route_is_403() {
    let world = World::new().await;

    for method in [propfind(), Method::OPTIONS] {
        let (status, _, body) = send(
            world.app(),
            method.clone(),
            "/dav/files/",
            LINK,
            &[("depth", "0")],
            Some(ALLPROP.as_bytes()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method}: {body:?}");
        assert!(body.is_empty(), "{method}: a raw route answers no body");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn depth_1_lists_visible_children_with_rest_etags() {
    let world = World::new().await;
    let folder = world.folder("Docs").await;
    let nested = {
        let mut tx = common::begin(world.db.db(), world.household).await;
        let id = linked_folder(&mut tx, &world.owner, world.space, folder, "Nested").await;
        tx.commit().await.unwrap();
        id
    };
    let a = world.file(folder, "a.txt", b"alpha").await;
    let b = world.file(folder, "b.txt", b"beta").await;

    let (status, body) = world.propfind("/dav/files/home/Docs/", "1").await;

    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
    let xml = body.replace("&quot;", "\"");
    for href in [
        "/dav/files/home/Docs/".to_owned(),
        // A listed folder's href is the one its own PROPFIND answers.
        "/dav/files/home/Docs/Nested/".to_owned(),
        "/dav/files/home/Docs/a.txt".to_owned(),
        "/dav/files/home/Docs/b.txt".to_owned(),
    ] {
        assert!(
            xml.contains(&format!("<D:href>{href}</D:href>")),
            "{href} missing in {xml}"
        );
    }
    for id in [a, b] {
        let etag = world.content_etag(id).await;
        assert!(
            xml.contains(&format!("<D:getetag>{etag}</D:getetag>")),
            "{etag} missing in {xml}"
        );
    }
    let (status, direct) = world.propfind("/dav/files/home/Docs/Nested/", "0").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{direct}");
    assert!(direct.contains("/dav/files/home/Docs/Nested/"), "{direct}");
    assert_eq!(
        world.stube_id("/dav/files/home/Docs/Nested/").await,
        format!("stube:files:folder:{nested}")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn file_getetag_survives_a_rename() {
    let world = World::new().await;
    let id = world.file(world.root, "note.txt", b"hello").await;
    let (_, before) = world.propfind("/dav/files/home/note.txt", "0").await;
    let etag = world.content_etag(id).await;
    assert!(
        before
            .replace("&quot;", "\"")
            .contains(&format!("<D:getetag>{etag}</D:getetag>")),
        "{before}"
    );

    // A rename bumps the metadata version but not the content, so the validator a client
    // took from PROPFIND still passes `If-Match` on `GET`.
    let version = world.rest_etag(id).await;
    let (status, _, body) = send(
        world.app(),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{id}"),
        OWNER,
        &[("if-match", &version), ("content-type", "application/json")],
        Some(br#"{"name":"renamed.txt"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    let (status, after) = world.propfind("/dav/files/home/renamed.txt", "0").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{after}");
    assert!(
        after
            .replace("&quot;", "\"")
            .contains(&format!("<D:getetag>{etag}</D:getetag>")),
        "{after}"
    );
    let (status, _, _) = send(
        world.app(),
        Method::GET,
        "/dav/files/home/renamed.txt",
        OWNER,
        &[("if-match", &etag)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn depth_infinity_is_403_propfind_finite_depth() {
    let world = World::new().await;

    let (status, body) = world.propfind("/dav/files/home/", "infinity").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("propfind-finite-depth"), "{body}");

    // An omitted depth means infinity (RFC 4918 §9.1), and an unreadable one is invalid.
    let (status, body) = world.propfind_body("/dav/files/home/", None, ALLPROP).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = world.propfind("/dav/files/home/", "two").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_propfind_is_400() {
    let world = World::new().await;

    for body in [
        "not xml",
        "<?xml version=\"1.0\"?><D:propfind xmlns:D=\"DAV:\"><D:allprop/></D:propfind><oops>",
    ] {
        let (status, _) = world
            .propfind_body("/dav/files/home/", Some("0"), body)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn propfind_on_invisible_space_is_404() {
    let world = World::new().await;
    let (status, space) = call(
        world.app(),
        Method::POST,
        "/api/files/v1/spaces",
        OWNER,
        None,
        Some(&json!({"name": "Family", "audience": "members", "role": "viewer"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{space}");

    // The guest is excluded from a members-only space, so it does not exist for them.
    let (status, _, body) = send(
        world.app(),
        propfind(),
        "/dav/files/spaces/Family/",
        GUEST,
        &[("depth", "0"), ("content-type", "application/xml")],
        Some(ALLPROP.as_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.is_empty(), "a raw route answers no body");

    let (status, body) = world.propfind("/dav/files/spaces/Family/", "0").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
    // Space names match case-insensitively, like managed siblings.
    let (status, body) = world.propfind("/dav/files/spaces/family/", "0").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
    assert!(body.contains("/dav/files/spaces/Family/"), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_with_more_than_a_thousand_children_lists() {
    let world = World::new().await;
    let folder = world.folder("Big").await;
    {
        let mut tx = common::begin(world.db.db(), world.household).await;
        for index in 0..1001 {
            common::file(&mut tx, world.space, folder, &format!("f{index}")).await;
        }
        tx.commit().await.unwrap();
    }

    // The children are not visible to the owner (no tuples), but the batch check must
    // cover them all rather than fail above the authorization service's batch size.
    let (status, body) = world.propfind("/dav/files/home/Big/", "1").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
    assert!(
        body.contains("<D:href>/dav/files/home/Big/</D:href>"),
        "{body}"
    );

    // A depth-0 request does not enumerate the children at all.
    let (status, body) = world.propfind("/dav/files/home/Big/", "0").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn stored_dead_property_is_read_in_all_modes() {
    let world = World::new().await;
    let folder = world.folder("Props").await;
    {
        let mut tx = common::begin(world.db.db(), world.household).await;
        sqlx::query(
            "INSERT INTO m_files.dav_props (household_id, node_id, namespace, name, value) \
             VALUES (core.current_household(), $1, 'urn:example', 'color', 'blue')",
        )
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let property = "<x:color xmlns:x=\"urn:example\"/>";

    let (status, allprop) = world.propfind("/dav/files/home/Props/", "0").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{allprop}");
    assert!(
        allprop.contains("<x:color xmlns:x=\"urn:example\">blue</x:color>"),
        "{allprop}"
    );

    let propname = "<?xml version=\"1.0\"?><D:propfind xmlns:D=\"DAV:\"><D:propname/></D:propfind>";
    let (status, names) = world
        .propfind_body("/dav/files/home/Props/", Some("0"), propname)
        .await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{names}");
    assert!(
        names.contains("<x:color xmlns:x=\"urn:example\"/>"),
        "{names}"
    );

    let prop = format!(
        "<?xml version=\"1.0\"?><D:propfind xmlns:D=\"DAV:\"><D:prop>{property}</D:prop></D:propfind>"
    );
    let (status, values) = world
        .propfind_body("/dav/files/home/Props/", Some("0"), &prop)
        .await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{values}");
    assert!(
        values.contains("<x:color xmlns:x=\"urn:example\">blue</x:color>"),
        "{values}"
    );

    let unknown = "<?xml version=\"1.0\"?><D:propfind xmlns:D=\"DAV:\">\
         <D:prop><x:missing xmlns:x=\"urn:example\"/></D:prop></D:propfind>";
    let (status, missing) = world
        .propfind_body("/dav/files/home/Props/", Some("0"), unknown)
        .await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{missing}");
    assert!(missing.contains("404"), "{missing}");
}

#[tokio::test(flavor = "multi_thread")]
async fn external_siblings_differing_in_case_resolve_separately() {
    let world = World::new().await;
    let (mount, folder) = world.attach_media().await;
    let upper = world.external(mount, folder, "A.txt", 1).await;
    let lower = world.external(mount, folder, "a.txt", 2).await;

    let upper_id = world.stube_id("/dav/files/home/Media/A.txt").await;
    let lower_id = world.stube_id("/dav/files/home/Media/a.txt").await;

    assert_eq!(upper_id, format!("stube:files:file:{upper}"));
    assert_eq!(lower_id, format!("stube:files:file:{lower}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn root_lists_home_with_its_properties() {
    let world = World::new().await;

    let (status, body) = world.propfind("/dav/files/", "1").await;
    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
    let xml = body.replace("&quot;", "\"");
    assert!(xml.contains("<D:href>/dav/files/home/</D:href>"), "{xml}");
    assert!(xml.contains("<D:href>/dav/files/spaces/</D:href>"), "{xml}");

    // The synthetic `home` entry carries the home root's properties, as a direct
    // PROPFIND on it does.
    let direct = world.stube_id("/dav/files/home/").await;
    assert!(
        xml.contains(&format!(
            "<x:id xmlns:x=\"https://stube.dev/ns\">{direct}</x:id>"
        )),
        "{xml}"
    );
    assert!(xml.contains("<D:getetag>"), "{xml}");
}

#[tokio::test(flavor = "multi_thread")]
async fn dav_get_range_matches_rest_range() {
    let world = World::new().await;
    let id = world.file(world.root, "note.txt", b"hello webdav").await;

    let range = [("range", "bytes=2-5")];
    let (rest_status, rest_headers, rest_body) = send(
        world.app(),
        Method::GET,
        &format!("/api/files/v1/files/{id}/content"),
        OWNER,
        &range,
        None,
    )
    .await;
    let (dav_status, dav_headers, dav_body) = send(
        world.app(),
        Method::GET,
        "/dav/files/home/note.txt",
        OWNER,
        &range,
        None,
    )
    .await;

    assert_eq!(rest_status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(dav_status, rest_status);
    assert_eq!(dav_body, rest_body);
    assert_eq!(
        dav_headers[header::CONTENT_RANGE],
        rest_headers[header::CONTENT_RANGE]
    );
    assert_eq!(
        dav_headers[header::CONTENT_TYPE],
        rest_headers[header::CONTENT_TYPE]
    );

    // `HEAD` answers the headers of the full download and no body.
    let (head_status, head_headers, head_body) = send(
        world.app(),
        Method::HEAD,
        "/dav/files/home/note.txt",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(head_status, StatusCode::OK);
    assert!(head_body.is_empty());
    assert_eq!(head_headers[header::CONTENT_LENGTH], "12");

    // An unsatisfiable range keeps the representation length on both routes.
    let beyond = [("range", "bytes=99-200")];
    let (rest_status, rest_headers, _) = send(
        world.app(),
        Method::GET,
        &format!("/api/files/v1/files/{id}/content"),
        OWNER,
        &beyond,
        None,
    )
    .await;
    let (dav_status, dav_headers, dav_body) = send(
        world.app(),
        Method::GET,
        "/dav/files/home/note.txt",
        OWNER,
        &beyond,
        None,
    )
    .await;
    assert_eq!(rest_status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(dav_status, rest_status);
    assert!(dav_body.is_empty(), "a raw route answers no problem body");
    assert_eq!(
        dav_headers[header::CONTENT_RANGE],
        rest_headers[header::CONTENT_RANGE]
    );
    assert_eq!(dav_headers[header::CONTENT_RANGE], "bytes */12");
}

#[tokio::test(flavor = "multi_thread")]
async fn collection_get_is_405_with_allow() {
    let world = World::new().await;
    world.folder("Docs").await;

    let (status, headers, body) = send(
        world.app(),
        Method::GET,
        "/dav/files/home/Docs/",
        OWNER,
        &[],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(body.is_empty());
    let allow = headers["allow"].to_str().unwrap();
    assert!(allow.contains("PROPFIND"), "{allow}");
}

#[tokio::test(flavor = "multi_thread")]
async fn dav_on_disabled_module_is_404() {
    let world = World::new().await;
    let modules: Arc<dyn HouseholdModules> = Arc::new(common::NoModules);
    let app = app_with_authenticators(
        &world.db,
        world.ctx.clone(),
        Arc::new(tokens(&[(OWNER, world.owner.clone())])),
        Arc::new(common::NoAppPasswords),
        modules,
    );

    let (status, headers, body) = send(
        app,
        propfind(),
        "/dav/files/",
        OWNER,
        &[("depth", "0")],
        Some(ALLPROP.as_bytes()),
    )
    .await;

    // A protocol route answers a bare 404: the module looks uninstalled.
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.is_empty());
    assert!(headers.get(header::CONTENT_TYPE).is_none());
}

/// The `DAV:propfind` body a Mac network drive sends for the size of a volume.
const QUOTA: &str = "<?xml version=\"1.0\"?><D:propfind xmlns:D=\"DAV:\"><D:prop>\
     <D:quota-available-bytes/><D:quota-used-bytes/></D:prop></D:propfind>";

#[tokio::test]
async fn collections_answer_the_quota_properties_when_asked() {
    let world = World::new().await;
    world.file(world.root, "note.txt", b"hello").await;
    world.blobs.set_space(stube_sdk::StorageSpace::new(5, 1000));

    let (status, body) = world
        .propfind_body("/dav/files/home/", Some("0"), QUOTA)
        .await;
    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(
        body.contains("<D:quota-available-bytes>1000</D:quota-available-bytes>"),
        "{body}"
    );
    assert!(
        body.contains("<D:quota-used-bytes>5</D:quota-used-bytes>"),
        "{body}"
    );

    // RFC 4331 §3 keeps them out of `allprop`, and a file has none.
    let (_, all) = world.propfind("/dav/files/home/", "0").await;
    assert!(!all.contains("quota-"), "{all}");
    let (_, file) = world
        .propfind_body("/dav/files/home/note.txt", Some("0"), QUOTA)
        .await;
    assert!(file.contains("404"), "{file}");
    assert!(!file.contains(">1000<"), "{file}");

    // Somebody who may not see the folder learns nothing about it.
    let (status, hidden) = world
        .propfind_body("/dav/files/spaces/Family/", Some("0"), QUOTA)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!hidden.contains("quota-"), "{hidden}");
}

#[tokio::test]
async fn an_external_mount_answers_no_quota_properties() {
    let world = World::new().await;
    world.attach_media().await;
    world.blobs.set_space(stube_sdk::StorageSpace::new(5, 1000));

    let (status, body) = world
        .propfind_body("/dav/files/home/Media/", Some("0"), QUOTA)
        .await;

    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(!body.contains(">1000<"), "{body}");
    assert!(body.contains("404"), "{body}");
    // In a listing of its parent too.
    let (_, listing) = world
        .propfind_body("/dav/files/home/", Some("1"), QUOTA)
        .await;
    assert_eq!(listing.matches(">1000<").count(), 1, "{listing}");
}

#[tokio::test]
async fn a_failing_space_lookup_leaves_the_listing() {
    let world = World::new().await;
    world.file(world.root, "note.txt", b"hello").await;
    world.blobs.break_space();

    let (status, body) = world
        .propfind_body("/dav/files/home/", Some("1"), QUOTA)
        .await;

    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(body.contains("note.txt"), "{body}");
    assert!(body.contains("404"), "{body}");
}

#[tokio::test]
async fn space_is_looked_up_only_for_a_listed_managed_collection() {
    let world = World::new().await;
    world.file(world.root, "note.txt", b"hello").await;
    world.attach_media().await;

    for path in ["/dav/files/home/note.txt", "/dav/files/home/Media/"] {
        world.propfind_body(path, Some("0"), QUOTA).await;
    }
    assert_eq!(world.blobs.space_reads(), 0);
    world
        .propfind_body("/dav/files/home/", Some("0"), QUOTA)
        .await;
    assert_eq!(world.blobs.space_reads(), 1);
}

#[tokio::test]
async fn a_stored_property_cannot_stand_in_for_a_quota_figure() {
    let world = World::new().await;
    world
        .stored_property(world.root, "quota-used-bytes", "999")
        .await;
    world.blobs.set_space(stube_sdk::StorageSpace::new(5, 1000));

    let (_, body) = world
        .propfind_body("/dav/files/home/", Some("0"), QUOTA)
        .await;

    assert!(
        body.contains("<D:quota-used-bytes>5</D:quota-used-bytes>"),
        "{body}"
    );
    assert!(!body.contains(">999<"), "{body}");
}
