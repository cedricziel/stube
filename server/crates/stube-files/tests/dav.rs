//! `WebDAV` read methods (files tasks 21.1 to 21.3, design D13): the `/dav/files/` layout,
//! `OPTIONS`, `PROPFIND` and `GET`/`HEAD`.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use base64::Engine as _;
use common::{
    FakeBlobs, OnePassword, app_with_authenticators, app_with_tokens_and_passwords, call,
    context_with, file_with_content, household, linked_folder, member, migrated, request, send,
    send_raw, tokens,
};
use http::{Method, StatusCode, header};
use serde_json::json;
use stube_db::testing::TestDb;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use uuid::Uuid;

const OWNER: &str = "owner-token";
const GUEST: &str = "guest-token";

/// `PROPFIND`, which `http::Method` does not name.
fn propfind() -> Method {
    Method::from_bytes(b"PROPFIND").unwrap()
}

/// The `DAV:propfind` body asking for every property.
const ALLPROP: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
     <D:propfind xmlns:D=\"DAV:\"><D:allprop/></D:propfind>";

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    guest: Principal,
    ctx: ModuleCtx,
    space: Uuid,
    root: Uuid,
    blobs: Arc<FakeBlobs>,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let guest = member(db.db(), household, "guest").await;
        let blobs = Arc::new(FakeBlobs::default());
        let ctx = context_with(db.db(), blobs.clone());
        let (space, root) = common::home(&ctx, &owner).await;
        Self {
            db,
            household,
            owner,
            guest,
            ctx,
            space,
            root,
            blobs,
        }
    }

    /// The app with a bearer token per person and an app password for the owner.
    fn app(&self) -> axum::Router {
        app_with_tokens_and_passwords(
            &self.db,
            self.ctx.clone(),
            &[(OWNER, self.owner.clone()), (GUEST, self.guest.clone())],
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
        common::grant(
            &mut tx,
            &self.owner,
            vec![(
                stube_sdk::authz::ObjectRef::new("files/file", id),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", parent),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        id
    }

    /// `PROPFIND path` with `depth`, as the owner.
    async fn propfind(&self, path: &str, depth: &str) -> (StatusCode, String) {
        let (status, _, body) = send(
            self.app(),
            propfind(),
            path,
            OWNER,
            &[("depth", depth), ("content-type", "application/xml")],
            Some(ALLPROP.as_bytes()),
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
async fn depth_1_lists_visible_children_with_rest_etags() {
    let world = World::new().await;
    let folder = world.folder("Docs").await;
    let a = world.file(folder, "a.txt", b"alpha").await;
    let b = world.file(folder, "b.txt", b"beta").await;

    let (status, body) = world.propfind("/dav/files/home/Docs/", "1").await;

    assert_eq!(status, StatusCode::MULTI_STATUS, "{body}");
    let xml = body.replace("&quot;", "\"");
    for href in [
        "/dav/files/home/Docs/",
        "/dav/files/home/Docs/a.txt",
        "/dav/files/home/Docs/b.txt",
    ] {
        assert!(
            xml.contains(&format!("<D:href>{href}</D:href>")),
            "{href} missing in {xml}"
        );
    }
    for id in [a, b] {
        let etag = world.rest_etag(id).await;
        assert!(
            xml.contains(&format!("<D:getetag>{etag}</D:getetag>")),
            "{etag} missing in {xml}"
        );
    }
    assert!(xml.contains("<D:collection/>"), "{xml}");
}

#[tokio::test(flavor = "multi_thread")]
async fn depth_infinity_is_403_propfind_finite_depth() {
    let world = World::new().await;

    let (status, body) = world.propfind("/dav/files/home/", "infinity").await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("propfind-finite-depth"), "{body}");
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
    assert_eq!(dav_status, rest_status, "{dav_headers:?} {dav_body:?}");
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
}

#[tokio::test(flavor = "multi_thread")]
async fn dav_on_disabled_module_is_404() {
    let world = World::new().await;
    let app = app_with_authenticators(
        &world.db,
        world.ctx.clone(),
        Arc::new(tokens(&[(OWNER, world.owner.clone())])),
        Arc::new(common::NoAppPasswords),
        {
            let modules: Arc<dyn HouseholdModules> = Arc::new(common::NoModules);
            modules
        },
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
