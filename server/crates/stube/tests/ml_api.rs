//! What the Photos status says of the reading (photo-intelligence spec, "People learn that
//! photos are still being read" and "Admins learn that no worker reads the photos"), over
//! `GET /api/photos/v1/status` and `photos_status`, through the real server.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/dav.rs"]
mod dav;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photo_worker.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod photo_worker;

use parity::Fixture;
use photo_worker::{VECTORS, fake_worker, photo_of, server, upload, wait_for};
use serde_json::{Value, json};
use stube_ml_proto::testing::TOKEN;
use stube_ml_proto::wire::WorkerProblem;
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

const PATH: &str = "/api/photos/v1/status";
const SCOPES: &str = "core:read core:write photos:read";

/// The section on photo intelligence as `account` reads it, the same over REST and MCP.
fn status(f: &Fixture, account: AccountId) -> Value {
    let app = f.token_for(account, "user", SCOPES, "/api");
    let assistant = f.token_for(account, "agent", SCOPES, "/mcp");
    let rest = f.rest(&app, "GET", PATH, None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let tool = f.mcp_call(&assistant, "photos_status", &json!({}));
    assert_eq!(tool.structured(), &rest.body, "{}", tool.text);
    rest.body["intelligence"].clone()
}

fn semantic(enabled: bool, reading: bool) -> Value {
    json!({"semantic": {"enabled": enabled, "reading": reading}, "faces": {"enabled": false}})
}

fn switch_off(f: &Fixture) {
    let owner = f.token("user", SCOPES, "/api", f.home);
    let path = "/api/v1/settings/photos/household";
    let off = json!({"semantic_search": false});
    let reply = f.rest(&owner, "PATCH", path, Some(off));
    assert_eq!(reply.status, 200, "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn status_says_reading_until_the_library_is_read() {
    let fake = fake_worker().await;
    fake.fail_with(Some(WorkerProblem::ModelsLoading));
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    upload(&f, photo_of("Hund")).await;
    // The job may have run before the upload, when the library was empty.
    sqlx::query("UPDATE m_photos.ml_household_state SET library_read_at = NULL")
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(status(&f, f.account), semantic(true, true));

    fake.fail_with(None);
    let read = "SELECT 'read' FROM m_photos.ml_household_state JOIN m_photos.assets \
                USING (household_id) WHERE library_read_at IS NOT NULL";
    sqlx::query("UPDATE m_photos.ml_asset_state SET next_attempt_at = now()")
        .execute(&admin)
        .await
        .unwrap();
    wait_for(&admin, VECTORS).await;
    wait_for(&admin, read).await;
    assert_eq!(status(&f, f.account), semantic(true, false));

    f.own_home().await;
    switch_off(&f);
    assert_eq!(
        status(&f, f.account)["semantic"],
        semantic(false, false)["semantic"]
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_learns_that_no_worker_is_configured() {
    let f = server("", TOKEN).await;
    f.own_home().await;
    let mut expected = semantic(true, false);
    expected["worker"] = json!({"state": "not-configured"});
    expected["faces"]["data"] = json!("none");
    assert_eq!(status(&f, f.account), expected);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn member_status_has_no_worker_state() {
    let f = server("", TOKEN).await;
    let member = f.new_member().await;
    let guest = f.new_member().await;
    sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
        .bind(guest.uuid())
        .execute(&f.admin_pool().await)
        .await
        .unwrap();
    for account in [member, guest] {
        f.approve_account(account).await;
        assert_eq!(status(&f, account), semantic(true, false));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn worker_is_unreachable_after_ten_minutes() {
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    f.own_home().await;
    drop(fake);
    let silent = "SELECT 'silent' FROM m_photos.ml_household_state \
                  WHERE worker_silent_since IS NOT NULL";
    wait_for(&admin, silent).await;
    assert_eq!(status(&f, f.account)["worker"]["state"], "degraded");

    let earlier = "UPDATE m_photos.ml_household_state \
                   SET worker_silent_since = worker_silent_since - interval '10 minutes'";
    sqlx::query(earlier).execute(&admin).await.unwrap();

    assert_eq!(status(&f, f.account)["worker"]["state"], "unreachable");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn status_of_a_non_member_is_refused() {
    let f = server("", TOKEN).await;
    let household = f.other;
    f.approve_client_in(f.account, parity::CLIENT, household)
        .await;
    let app = f.token("user", SCOPES, "/api", household);
    let assistant = f.token("agent", SCOPES, "/mcp", household);

    let rest = f.rest(&app, "GET", PATH, None);
    let tool = f.mcp_call(&assistant, "photos_status", &json!({}));

    assert_ne!(rest.status, 200, "{}", rest.text);
    assert!(rest.body["intelligence"].is_null(), "{}", rest.text);
    assert!(!tool.text.contains("semantic"), "{}", tool.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn status_needs_the_scope() {
    let f = server("", TOKEN).await;
    let app = f.token("user", "core:read", "/api", f.home);
    let assistant = f.token("agent", "core:read", "/mcp", f.home);

    let rest = f.rest(&app, "GET", PATH, None);
    assert_eq!(
        (rest.status, rest.problem()),
        (403, "urn:stube:problem:forbidden")
    );
    assert_eq!(
        f.mcp_call(&assistant, "photos_status", &json!({})).status,
        403
    );
    f.stop().await;
}
