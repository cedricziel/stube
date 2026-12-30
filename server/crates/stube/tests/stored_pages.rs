//! Every way to a file in Files keeps a page or script in it from running at the server's own
//! address, where Stube's pages keep their storage.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[expect(
    dead_code,
    reason = "a computer with files, not the calendar phone the helper starts with"
)]
#[path = "common/phone.rs"]
mod phone;

use parity::{Fixture, Reply};
use phone::Phone;
use serde_json::{Value, json};

const FILES: [(&str, &str); 6] = [
    ("page.html", "text/html"),
    ("page.xhtml", "application/xhtml+xml"),
    ("picture.svg", "image/svg+xml"),
    ("data.xml", "application/xml"),
    ("code.js", "text/javascript"),
    ("style.css", "text/css"),
];
const TEXT: &str = "<script>alert(1)</script>";

fn create(f: &Fixture, token: &str, path: &str, body: Value, key: &str) -> Value {
    let reply = f.rest_with_idempotency(token, "POST", path, Some(body), key);
    assert_eq!(reply.status, 201, "{path}: {}", reply.text);
    reply.body
}

fn upload(f: &Fixture, token: &str, media_type: &str) -> Value {
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", TEXT.len().to_string()),
        ("Content-Type", media_type.to_owned()),
    ];
    let reply = f.rest_with_headers(token, "POST", "/api/v1/uploads", &headers, Some(TEXT));
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body["blake3"].clone()
}

fn local(id: &Value) -> &str {
    id.as_str().unwrap().rsplit(':').next().unwrap()
}

/// `reply` has the stored bytes, and a browser neither shows nor runs them.
fn is_kept_out(at: &str, reply: &Reply, status: u16) {
    assert_eq!(reply.status, status, "{at}: {}", reply.text);
    let header = |name: &str| reply.headers.get(name).map_or("", String::as_str);
    assert!(
        header("content-security-policy")
            .split([';', ','])
            .any(|part| part.trim() == "sandbox"),
        "{at}: {}",
        header("content-security-policy")
    );
    assert_eq!(header("x-content-type-options"), "nosniff", "{at}");
    assert_eq!(header("content-type"), "application/octet-stream", "{at}");
    assert!(
        header("content-disposition").starts_with("attachment"),
        "{at}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_way_to_a_stored_file_is_sandboxed() {
    let f = Fixture::with_modules_and_env(
        vec![Box::new(stube_files::Files::default())],
        &[("STUBE_MODULES__FILES__ENABLED", "true")],
    )
    .await;
    let scopes = "core:read core:write files:read files:write";
    let owner = f.token_for(f.account, "user", scopes, "/api");
    let computer = Phone::scoped(&f, f.account, &["files:read"]).await;
    let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
    let root = &spaces.body["items"][0]["root"];
    let body = json!({"parent": root, "name": "Pages"});
    let folder = create(&f, &owner, "/api/files/v1/folders", body, "folder")["id"].clone();
    let body = json!({"object": folder, "role": "viewer"});
    let made = create(&f, &owner, "/api/v1/share-links", body, "link");
    let redeemed = f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": made["token"]})),
    );
    let guest = redeemed.body["access_token"].as_str().unwrap();

    for (name, media_type) in FILES {
        let hash = upload(&f, &owner, media_type);
        let body = json!({"parent": folder, "name": name, "blob": hash});
        let file = create(&f, &owner, "/api/files/v1/files", body, name)["id"].clone();
        let at = format!("/api/files/v1/files/{}", local(&file));
        let blob = format!(
            "/api/v1/blobs/{}?via={}",
            hash.as_str().unwrap(),
            file.as_str().unwrap()
        );

        for (who, token) in [("owner", owner.as_str()), ("link", guest)] {
            for query in ["", "?disposition=inline"] {
                let path = format!("{at}/content{query}");
                let whole = f.rest(token, "GET", &path, None);
                is_kept_out(&format!("{who} {name}{query}"), &whole, 200);
                assert_eq!(whole.text, TEXT);
                let range = [("Range", "bytes=0-7".to_owned())];
                let part = f.rest_with_headers(token, "GET", &path, &range, None);
                is_kept_out(&format!("{who} part of {name}{query}"), &part, 206);
            }
        }
        is_kept_out(
            &format!("blob of {name}"),
            &f.rest(&owner, "GET", &blob, None),
            200,
        );
        let form = f.form(
            &format!("{at}/link-download"),
            &format!("access_token={guest}"),
            &[],
        );
        is_kept_out(&format!("form for {name}"), &form, 200);
        let dav = format!("/dav/files/home/Pages/{name}");
        let read = computer.send("GET", &dav, &[], "");
        is_kept_out(&format!("WebDAV {name}"), &read, 200);
        assert_eq!(read.text, TEXT);
        let part = computer.send("GET", &dav, &[("Range", "bytes=0-7")], "");
        is_kept_out(&format!("WebDAV part of {name}"), &part, 206);
    }

    // An earlier text is JSON, so its markup is never a page.
    let hash = upload(&f, &owner, "text/markdown");
    let body = json!({"parent": folder, "name": "Note.md", "blob": hash});
    let note = create(&f, &owner, "/api/files/v1/files", body, "note")["id"].clone();
    let at = format!("/api/files/v1/files/{}", local(&note));
    let listed = f.rest(&owner, "GET", &format!("{at}/versions"), None);
    let version = listed.body["items"][0]["version"].as_i64().unwrap_or(1);
    let read = f.rest(
        &owner,
        "GET",
        &format!("{at}/versions/{version}/text"),
        None,
    );
    assert!(read.headers["content-type"].starts_with("application/"));
    assert!(read.headers["content-type"].contains("json"));
    assert!(read.headers["content-security-policy"].contains("sandbox"));
    assert_eq!(read.headers["x-content-type-options"], "nosniff");
    f.stop().await;
}
