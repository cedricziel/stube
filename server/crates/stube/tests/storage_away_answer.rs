//! What members and link guests are told while the storage is away (blob-storage), through the
//! real server and its blobs on disk.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{Fixture, Reply};
use serde_json::{Value, json};

const SCOPES: &str = "core:read core:write files:read files:write";
const AWAY: &str = "urn:stube:problem:blobs:storage-unavailable";

fn upload(f: &Fixture, token: &str, content: &str) -> Reply {
    f.rest_with_headers(
        token,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "text/plain".to_owned()),
        ],
        Some(content),
    )
}

fn create(f: &Fixture, token: &str, path: &str, body: Value, key: &str) -> Value {
    let reply = f.rest_with_idempotency(token, "POST", path, Some(body), key);
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

/// The access token of a new link to `folder` for `role`.
fn guest(f: &Fixture, owner: &str, folder: &Value, role: &str) -> Value {
    let body = json!({"object": folder, "role": role});
    let link = create(f, owner, "/api/v1/share-links", body, role);
    let secret = json!({"token": link["token"]});
    let redeemed = f.rest_anonymous("POST", "/api/v1/share-links/redeem", Some(secret));
    assert_eq!(redeemed.status, 200, "{}", redeemed.text);
    redeemed.body
}

fn submit(f: &Fixture, guest: &Value) -> Reply {
    let path = format!(
        "{}?name=gift.txt",
        guest["submission_url"].as_str().unwrap()
    );
    f.rest_with_headers(
        guest["access_token"].as_str().unwrap(),
        "POST",
        &path,
        &[
            ("Content-Type", "application/octet-stream".to_owned()),
            // The page sends the same key again.
            ("Idempotency-Key", "\"gift\"".to_owned()),
        ],
        Some("a present"),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn members_and_guests_are_told_that_storage_is_not_available() {
    let f = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    f.own_home().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
    let root = &spaces.body["items"][0]["root"];
    let folder = json!({"parent": root, "name": "Party"});
    let folder = create(&f, &owner, "/api/files/v1/folders", folder, "folder")["id"].clone();
    let blob = upload(&f, &owner, "Sunday").body["blake3"].clone();
    let file = json!({"parent": folder, "name": "plan.txt", "blob": blob});
    let file = create(&f, &owner, "/api/files/v1/files", file, "file")["id"].clone();
    let id = file.as_str().unwrap().rsplit(':').next().unwrap();
    let content = format!("/api/files/v1/files/{id}/content");
    let viewer = guest(&f, &owner, &folder, "viewer");
    let viewer = viewer["access_token"].as_str().unwrap();
    let uploader = guest(&f, &owner, &folder, "uploader");
    let ask = || {
        [
            ("a member opens", f.rest(&owner, "GET", &content, None), 200),
            ("a member uploads", upload(&f, &owner, "Monday"), 201),
            ("a guest opens", f.rest(viewer, "GET", &content, None), 200),
            ("a guest sends", submit(&f, &uploader), 204),
        ]
    };

    // What a disk that is not mounted leaves: an empty directory.
    let blobs = f.data_dir().join("blobs");
    let disk = f.data_dir().join("disk");
    std::fs::rename(&blobs, &disk).unwrap();
    std::fs::create_dir(&blobs).unwrap();
    for (who, reply, _) in ask() {
        assert_eq!(reply.status, 503, "{who}: {}", reply.text);
        assert_eq!(reply.body["type"], AWAY, "{who}");
        assert_eq!(
            reply.body["detail"], "Storage is not available right now. Try again later.",
            "{who}"
        );
        assert_eq!(reply.headers["retry-after"], "60", "{who}");
    }
    // Saving to disk leaves the page, so its answer is a page too.
    let save = format!("/api/files/v1/files/{id}/link-download");
    let page = f.form(&save, &format!("access_token={viewer}"), &[]);
    assert_eq!(page.status, 503, "{}", page.text);
    assert_eq!(page.headers["content-type"], "text/html; charset=utf-8");
    assert!(
        page.text
            .contains("<h1>Storage is not available right now</h1>"),
        "{}",
        page.text
    );

    std::fs::remove_dir_all(&blobs).unwrap();
    std::fs::rename(&disk, &blobs).unwrap();
    for (who, reply, status) in ask() {
        assert_eq!(reply.status, status, "{who}: {}", reply.text);
    }
    let saved = f.form(&save, &format!("access_token={viewer}"), &[]);
    assert_eq!((saved.status, saved.text.as_str()), (200, "Sunday"));
    f.stop().await;
}
