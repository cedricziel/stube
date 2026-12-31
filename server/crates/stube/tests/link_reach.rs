//! What a view link's token reaches on a whole server (client-architecture 38.1): every
//! documented route is called with it, and every route that does not refuse the token
//! outright must be classed here on purpose.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};

/// An id that names nothing.
const NOWHERE: &str = "0190aa00-0000-7000-8000-000000000001";

/// The reads a view link exists for. Each answers only inside the shared folder.
const SHARED: &[&str] = &[
    "GET /api/files/v1/files/{id}/content",
    "GET /api/files/v1/folders/{id}/archive",
    "GET /api/files/v1/folders/{id}/children",
    "GET /api/files/v1/nodes/{id}",
    "GET /api/files/v1/nodes/{id}/path",
];

/// Routes that answer anyone, with or without a token, and so tell a link nothing.
const PUBLIC: &[&str] = &["GET /.well-known/stube", "POST /api/v1/share-links/redeem"];

/// Routes that let the token through to a handler that then knows nothing for a link. The
/// preview route knows one thing, the large picture of an iPhone photo inside the shared
/// folder; `stube-files` tests that in `tests/sharing/link_view.rs`.
const REFUSED_BY_HANDLER: &[&str] = &[
    "GET /api/files/v1/files/{id}/text",
    "GET /api/files/v1/files/{id}/thumbnail",
    "GET /api/files/v1/files/{id}/versions",
    "GET /api/files/v1/files/{id}/versions/{version}/text",
    "GET /api/files/v1/folders/{id}/sync-pairings",
    "GET /api/files/v1/folders/{id}/sync-pairings/{pairing}",
    "GET /api/files/v1/folders/{id}/sync-report",
    "GET /api/files/v1/mounts/{id}",
];

fn create(f: &Fixture, token: &str, path: &str, body: Value, key: &str) -> Value {
    let reply = f.rest_with_idempotency(token, "POST", path, Some(body), key);
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

fn blob(f: &Fixture, token: &str, text: &str) -> Value {
    let upload = f.rest_with_headers(
        token,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", text.len().to_string()),
            ("Content-Type", "text/plain".to_owned()),
        ],
        Some(text),
    );
    assert_eq!(upload.status, 201, "{}", upload.text);
    upload.body["blake3"].clone()
}

fn file(f: &Fixture, token: &str, parent: &Value, name: &str) -> Value {
    let body = json!({"parent": parent, "name": name, "blob": blob(f, token, "Sunday")});
    create(f, token, "/api/files/v1/files", body, name)
}

fn uuid(id: &Value) -> &str {
    id.as_str().unwrap().rsplit(':').next().unwrap()
}

/// A folder link made by a member, and what lies around the folder.
struct Link {
    id: String,
    token: String,
    folder: String,
    file: String,
    outside: String,
    /// The link's own secret, as it stands in the shared URL.
    secret: Value,
    /// What no answer to the link may contain.
    private: Vec<String>,
}

fn link(f: &Fixture) -> Link {
    let owner = f.token_for(
        f.account,
        "user",
        "core:read core:write files:read files:write",
        "/api",
    );
    let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
    let space = &spaces.body["items"][0];
    let folder = |parent: &Value, name: &str| {
        let body = json!({"parent": parent, "name": name});
        create(f, &owner, "/api/files/v1/folders", body, name)["id"].clone()
    };
    let parent = folder(&space["root"], "SECRET-parent");
    let shared = folder(&parent, "Shared");
    let sibling = folder(&parent, "SECRET-sibling");
    let inside = file(f, &owner, &shared, "inside.txt")["id"].clone();
    let outside = file(f, &owner, &sibling, "SECRET-outside.txt")["id"].clone();

    let body = json!({"object": shared, "role": "viewer"});
    let made = create(f, &owner, "/api/v1/share-links", body, "link");
    let redeemed = f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": made["token"]})),
    );
    assert_eq!(redeemed.status, 200, "{}", redeemed.text);

    let private = [&space["id"], &space["root"], &parent, &sibling, &outside]
        .map(|id| uuid(id).to_owned())
        .into_iter()
        .chain([
            "SECRET".to_owned(),
            f.home.to_string(),
            f.account.uuid().to_string(),
        ])
        .collect();
    Link {
        id: made["id"].as_str().unwrap().to_owned(),
        token: redeemed.body["access_token"].as_str().unwrap().to_owned(),
        folder: uuid(&shared).to_owned(),
        file: uuid(&inside).to_owned(),
        outside: uuid(&outside).to_owned(),
        secret: made["token"].clone(),
        private,
    }
}

/// `template` with `id` for its object and a placeholder for every other parameter.
fn path(template: &str, id: &str) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}').unwrap();
        out.push_str(before);
        out.push_str(match name {
            "id" => id,
            "key" => "2026-07",
            "version" => "1",
            _ => NOWHERE,
        });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn call(f: &Fixture, token: &str, method: &str, path: &str) -> Reply {
    let body = (method != "GET" && method != "DELETE").then(|| json!({}));
    if method == "GET" {
        f.rest(token, method, path, body)
    } else {
        static KEY: AtomicUsize = AtomicUsize::new(0);
        let key = format!("reach-{}", KEY.fetch_add(1, Ordering::Relaxed));
        f.rest_with_idempotency(token, method, path, body, &key)
    }
}

fn tells_nothing(link: &Link, at: &str, reply: &Reply) {
    for private in &link.private {
        assert!(!reply.text.contains(private), "{at}: body has {private}");
        for (name, value) in &reply.headers {
            assert!(!value.contains(private), "{at}: {name} has {private}");
        }
    }
}

/// Asking where children stand is refused alike for every folder and every ID.
fn refuses_to_place_children(f: &Fixture, link: &Link) {
    let answers: BTreeSet<String> = [&link.folder, &link.outside, NOWHERE]
        .iter()
        .flat_map(|folder| [&link.file, &link.outside, NOWHERE].map(|id| (*folder, id)))
        .map(|(folder, id)| {
            let at = format!("/api/files/v1/folders/{folder}/children/placed?ids={id}");
            let reply = call(f, &link.token, "GET", &at);
            tells_nothing(link, &at, &reply);
            let mut body = reply.body;
            for field in ["instance", "trace_id"] {
                body.as_object_mut().unwrap().remove(field);
            }
            format!("{} {body}", reply.status)
        })
        .collect();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers.iter().all(|answer| answer.starts_with("403 ")));
}

async fn server() -> Fixture {
    let tools: Vec<_> = photos_tools::startup_env().collect();
    let tools: Vec<_> = tools
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    Fixture::with_modules_and_env(
        vec![
            Box::new(stube_calendar::Calendar::default()),
            Box::new(stube_contacts::Contacts::default()),
            Box::new(stube_files::Files::default()),
            Box::new(stube_music::Music::default()),
            Box::new(stube_photos::Photos::default()),
            Box::new(stube_tasks::Tasks::default()),
        ],
        &tools,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_link_reaches_only_the_classed_routes() {
    let f = server().await;
    let link = link(&f);
    let document = f.rest_anonymous("GET", "/api/openapi.json", None).body;

    let mut reached = BTreeSet::new();
    for (template, operations) in document["paths"].as_object().unwrap() {
        for method in operations.as_object().unwrap().keys() {
            let method = method.to_uppercase();
            if !["GET", "POST", "PUT", "PATCH", "DELETE"].contains(&method.as_str()) {
                continue;
            }
            let operation = format!("{method} {template}");
            for id in [&link.folder, &link.file] {
                let reply = call(&f, &link.token, &method, &path(template, id));
                if ![401, 403].contains(&reply.status) {
                    tells_nothing(&link, &operation, &reply);
                    if REFUSED_BY_HANDLER.contains(&operation.as_str()) {
                        assert_eq!(reply.status, 404, "{operation}: {}", reply.text);
                    }
                    reached.insert(operation.clone());
                }
            }
        }
    }

    let classed: BTreeSet<String> = [SHARED, PUBLIC, REFUSED_BY_HANDLER]
        .concat()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(reached, classed, "class every route a view link reaches");

    // A new field of a node is shown to guests only on purpose.
    let at = format!("/api/files/v1/nodes/{}", link.file);
    let node = call(&f, &link.token, "GET", &at).body;
    let fields: Vec<&str> = node
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        [
            "available",
            "blake3",
            "content_version",
            "created_at",
            "id",
            "kind",
            "media_type",
            "modified_at",
            "modified_by",
            "name",
            "origin",
            "parent",
            "size",
            "space",
            "version",
        ]
    );

    // Outside the folder and nowhere at all look the same.
    for template in SHARED {
        let template = template.strip_prefix("GET ").unwrap();
        let [outside, missing] = [link.outside.as_str(), NOWHERE].map(|id| {
            let reply = call(&f, &link.token, "GET", &path(template, id));
            let mut body = reply.body;
            if let Some(body) = body.as_object_mut() {
                body.remove("instance");
                body.remove("trace_id");
            }
            (reply.status, body)
        });
        assert_eq!(outside, missing, "{template}");
    }

    refuses_to_place_children(&f, &link);

    // Protocols outside the OpenAPI document take no link token at all.
    for (method, at) in [
        ("PROPFIND", "/dav/files/"),
        ("PROPFIND", "/dav/calendars/"),
        ("PROPFIND", "/dav/addressbooks/"),
        ("POST", "/mcp"),
        ("GET", "/api/v1/ui/manifest"),
        ("GET", "/api/v1/events"),
    ] {
        let reply = call(&f, &link.token, method, at);
        assert!(
            [401, 403, 404, 405].contains(&reply.status),
            "{at}: {}",
            reply.status
        );
        tells_nothing(&link, at, &reply);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_link_reads_an_earlier_text_of_a_shared_note() {
    let f = server().await;
    let link = link(&f);
    let owner = f.token_for(
        f.account,
        "user",
        "core:read core:write files:read files:write",
        "/api",
    );
    let shared = json!(format!("stube:files:folder:{}", link.folder));
    let first = blob(&f, &owner, "SECRET-draft");
    let body = json!({"parent": shared, "name": "Plan.md", "blob": first});
    let note = create(&f, &owner, "/api/files/v1/files", body, "note")["id"].clone();
    let at = format!("/api/files/v1/files/{}", uuid(&note));
    let next = json!({"blob": blob(&f, &owner, "Sunday")});
    let saved = f.rest(&owner, "PUT", &format!("{at}/content"), Some(next));
    assert_eq!(saved.status, 200, "{}", saved.text);

    let listed = f.rest(&owner, "GET", &format!("{at}/versions"), None);
    let version = listed.body["items"][0]["version"].as_i64().unwrap();
    let text = |version: i64| format!("{at}/versions/{version}/text");
    let read = f.rest(&owner, "GET", &text(version), None);
    assert_eq!(
        (read.status, &read.body["text"]),
        (200, &json!("SECRET-draft"))
    );

    // A link can let somebody view or add files, and never edit.
    let ask = |role: &str| {
        let body = json!({"object": shared, "role": role});
        f.rest_with_idempotency(&owner, "POST", "/api/v1/share-links", Some(body), role)
    };
    assert_eq!(ask("editor").status, 400);
    let made = ask("uploader");
    assert_eq!(made.status, 201, "{}", made.text);
    let secret = json!({"token": made.body["token"]});
    let redeemed = f.rest_anonymous("POST", "/api/v1/share-links/redeem", Some(secret));
    assert_eq!(redeemed.status, 200, "{}", redeemed.text);
    let uploader = redeemed.body["access_token"].as_str().unwrap();

    // The viewer's link does open the note, so only the earlier text is refused.
    let now = call(&f, &link.token, "GET", &format!("{at}/content"));
    assert_eq!((now.status, now.text.as_str()), (200, "Sunday"));
    // An upload link may only submit files, so the gateway refuses it before the handler.
    for (token, status) in [(link.token.as_str(), 404), (uploader, 403)] {
        let [hidden, missing] = [version, version + 1000].map(|version| {
            let reply = call(&f, token, "GET", &text(version));
            tells_nothing(&link, "an earlier text", &reply);
            let mut body = reply.body;
            for field in ["instance", "trace_id"] {
                body.as_object_mut().unwrap().remove(field);
            }
            (reply.status, body)
        });
        assert_eq!(hidden.0, status, "{}", hidden.1);
        assert_eq!(hidden, missing);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_downloads_with_a_form_and_nothing_else_does() {
    let f = server().await;
    let link = link(&f);
    let file = format!("/api/files/v1/files/{}/link-download", link.file);
    let folder = format!("/api/files/v1/folders/{}/link-download", link.folder);
    let own = format!("access_token={}", link.token);
    let member = f.token_for(f.account, "user", "core:read files:read", "/api");
    let member = format!("access_token={member}");

    let got = f.form(&file, &own, &[]);
    assert_eq!((got.status, got.text.as_str()), (200, "Sunday"));
    assert_eq!(got.headers["content-length"], "6");
    assert!(got.headers["content-disposition"].starts_with("attachment; filename=\"inside.txt\""));
    assert_eq!(got.headers["cache-control"], "no-store");
    assert_eq!(got.headers["x-content-type-options"], "nosniff");
    assert!(got.headers["content-security-policy"].contains("sandbox"));
    tells_nothing(&link, "the file", &got);
    // A download that asks to resume gets the whole file again, not a refusal.
    let again = f.form(&file, &own, &[("Range", "bytes=2-")]);
    assert_eq!((again.status, again.text.as_str()), (200, "Sunday"));
    assert!(!again.headers.contains_key("accept-ranges"));

    let zip = f.form(&folder, &own, &[]);
    assert_eq!(zip.status, 200);
    assert_eq!(zip.headers["content-type"], "application/zip");
    assert!(zip.headers["content-disposition"].starts_with("attachment; filename=\"Shared.zip\""));
    assert!(zip.bytes.windows(10).any(|w| w == b"inside.txt"));
    assert!(!zip.bytes.windows(6).any(|w| w == b"SECRET"));

    let refused = |at: &str, body: &str, status: u16, title: &str| {
        let reply = f.form(at, body, &[]);
        assert_eq!(reply.status, status, "{at}: {}", reply.text);
        assert_eq!(reply.headers["content-type"], "text/html; charset=utf-8");
        assert!(!reply.headers.contains_key("content-disposition"), "{at}");
        assert!(reply.text.contains(&format!("<h1>{title}</h1>")), "{at}");
        tells_nothing(&link, title, &reply);
        reply.text
    };
    let dead = "This link does not work";
    let gone = "This is not here any more";
    let outside = format!("/api/files/v1/files/{}/link-download", link.outside);
    let missing = format!("/api/files/v1/files/{}/link-download", uuid::Uuid::now_v7());
    // A file outside the folder reads as one that never was.
    assert_eq!(
        refused(&outside, &own, 404, gone),
        refused(&missing, &own, 404, gone)
    );
    refused(&file, &member, 403, dead);
    refused(&folder, &member, 403, dead);
    let ended = f.rest_with_idempotency(
        &f.token_for(f.account, "user", "core:read core:write", "/api"),
        "DELETE",
        &format!("/api/v1/share-links/{}", link.id),
        None,
        "end",
    );
    assert_eq!(ended.status, 204, "{}", ended.text);
    refused(&file, &own, 403, dead);
    refused(&folder, &own, 403, dead);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_into_a_module_the_household_turned_off_is_not_available() {
    let f = server().await;
    let link = link(&f);
    let at = format!("/api/files/v1/nodes/{}", link.folder);
    assert_eq!(call(&f, &link.token, "GET", &at).status, 200);

    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "links.test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, 'files', false)",
    )
    .bind(f.home)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The server keeps the household's choices for five seconds.
    tokio::time::sleep(Duration::from_secs(6)).await;

    let read = call(&f, &link.token, "GET", &at);
    assert_eq!(read.status, 404, "{}", read.text);
    let again = f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": link.secret})),
    );
    assert_eq!(again.status, 404, "{}", again.text);
    assert_eq!(again.body["type"], "urn:stube:problem:not-found");
    f.stop().await;
}
