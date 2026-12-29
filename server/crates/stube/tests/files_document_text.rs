//! The text of an office document through REST and MCP (files-open-known-types group 5), on a
//! whole server. A script stands in for the sandbox launcher: it notes each start and answers by
//! what the file says. The `real_` test runs the real reader in the real launcher.
#![cfg(all(feature = "files", unix))]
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

use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parity::{Fixture, Reply, request_bytes};
use serde_json::{Value, json};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write";
const NO_TEXT: &str = "urn:stube:problem:files:no-text";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
/// The launcher starts in the work directory, beside the copied file.
const LAUNCHER: &str = r#"#!/bin/sh
echo "$PWD" >>"${0%/*}/started"
read -r content <../source
case "$content" in
LETTER*) printf '{"blocks":[{"kind":"heading","level":1,"text":"Class trip"},{"kind":"table","rows":[["Bus","12"]]}],"truncated":false}' ;;
SLOW*)
    sleep 9.5 &
    echo $! >"${0%/*}/slow"
    wait
    ;;
FULL*) exit 123 ;;
*) exit 3 ;;
esac
"#;

struct World {
    f: Fixture,
    dir: tempfile::TempDir,
    owner: String,
    root: String,
}

impl World {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let reader = [("STUBE_MODULES__FILES__DOCUMENT_TEXT_PATH", "/bin/cat")];
        let launcher = dir.path().join("launcher");
        std::fs::write(&launcher, LAUNCHER).unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self::start(dir, &launcher, &reader).await
    }

    async fn start(dir: tempfile::TempDir, launcher: &Path, env: &[(&str, &str)]) -> Self {
        let launcher = launcher.to_str().unwrap();
        let mut env = env.to_vec();
        env.push(("STUBE_MODULES__FILES__SANDBOX_RUNNER_PATH", launcher));
        let files = Box::new(stube_files::Files::default());
        let f = Fixture::with_modules_and_env(vec![files], &env).await;
        let owner = f.token("user", SCOPES, "/api", f.home);
        let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
        let root = spaces.body["items"][0]["root"].as_str().unwrap().to_owned();
        Self {
            f,
            dir,
            owner,
            root,
        }
    }

    fn file(&self, name: &str, content: impl AsRef<[u8]>) -> Value {
        let content = content.as_ref();
        let headers = [
            ("Authorization", format!("Bearer {}", self.owner)),
            ("Content-Length", content.len().to_string()),
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "application/octet-stream".to_owned()),
        ];
        let headers = headers.map(|(name, value)| (name.to_owned(), value));
        let upload = request_bytes(&self.f.addr, "POST", "/api/v1/uploads", &headers, content);
        assert_eq!(upload.status, 201, "{}", upload.text);
        let body = json!({"parent": self.root, "name": name, "blob": upload.body["blake3"]});
        self.create("/api/files/v1/files", body)["id"].clone()
    }

    fn create(&self, path: &str, body: Value) -> Value {
        let key = Uuid::now_v7().to_string();
        let reply = self
            .f
            .rest_with_idempotency(&self.owner, "POST", path, Some(body), &key);
        assert_eq!(reply.status, 201, "{}", reply.text);
        reply.body
    }

    fn text(&self, token: &str, id: &Value) -> Reply {
        self.f.rest(token, "GET", &path(id), None)
    }

    fn tool(&self, token: &str, id: &Value) -> Reply {
        self.f
            .mcp_call(token, "files_read_text", &json!({"id": id}))
    }

    fn agent(&self) -> String {
        self.f.token("agent", SCOPES, "/mcp", self.f.home)
    }

    /// The work directories the launcher was started in.
    fn started(&self) -> Vec<PathBuf> {
        std::fs::read_to_string(self.dir.path().join("started"))
            .unwrap_or_default()
            .lines()
            .map(PathBuf::from)
            .collect()
    }
}

fn path(id: &Value) -> String {
    let id = id.as_str().unwrap().rsplit(':').next().unwrap();
    format!("/api/files/v1/files/{id}/text")
}

/// The tool failed with `problem`.
fn refused(reply: &Reply, status: u16, problem: &str) {
    assert_eq!(reply.body["result"]["isError"], true, "{}", reply.text);
    assert_eq!(reply.tool_problem()["type"], problem, "{}", reply.text);
    assert_eq!(reply.tool_problem()["status"], status, "{}", reply.text);
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Asks for the text on a connection the test can drop.
fn ask(w: &World, id: &Value) -> std::net::TcpStream {
    let mut connection = std::net::TcpStream::connect(&w.f.addr).unwrap();
    write!(
        connection,
        "GET {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\n\r\n",
        path(id),
        w.f.addr,
        w.owner
    )
    .unwrap();
    connection
}

#[tokio::test(flavor = "multi_thread")]
async fn text_rest_mcp_parity() {
    let w = World::new().await;
    let agent = w.agent();
    for name in [
        "Letter.docx",
        "Letter.ODT",
        "Budget.xlsx",
        "Budget.ods",
        "Trip.pptx",
        "Trip.odp",
    ] {
        let id = w.file(name, format!("LETTER {name}\n"));
        let rest = w.text(&w.owner, &id);
        assert_eq!(rest.status, 200, "{}", rest.text);
        assert_eq!(
            rest.body,
            json!({"truncated": false, "blocks": [
                {"kind": "heading", "level": 1, "text": "Class trip"},
                {"kind": "table", "rows": [["Bus", "12"]]},
            ]})
        );
        let mcp = w.tool(&agent, &id);
        assert_eq!(mcp.structured(), &rest.body, "{}", mcp.text);
    }
    let started = w.started();
    assert_eq!(started.len(), 12);
    // Nothing of a document stays behind.
    until("the scratch files are removed", || {
        started.iter().all(|work| !work.parent().unwrap().exists())
    })
    .await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_view_no_reader_starts() {
    let w = World::new().await;
    let id = w.file("Letter.docx", "LETTER\n");
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    w.f.join_other().await;
    let nowhere = json!("stube:files:file:0190aa00-0000-7000-8000-000000000001");
    for (token, id) in [
        (w.f.token_for(member, "user", SCOPES, "/api"), &id),
        (w.f.token("user", SCOPES, "/api", w.f.other), &id),
        (w.owner.clone(), &nowhere),
    ] {
        let reply = w.text(&token, id);
        assert_eq!(reply.status, 404, "{}", reply.text);
        assert_eq!(reply.body["type"], NOT_FOUND);
    }
    let reply = w.tool(&w.f.token_for(member, "agent", SCOPES, "/mcp"), &id);
    refused(&reply, 404, NOT_FOUND);
    let blind = w.f.token("user", "core:read", "/api", w.f.home);
    assert_eq!(w.text(&blind, &id).status, 403);
    assert_eq!(w.started(), Vec::<PathBuf>::new());
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_link_gets_no_text() {
    let w = World::new().await;
    let id = w.file("Letter.docx", "LETTER\n");
    let made = w.create(
        "/api/v1/share-links",
        json!({"object": id, "role": "viewer"}),
    );
    let redeemed = w.f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": made["token"]})),
    );
    let link = redeemed.body["access_token"].as_str().unwrap();
    let content = path(&id).replace("/text", "/content");
    assert_eq!(w.f.rest(link, "GET", &content, None).status, 200);
    let reply = w.text(link, &id);
    assert_eq!(reply.status, 404, "{}", reply.text);
    assert_eq!(reply.body["type"], NOT_FOUND);
    assert_eq!(w.started(), Vec::<PathBuf>::new());
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_protected_file_has_no_text() {
    let w = World::new().await;
    let agent = w.agent();
    let protected = w.file("Protected.docx", "\u{1}\n");
    let picture = w.file("Beach.jpg", "LETTER\n");
    let full = w.file("Letter.odt", "FULL\n");
    for (id, status, problem) in [
        (&protected, 404, NO_TEXT),
        (&picture, 404, NO_TEXT),
        (&full, 507, "urn:stube:problem:insufficient-storage"),
    ] {
        let reply = w.text(&w.owner, id);
        assert_eq!(reply.status, status, "{}", reply.text);
        assert_eq!(reply.body["type"], problem);
        refused(&w.tool(&agent, id), status, problem);
    }
    // The picture was never given to the reader.
    assert_eq!(w.started().len(), 4);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_reader_waits_its_turn() {
    let w = World::new().await;
    let (slow, letter) = (
        w.file("Slow.docx", "SLOW\n"),
        w.file("Letter.docx", "LETTER\n"),
    );
    let first = ask(&w, &slow);
    until("the first starts", || w.started().len() == 1).await;
    let second = w.text(&w.owner, &letter);
    assert_eq!(second.status, 202, "{}", second.text);
    assert_eq!(second.headers["retry-after"], "3");
    assert_eq!(second.body, json!({"waiting": true}));
    assert_eq!(w.tool(&w.agent(), &letter).structured(), &second.body);
    assert_eq!(w.started().len(), 1);
    drop(first);
    until("its turn comes", || w.text(&w.owner, &letter).status == 200).await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_stops_the_reader() {
    let w = World::new().await;
    let id = w.file("Slow.docx", "SLOW\n");
    let connection = ask(&w, &id);
    let noted = w.dir.path().join("slow");
    until("the reader runs", || {
        std::fs::read_to_string(&noted).is_ok_and(|pid| pid.ends_with('\n'))
    })
    .await;
    let pid = std::fs::read_to_string(&noted).unwrap();
    let running = || {
        // A killed process may stay as a zombie where nothing collects it.
        std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|stat| !stat.contains(") Z "))
    };
    if cfg!(target_os = "linux") {
        assert!(running());
    }
    drop(connection);
    until("the program is stopped", || !running()).await;
    let work = w.started().remove(0);
    until("its files are gone", || !work.parent().unwrap().exists()).await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, the sandbox launcher and stube-document-text beside it"]
async fn real_letter_through_rest_and_mcp() {
    let launcher = std::env::var("STUBE_PHOTOS_SANDBOX").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let w = World::start(dir, Path::new(&launcher), &[]).await;
    let mut letter = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    letter.start_file("content.xml", options).unwrap();
    letter
        .write_all(
            br#"<office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text><text:h text:outline-level="1">Class trip</text:h><text:p>We leave on Monday.</text:p></office:text></office:body></office:document-content>"#,
        )
        .unwrap();
    let id = w.file("Letter.odt", letter.finish().unwrap().into_inner());
    let rest = w.text(&w.owner, &id);
    assert_eq!(rest.status, 200, "{}", rest.text);
    assert_eq!(
        rest.body,
        json!({"truncated": false, "blocks": [
            {"kind": "heading", "level": 1, "text": "Class trip"},
            {"kind": "paragraph", "text": "We leave on Monday."},
        ]})
    );
    assert_eq!(w.tool(&w.agent(), &id).structured(), &rest.body);

    let broken = w.file("Broken.docx", "not a document");
    assert_eq!(w.text(&w.owner, &broken).body["type"], NO_TEXT);
    w.f.stop().await;
}
