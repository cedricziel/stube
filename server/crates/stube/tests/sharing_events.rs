//! What `dev.stube.core.share.created` tells the server's own subscribers (change
//! `photos-album-notices`, task 2.1). Share events are not client-visible.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use parity::Fixture;
use serde_json::{Value, json};
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

const SCOPES: &str = "core:read core:write photos:read photos:write";

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_photos::Photos::default()),
    ];
    Fixture::with_modules_and_env(modules, &env).await
}

fn gid(account: AccountId) -> String {
    format!("stube:core:account:{}", account.uuid())
}

/// Makes a fresh album and returns its global id.
fn album(f: &Fixture) -> String {
    let owner = f.token_for(f.account, "user", SCOPES, "/api");
    let made = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "Trip"})),
        "album",
    );
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn share(f: &Fixture, object: &str, subject: &str, role: &str, key: &str) {
    let mut body = json!({"object": object, "subject": subject, "role": role});
    if subject.contains(":household:") {
        body["audience"] = json!("members");
    }
    let owner = f.token_for(f.account, "user", SCOPES, "/api");
    let made = f.rest_with_idempotency(&owner, "POST", "/api/v1/shares", Some(body), key);
    assert!(made.status < 300, "{}", made.text);
}

/// The data of every event of `type_`, oldest first.
async fn published(f: &Fixture, type_: &str) -> Vec<Value> {
    sqlx::query_scalar("SELECT envelope->'data' FROM core.events WHERE type = $1 ORDER BY seq")
        .bind(type_)
        .fetch_all(&f.admin_pool().await)
        .await
        .unwrap()
}

/// The accounts a `share.created` event names as new viewers, sorted.
fn newly(data: &Value) -> Vec<String> {
    let mut accounts: Vec<String> = data["newly_viewing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|account| account.as_str().unwrap().to_owned())
        .collect();
    accounts.sort();
    accounts
}

#[tokio::test(flavor = "multi_thread")]
async fn share_created_event_carries_actor_and_new_viewers() {
    let f = fixture().await;
    let album = album(&f);
    let bob = f.new_member().await;
    let carol = f.new_member().await;
    let household = format!("stube:core:household:{}", f.home.uuid());

    share(&f, &album, &gid(bob), "viewer", "bob");
    share(&f, &album, &household, "viewer", "all");

    let created = published(&f, "dev.stube.core.share.created").await;
    assert_eq!(created.len(), 2, "{created:?}");
    for data in &created {
        assert_eq!(data["actor"], gid(f.account), "{data}");
    }
    assert_eq!(newly(&created[0]), [gid(bob)]);
    // Bob could view already, and the sharer owns the album.
    assert_eq!(newly(&created[1]), [gid(carol)]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_role_change_has_no_new_viewers() {
    let f = fixture().await;
    let album = album(&f);
    let bob = f.new_member().await;
    share(&f, &album, &gid(bob), "viewer", "first");

    share(&f, &album, &gid(bob), "contributor", "second");

    assert_eq!(published(&f, "dev.stube.core.share.created").await.len(), 1);
    let updated = published(&f, "dev.stube.core.share.updated").await;
    assert_eq!(updated.len(), 1, "{updated:?}");
    assert_eq!(updated[0].get("newly_viewing"), None);
    f.stop().await;
}

/// Who is given a folder is told of it, and loses the folder's name with their access.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_viewer_is_told_until_the_share_is_removed() {
    let f = fixture().await;
    let owner = f.token_for(
        f.account,
        "user",
        "core:read core:write files:read files:write",
        "/api",
    );
    let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None).body;
    let root = spaces["items"][0]["root"].as_str().unwrap().to_owned();
    let folder = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent": root, "name": "Holiday plans"})),
        "folder",
    );
    assert_eq!(folder.status, 201, "{}", folder.text);
    let folder = folder.body["id"].as_str().unwrap().to_owned();
    let bob = f.new_member().await;
    let reader = f.token_for(bob, "user", "core:read core:write files:read", "/api");
    let inbox = || f.rest(&reader, "GET", "/api/v1/notifications", None).body;

    let body = json!({"object": folder, "subject": gid(bob), "role": "viewer"});
    let made = f.rest_with_idempotency(&owner, "POST", "/api/v1/shares", Some(body), "share");
    assert_eq!(made.status, 201, "{}", made.text);

    let start = std::time::Instant::now();
    while inbox()["unread_count"] != 1 {
        assert!(start.elapsed().as_secs() < 30, "{}", inbox());
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let told = inbox();
    assert_eq!(
        told["items"][0]["title"], "A folder was shared with you",
        "{told}"
    );
    assert_eq!(
        told["items"][0]["subject"]["title"], "Holiday plans",
        "{told}"
    );

    let share = made.body["id"].as_str().unwrap();
    let removed = f.rest(&owner, "DELETE", &format!("/api/v1/shares/{share}"), None);
    assert!(removed.status < 300, "{}", removed.text);
    let after = inbox();
    assert_eq!(after["unread_count"], 0, "{after}");
    assert!(!after.to_string().contains("Holiday plans"), "{after}");
    f.stop().await;
}
