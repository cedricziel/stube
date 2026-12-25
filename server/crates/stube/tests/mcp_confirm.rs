//! A scripted MCP client asks a real server to restore a file's previous save, over both
//! protocol versions: only a "yes" changes the file.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::fmt::Write as _;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use parity::Fixture;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};

const SCOPES: &str = "core:read core:write files:read files:write";
const OLD: &str = "2025-11-25";
const NEW: &str = "2026-07-28";
const REQUIRED: &str = "urn:stube:problem:mcp:confirmation-required";
const DECLINED: &str = "urn:stube:problem:mcp:confirmation-declined";

/// The messages of one response, read as they arrive.
struct Incoming {
    session: Option<String>,
    lines: BufReader<TcpStream>,
}

impl Incoming {
    /// The next JSON-RPC message, plain or as a server-sent event.
    fn message(&mut self) -> Value {
        loop {
            let mut line = String::new();
            assert_ne!(self.lines.read_line(&mut line).unwrap(), 0, "no message");
            let text = line.strip_prefix("data:").unwrap_or(&line).trim();
            if let Ok(message @ Value::Object(_)) = serde_json::from_str(text) {
                return message;
            }
        }
    }
}

/// How the person reacts to the question.
#[derive(Clone, Copy)]
enum Person {
    Accepts,
    Declines,
    /// Never answers.
    Silent,
}

impl Person {
    fn answer(self) -> Option<Value> {
        match self {
            Self::Accepts => Some(json!({"action": "accept", "content": {"confirm": true}})),
            Self::Declines => Some(json!({"action": "decline"})),
            Self::Silent => None,
        }
    }
}

/// A household with a file that has two saves, and an agent approved without the box.
struct Home {
    server: Fixture,
    user: String,
    agent: String,
    file: String,
}

impl Home {
    async fn new() -> Self {
        let server = Fixture::with_modules_and_env(
            vec![Box::new(stube_files::Files::default())],
            &[("STUBE_MODULES__FILES__ENABLED", "true")],
        )
        .await;
        let scope = TxScope::for_job(server.home, "test.approval");
        let mut tx = ModuleTxSource::core(server.db().clone())
            .begin(&scope)
            .await
            .unwrap();
        sqlx::query("UPDATE core.mcp_approvals SET unattended_writes = false")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let user = server.token("user", SCOPES, "/api", server.home);
        let agent = server.token("agent", SCOPES, "/mcp", server.home);
        let spaces = server.rest(&user, "GET", "/api/files/v1/spaces", None);
        let made = server.mcp_call(
            &agent,
            "files_write",
            &json!({
                "parent": spaces.body["items"][0]["root"], "name": "Budget.txt",
                "content": "first", "private_home_only": true, "idempotency_key": "create",
            }),
        );
        let file = made.structured()["id"].as_str().unwrap().to_owned();
        let home = Self {
            server,
            user,
            agent,
            file,
        };
        let upload = home.server.rest_with_headers(
            &home.user,
            "POST",
            "/api/v1/uploads",
            &[
                ("Upload-Complete", "?1".to_owned()),
                ("Upload-Length", "1".to_owned()),
                ("Content-Type", "text/plain".to_owned()),
            ],
            Some("2"),
        );
        let save = home.server.rest(
            &home.user,
            "PUT",
            &home.path("content"),
            Some(json!({"blob": upload.body["blake3"]})),
        );
        assert_eq!(save.status, 200, "{}", save.text);
        home
    }

    fn path(&self, end: &str) -> String {
        let id = self.file.rsplit(':').next().unwrap();
        format!("/api/files/v1/files/{id}/{end}")
    }

    /// Everything a restore would change: the content and the saves with their versions.
    fn state(&self) -> (String, Value) {
        let read = |end| self.server.rest(&self.user, "GET", &self.path(end), None);
        (read("content").text, read("versions").body)
    }

    fn post(&self, version: &str, session: Option<&str>, message: &Value) -> Incoming {
        let body = message.to_string();
        let mut stream = TcpStream::connect(&self.server.addr).unwrap();
        // Longer than the five minutes a question stays open.
        stream
            .set_read_timeout(Some(Duration::from_secs(330)))
            .unwrap();
        let mut head = format!(
            "POST /mcp HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\
             Authorization: Bearer {}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\n\
             MCP-Protocol-Version: {version}\r\nContent-Length: {}\r\n",
            self.server.addr,
            self.agent,
            body.len()
        );
        if version == NEW {
            head.push_str("Mcp-Method: tools/call\r\nMcp-Name: files_restore_version\r\n");
        }
        if let Some(session) = session {
            write!(head, "Mcp-Session-Id: {session}\r\n").unwrap();
        }
        write!(stream, "{head}\r\n{body}").unwrap();
        let mut lines = BufReader::new(stream);
        let mut session = None;
        let mut line = String::new();
        lines.read_line(&mut line).unwrap();
        assert!(line.contains(" 200 ") || line.contains(" 202 "), "{line}");
        loop {
            line.clear();
            lines.read_line(&mut line).unwrap();
            let Some((name, value)) = line.split_once(':') else {
                return Incoming { session, lines };
            };
            if name.eq_ignore_ascii_case("mcp-session-id") {
                session = Some(value.trim().to_owned());
            }
        }
    }

    /// Asks for the restore as an app that `can_ask` or not, in front of `person`. Returns
    /// the call's result; `None` when the app is still waiting for the person.
    fn restore(&self, version: &str, can_ask: bool, person: Person) -> Option<Value> {
        let saves = self.state().1;
        let capabilities = if can_ask {
            json!({"elicitation": {"form": {}}})
        } else {
            json!({})
        };
        let params = json!({"name": "files_restore_version", "arguments": {
            "id": self.file, "version": saves["previous"]["version"],
            "if_match": saves["content_etag"], "idempotency_key": uuid::Uuid::now_v7(),
        }});
        if version == OLD {
            Some(self.restore_in_session(&capabilities, &params, can_ask, person))
        } else {
            self.restore_again(&capabilities, params, can_ask, person)
        }
    }

    /// 2025-11-25: the question comes while the call waits.
    fn restore_in_session(
        &self,
        capabilities: &Value,
        params: &Value,
        can_ask: bool,
        person: Person,
    ) -> Value {
        let start = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": OLD, "capabilities": capabilities,
            "clientInfo": {"name": "scripted", "version": "1"},
        }});
        let session = self.post(OLD, None, &start).session.unwrap();
        let session = Some(session.as_str());
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.post(OLD, session, &ready);
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": params});
        let mut stream = self.post(OLD, session, &call);
        if can_ask {
            let question = stream.message();
            assert_eq!(question["method"], "elicitation/create", "{question}");
            self.check_question(&question["params"]);
            if let Some(answer) = person.answer() {
                let reply = json!({"jsonrpc": "2.0", "id": question["id"], "result": answer});
                self.post(OLD, session, &reply);
            }
        }
        stream.message()["result"].clone()
    }

    /// 2026-07-28: the question is the result, and the call is sent again with the answer.
    fn restore_again(
        &self,
        capabilities: &Value,
        mut params: Value,
        can_ask: bool,
        person: Person,
    ) -> Option<Value> {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": NEW,
            "io.modelcontextprotocol/clientCapabilities": capabilities,
        });
        let send = |params: &Value| {
            let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": params});
            self.post(NEW, None, &call).message()["result"].clone()
        };
        let first = send(&params);
        if !can_ask {
            return Some(first);
        }
        assert_eq!(first["resultType"], "input_required", "{first}");
        self.check_question(&first["inputRequests"]["confirm"]["params"]);
        params["requestState"] = first["requestState"].clone();
        let Some(answer) = person.answer() else {
            // Sending the call again without an answer only asks again.
            let again = send(&params);
            assert_eq!(again["resultType"], "input_required", "{again}");
            return None;
        };
        params["inputResponses"] = json!({"confirm": answer});
        Some(send(&params))
    }

    fn check_question(&self, params: &Value) {
        assert_eq!(
            params["message"],
            format!("Restore previous save: 1 object: {}", self.file)
        );
    }
}

fn problem(result: &Value) -> &str {
    assert_eq!(result["isError"], true, "{result}");
    result["_meta"]["dev.stube/problem"]["type"]
        .as_str()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_yes_restores_the_previous_save() {
    let home = Home::new().await;
    for version in [OLD, NEW] {
        let before = home.state();
        assert!(before.1["previous"]["version"].is_number(), "{}", before.1);

        let unable = home.restore(version, false, Person::Accepts).unwrap();
        assert_eq!(problem(&unable), REQUIRED, "{version}");
        assert_eq!(home.state(), before, "{version}: unable to ask");

        let declined = home.restore(version, true, Person::Declines).unwrap();
        assert_eq!(problem(&declined), DECLINED, "{version}");
        assert_eq!(home.state(), before, "{version}: declined");

        let accepted = home.restore(version, true, Person::Accepts).unwrap();
        assert_ne!(accepted["isError"], true, "{version}: {accepted}");
        let after = home.state();
        assert_ne!(after, before, "{version}: accepted");
        // The two saves swapped places.
        assert_eq!(after.0, if version == OLD { "first" } else { "2" });
    }
    home.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_question_changes_nothing() {
    let home = Home::new().await;
    let before = home.state();

    assert_eq!(home.restore(NEW, true, Person::Silent), None);

    assert_eq!(home.state(), before);
    home.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "waits the five minutes a question stays open"]
async fn an_unanswered_question_in_an_older_session_ends_as_a_no() {
    let home = Home::new().await;
    let before = home.state();
    let asked = Instant::now();

    let result = home.restore(OLD, true, Person::Silent).unwrap();

    assert_eq!(problem(&result), DECLINED);
    assert!(asked.elapsed() >= Duration::from_secs(300));
    assert_eq!(home.state(), before);
    home.server.stop().await;
}
