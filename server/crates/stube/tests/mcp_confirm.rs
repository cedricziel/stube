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

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use parity::Fixture;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};

const SCOPES: &str = "core:read core:write files:read files:write";
const OLD: &str = "2025-11-25";
const NEW: &str = "2026-07-28";
const REQUIRED: &str = "urn:stube:problem:mcp:confirmation-required";
const CONFLICT: &str = "urn:stube:problem:conflict";
const UNAUTHENTICATED: &str = "urn:stube:problem:unauthenticated";
const DECLINED: &str = "urn:stube:problem:mcp:confirmation-declined";

/// The messages of one response, read as they arrive.
struct Incoming {
    status: u16,
    session: Option<String>,
    lines: BufReader<TcpStream>,
    /// The comments the server sent to keep the connection open.
    keep_alives: usize,
}

impl Incoming {
    /// The next JSON-RPC message, plain or as a server-sent event.
    fn message(&mut self) -> Value {
        loop {
            let mut line = String::new();
            assert_ne!(self.lines.read_line(&mut line).unwrap(), 0, "no message");
            if line.starts_with(':') {
                self.keep_alives += 1;
            }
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
            Self::Accepts => Some(yes()),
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
        let reply = self.post_as(&self.agent, version, session, message);
        assert!(matches!(reply.status, 200 | 202), "{}", reply.status);
        reply
    }

    /// Sends `message` with the access token `agent`.
    fn post_as(
        &self,
        agent: &str,
        version: &str,
        session: Option<&str>,
        message: &Value,
    ) -> Incoming {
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
            agent,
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
        let status = line.split(' ').nth(1).unwrap().parse().unwrap();
        loop {
            line.clear();
            lines.read_line(&mut line).unwrap();
            let Some((name, value)) = line.split_once(':') else {
                return Incoming {
                    status,
                    session,
                    lines,
                    keep_alives: 0,
                };
            };
            if name.eq_ignore_ascii_case("mcp-session-id") {
                session = Some(value.trim().to_owned());
            }
        }
    }

    /// A call that restores the previous save, under a new key.
    fn restore_params(&self) -> Value {
        let saves = self.state().1;
        json!({"name": "files_restore_version", "arguments": {
            "id": self.file, "version": saves["previous"]["version"],
            "if_match": saves["content_etag"], "idempotency_key": uuid::Uuid::now_v7(),
        }})
    }

    /// A new sign-in of the same app.
    fn sign_in(&self) -> String {
        self.server.token("agent", SCOPES, "/mcp", self.server.home)
    }

    /// Runs `sql` on the server's database.
    async fn change(&self, sql: &'static str) {
        let mut tx = self.server.db().instance_tx().await.unwrap();
        sqlx::query(sql).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Asks for the restore as an app that `can_ask` or not, in front of `person`. Returns
    /// the call's result; `None` when the app is still waiting for the person.
    fn restore(&self, version: &str, can_ask: bool, person: Person) -> Option<Value> {
        let capabilities = if can_ask {
            json!({"elicitation": {"form": {}}})
        } else {
            json!({})
        };
        let params = self.restore_params();
        if version == OLD {
            Some(self.restore_in_session(&capabilities, &params, can_ask, person))
        } else {
            self.restore_again(&capabilities, params, can_ask, person)
        }
    }

    /// 2025-11-25: calls in a new session. Returns its ID and what the call answers with.
    fn call_in_session(&self, capabilities: &Value, params: &Value) -> (String, Incoming) {
        let start = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": OLD, "capabilities": capabilities,
            "clientInfo": {"name": "scripted", "version": "1"},
        }});
        let session = self.post(OLD, None, &start).session.unwrap();
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.post(OLD, Some(&session), &ready);
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": params});
        let stream = self.post(OLD, Some(&session), &call);
        (session, stream)
    }

    /// [`Self::call_in_session`] up to the question that comes while the call waits.
    fn waiting(&self, params: &Value) -> Waiting<'_> {
        let (session, mut stream) =
            self.call_in_session(&json!({"elicitation": {"form": {}}}), params);
        let question = stream.message();
        assert_eq!(question["method"], "elicitation/create", "{question}");
        self.check_question(&question["params"]);
        Waiting {
            home: self,
            session,
            question: question["id"].clone(),
            stream,
        }
    }

    fn restore_in_session(
        &self,
        capabilities: &Value,
        params: &Value,
        can_ask: bool,
        person: Person,
    ) -> Value {
        if !can_ask {
            let (_, mut stream) = self.call_in_session(capabilities, params);
            return stream.message()["result"].clone();
        }
        let waiting = self.waiting(params);
        match person.answer() {
            Some(answer) => waiting.answered(&answer),
            None => waiting.result().0,
        }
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
            format!(
                "Restore an earlier save: file \"Budget.txt\" ({})",
                self.file
            )
        );
    }
}

/// A call that waits for its question to be answered.
struct Waiting<'a> {
    home: &'a Home,
    session: String,
    question: Value,
    stream: Incoming,
}

impl Waiting<'_> {
    /// Sends `answer` with the access token `agent`; returns the status it got.
    fn answer_as(&self, agent: &str, answer: &Value) -> u16 {
        let reply = json!({"jsonrpc": "2.0", "id": self.question, "result": answer});
        self.home
            .post_as(agent, OLD, Some(&self.session), &reply)
            .status
    }

    /// The call's result after `answer`.
    fn answered(self, answer: &Value) -> Value {
        let agent = self.home.agent.clone();
        assert_eq!(self.answer_as(&agent, answer), 202);
        self.result().0
    }

    /// The call's result without sending an answer, and how often the server kept the
    /// connection open meanwhile.
    fn result(mut self) -> (Value, usize) {
        let result = self.stream.message()["result"].clone();
        (result, self.stream.keep_alives)
    }
}

fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

fn problem(result: &Value) -> &str {
    assert_eq!(result["isError"], true, "{result}");
    result["_meta"]["dev.stube/problem"]["type"]
        .as_str()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_names_the_choice_in_the_persons_language() {
    let home = Home::new().await;
    home.change("UPDATE core.accounts SET language = 'de'")
        .await;

    let unable = home.restore(NEW, false, Person::Accepts).unwrap();

    let text = unable["content"][0]["text"].as_str().unwrap();
    assert!(
        text.ends_with("tick \"Löschen oder Überschreiben ohne Nachfrage erlauben\"."),
        "{text}"
    );
    home.server.stop().await;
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

/// A sign-in that ends while the question is open takes the call with it: its own yes is
/// refused, and one from a newer sign-in of the same app does not run the call either.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_after_signing_out_changes_nothing() {
    let home = Home::new().await;
    let before = home.state();
    let params = home.restore_params();

    let waiting = home.waiting(&params);
    // What "Sign out everywhere" records for each of the person's sign-ins.
    let claims = home.agent.split('.').nth(1).unwrap();
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap();
    let mut tx = home.server.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         VALUES ($1::text::uuid, now(), now() + interval '1 hour')",
    )
    .bind(claims["sid"].as_str().unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(waiting.answer_as(&home.agent, &yes()), 401);
    assert_eq!(waiting.answer_as(&home.sign_in(), &yes()), 202);
    assert_eq!(problem(&waiting.result().0), UNAUTHENTICATED);
    assert_eq!(home.state(), before);
    home.server.stop().await;
}

/// Neither a disabled account nor a removed member can say yes any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_without_access_is_refused() {
    let home = Home::new().await;
    let before = home.state();
    let mut params = home.restore_params();

    let waiting = home.waiting(&params);
    home.change("UPDATE core.accounts SET status = 'disabled'")
        .await;
    assert_eq!(waiting.answer_as(&home.agent, &yes()), 401);
    home.change("UPDATE core.accounts SET status = 'active'")
        .await;
    drop(waiting);
    assert_eq!(home.state(), before, "account disabled");

    params["arguments"]["idempotency_key"] = json!("removed");
    let waiting = home.waiting(&params);
    home.change("DELETE FROM core.memberships").await;
    assert_eq!(waiting.answer_as(&home.agent, &yes()), 401);
    // The server would wait for the open call before it stops.
    drop(waiting);
    home.server.stop().await;
}

/// The key of a waiting call is reserved for a minute. A retry within it is refused, and
/// a later one asks again and takes the key over, so the first call can no longer run.
#[tokio::test(flavor = "multi_thread")]
async fn a_retry_during_the_question_runs_the_call_once() {
    let home = Home::new().await;
    let before = home.state();
    let params = home.restore_params();
    let forms = json!({"elicitation": {"form": {}}});

    let first = home.waiting(&params);
    let early = home.call_in_session(&forms, &params).1.message()["result"].clone();
    assert_eq!(problem(&early), CONFLICT);

    // As if a minute had passed.
    let scope = TxScope::for_job(home.server.home, "test.key");
    let mut tx = ModuleTxSource::core(home.server.db().clone())
        .begin(&scope)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.idempotency_keys SET locked_until = now() - interval '1 second' \
         WHERE state = 'in_flight'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let second = home.waiting(&params);
    assert_eq!(problem(&first.answered(&yes())), CONFLICT);
    assert_eq!(home.state(), before, "the first call lost its key");

    let ran = second.answered(&yes());
    assert_ne!(ran["isError"], true, "{ran}");
    let after = home.state();
    assert_ne!(after, before);

    // The stored answer comes back without a question or a second run.
    let again = home.call_in_session(&forms, &params).1.message()["result"].clone();
    assert_eq!(again["structuredContent"], ran["structuredContent"]);
    assert_eq!(home.state(), after);
    home.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "waits the five minutes a question stays open"]
async fn an_unanswered_question_in_an_older_session_ends_as_a_no() {
    let home = Home::new().await;
    let before = home.state();
    let asked = Instant::now();

    let (result, keep_alives) = home.waiting(&home.restore_params()).result();

    assert_eq!(problem(&result), DECLINED);
    assert!(asked.elapsed() >= Duration::from_secs(300));
    // One every 15 seconds: a proxy that cuts idle connections after a minute never does.
    assert!(keep_alives >= 15, "{keep_alives}");
    assert_eq!(home.state(), before);
    home.server.stop().await;
}
