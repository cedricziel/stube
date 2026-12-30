//! Who finds a photo by what it shows (photo-intelligence spec, "Text-to-image search"): each
//! answer over `GET /api/v1/search` and `core_search`, through the real server, permission
//! engine and database.
//!
//! The photo worker is a fake one, or the real one that `STUBE_TEST_ML_URL` and
//! `STUBE_TEST_ML_TOKEN` name (`.github/workflows/ml-models.yml`). Then the published model has
//! to see the dog in the photo.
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
mod photo_worker;

use parity::Fixture;
use photo_worker::{VECTORS, Worker, photo_of, server, upload, wait_for, worker};
use serde_json::json;
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

const SCOPES: &str = "core:read core:write files:read files:write photos:read";
const NOTHING: [&str; 0] = [];
const ASKED: &str = "/v1/text-embeddings";

/// A home where one person has a private photo of a dog that the worker has read. Neither its
/// name nor its other words say so.
struct World {
    f: Fixture,
    worker: Worker,
    photo: String,
}

impl World {
    async fn new() -> Self {
        let worker = worker().await;
        let f = server(&worker.url, &worker.token).await;
        let admin = f.admin_pool().await;
        upload(&f, photo_of("Hund")).await;
        wait_for(&admin, VECTORS).await;
        let photo = wait_for(
            &admin,
            "SELECT 'stube:photos:asset:' || id FROM m_photos.assets",
        )
        .await;
        Self { f, worker, photo }
    }

    async fn person(&self, role: &str) -> AccountId {
        let account = self.f.new_member().await;
        sqlx::query("UPDATE core.memberships SET role = $1 WHERE account_id = $2")
            .bind(role)
            .bind(account.uuid())
            .execute(&self.f.admin_pool().await)
            .await
            .unwrap();
        self.f.approve_account(account).await;
        account
    }

    /// The photos `account` finds for `text`, the same over REST and MCP.
    fn finds(&self, account: AccountId, text: &str) -> Vec<String> {
        let app = self.f.token_for(account, "user", SCOPES, "/api");
        let assistant = self.f.token_for(account, "agent", SCOPES, "/mcp");
        self.answers(&app, &assistant, text)
    }

    fn answers(&self, app: &str, assistant: &str, text: &str) -> Vec<String> {
        let path = format!("/api/v1/search?query={text}&type=photos/asset&facets=kind");
        let rest = self.f.rest(app, "GET", &path, None);
        assert_eq!(rest.status, 200, "{}", rest.text);
        let args = json!({"query": text, "type": ["photos/asset"], "facets": ["kind"]});
        let tool = self.f.mcp_call(assistant, "core_search", &args);
        let tool = tool.structured();
        for member in ["facets", "facets_exact", "semantic", "next_cursor"] {
            assert_eq!(rest.body[member], tool[member], "{member}");
        }
        assert_eq!(rest.body["semantic"], true);
        let ids = |page: &serde_json::Value| -> Vec<String> {
            let items = page["items"].as_array().unwrap().iter();
            items
                .map(|item| item["id"].as_str().unwrap().to_owned())
                .collect()
        };
        let found = ids(&rest.body);
        assert_eq!(found, ids(tool));
        if found.is_empty() {
            let counted = &rest.body["facets"][0]["values"];
            assert!(counted.as_array().is_none_or(Vec::is_empty), "{counted}");
        }
        found
    }

    /// Shares the photo's file with `account`, and returns the path of the share.
    async fn share(&self, account: AccountId) -> String {
        let file = "SELECT 'stube:files:file:' || file_id FROM m_photos.assets";
        let file = wait_for(&self.f.admin_pool().await, file).await;
        let with = json!({
            "object": file, "role": "viewer",
            "subject": format!("stube:core:account:{}", account.uuid()),
        });
        let owner = self.f.token_for(self.f.account, "user", SCOPES, "/api");
        let made = self.f.rest(&owner, "POST", "/api/v1/shares", Some(with));
        assert_eq!(made.status, 201, "{}", made.text);
        format!("/api/v1/shares/{}", made.body["id"].as_str().unwrap())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn description_finds_photo_without_matching_text() {
    let w = World::new().await;
    let document = "SELECT title || ' ' || body FROM core.search_documents \
                    WHERE kind = 'photos/asset'";
    let words = wait_for(&w.f.admin_pool().await, document).await;
    assert!(!words.to_lowercase().contains("hund"), "{words}");

    assert_eq!(w.finds(w.f.account, "Hund"), [w.photo.as_str()]);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unrelated_words_find_no_photo() {
    let w = World::new().await;
    assert_eq!(w.finds(w.f.account, "Rechnung"), NOTHING);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn member_and_guest_without_access_find_nothing() {
    let w = World::new().await;
    for role in ["member", "admin", "guest"] {
        let account = w.person(role).await;
        assert_eq!(w.finds(account, "Hund"), NOTHING, "{role}");
    }
    assert_eq!(w.finds(w.f.account, "Hund"), [w.photo.as_str()]);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ended_share_finds_nothing() {
    let w = World::new().await;
    let friend = w.person("member").await;
    let share = w.share(friend).await;
    assert_eq!(w.finds(friend, "Hund"), [w.photo.as_str()]);

    let owner = w.f.token_for(w.f.account, "user", SCOPES, "/api");
    let ended = w.f.rest(&owner, "DELETE", &share, None);
    assert_eq!(ended.status, 204, "{}", ended.text);

    assert_eq!(w.finds(friend, "Hund"), NOTHING);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn photo_is_found_by_its_owner_only_until_the_search_is_switched_off() {
    let w = World::new().await;
    let friend = w.person("member").await;
    let owner = w.f.token_for(w.f.account, "user", SCOPES, "/api");
    let semantic = || {
        let status = w.f.rest(&owner, "GET", "/api/photos/v1/status", None);
        status.body["intelligence"]["semantic"].clone()
    };
    assert_eq!(w.finds(w.f.account, "Hund"), [w.photo.as_str()]);
    assert_eq!(w.finds(friend, "Hund"), NOTHING);
    assert_eq!(semantic()["enabled"], true);

    w.f.own_home().await;
    let off = json!({"semantic_search": false});
    let path = "/api/v1/settings/photos/household";
    let reply = w.f.rest(&owner, "PATCH", path, Some(off));
    assert_eq!(reply.status, 200, "{}", reply.text);
    wait_for(
        &w.f.admin_pool().await,
        "SELECT 'gone' WHERE NOT EXISTS (SELECT FROM core.search_embeddings)",
    )
    .await;

    assert_eq!(semantic(), json!({"enabled": false, "reading": false}));
    assert_eq!(w.finds(w.f.account, "Hund"), NOTHING);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn other_household_finds_nothing() {
    let w = World::new().await;
    w.f.join_other().await;
    w.f.approve_client_in(w.f.account, parity::CLIENT, w.f.other)
        .await;
    let app = w.f.token("user", SCOPES, "/api", w.f.other);
    let assistant = w.f.token("agent", SCOPES, "/mcp", w.f.other);

    // The same person finds the photo at home only.
    assert_eq!(w.answers(&app, &assistant, "Hund"), NOTHING);
    assert_eq!(w.finds(w.f.account, "Hund"), [w.photo.as_str()]);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn non_member_is_refused_before_the_worker_is_asked() {
    let w = World::new().await;
    w.f.approve_client_in(w.f.account, parity::CLIENT, w.f.other)
        .await;
    let app = w.f.token("user", SCOPES, "/api", w.f.other);
    let assistant = w.f.token("agent", SCOPES, "/mcp", w.f.other);

    let rest = w.f.rest(&app, "GET", "/api/v1/search?query=Hund", None);
    let tool =
        w.f.mcp_call(&assistant, "core_search", &json!({"query": "Hund"}));

    assert_ne!(rest.status, 200, "{}", rest.text);
    assert!(
        rest.body["items"].is_null() && !tool.text.contains(&w.photo),
        "{}",
        tool.text
    );
    // Only the fake worker counts what it is asked.
    if let Some(fake) = &w.worker.fake {
        assert_eq!(fake.requests(ASKED), 0);
    }
    w.f.stop().await;
}
