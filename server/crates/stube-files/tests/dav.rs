//! `WebDAV` read methods (files tasks 21.1 to 21.3, design D13): the `/dav/files/` layout,
//! `OPTIONS`, `PROPFIND` and `GET`/`HEAD`.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use base64::Engine as _;
use common::{
    OnePassword, app_with_tokens_and_passwords, context_with, household, member, migrated, request,
    send_raw,
};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_sdk::{ModuleCtx, Principal};

const OWNER: &str = "owner-token";

struct World {
    db: TestDb,
    owner: Principal,
    ctx: ModuleCtx,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let ctx = context_with(db.db(), Arc::new(common::FakeBlobs::default()));
        Self { db, owner, ctx }
    }

    /// The app with the owner's bearer token and an app password for them.
    fn app(&self) -> axum::Router {
        app_with_tokens_and_passwords(
            &self.db,
            self.ctx.clone(),
            &[(OWNER, self.owner.clone())],
            Arc::new(OnePassword {
                username: "owner".to_owned(),
                password: "app-password".to_owned(),
                principal: self.owner.clone(),
            }),
        )
    }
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
        .get_all(http::header::WWW_AUTHENTICATE)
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
