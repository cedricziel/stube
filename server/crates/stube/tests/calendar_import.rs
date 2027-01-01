//! Importing a whole calendar file, through REST and MCP.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use household::{MARCH, callers, demote, enable, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use std::{
    io::{Read as _, Write as _},
    net::TcpStream,
    time::{Duration, Instant},
};
use stube_sdk::{AccountId, db::sqlx};
use uuid::Uuid;

const TOOL: &str = "calendar_import_events";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const SHARED: &str = "Household, seen by all but guests";
const OWN: &str = "Private, seen only by you";
const PLAIN: &str = "";
const PREVIEW: &str = "?dry_run=true";

/// Someone with a session and an assistant, and their calendars.
struct Person {
    account: AccountId,
    rest: String,
    agent: String,
    shared: String,
    private: String,
}

impl Person {
    fn new(f: &Fixture, account: AccountId, (rest, agent): (String, String)) -> Self {
        let listed = f.rest(&rest, "GET", "/api/calendar/v1/calendars", None);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let of = |kind: &str| {
            let items = listed.body["items"].as_array().unwrap();
            let found = items.iter().find(|item| item["kind"] == kind);
            found.map_or_else(String::new, |item| item["id"].as_str().unwrap().to_owned())
        };
        let (shared, private) = (of("shared"), of("private"));
        Self {
            account,
            rest,
            agent,
            shared,
            private,
        }
    }

    async fn joined(f: &Fixture) -> Self {
        let account = f.new_member().await;
        f.approve_account(account).await;
        let scopes = "core:read calendar:read calendar:write";
        let token = |kind, path| f.token_for(account, kind, scopes, path);
        Self::new(f, account, (token("user", "/api"), token("agent", "/mcp")))
    }

    fn import(&self, f: &Fixture, calendar: &str, choices: &str, file: &str) -> Reply {
        let headers = [("Content-Type", "text/calendar".to_owned())];
        let path = address(calendar, choices);
        f.rest_with_headers(&self.rest, "POST", &path, &headers, Some(file))
    }

    fn ask(&self, f: &Fixture, args: &Value) -> Reply {
        f.mcp_call_as(&self.agent, TOOL, args, &json!({"elicitation": {}}))
    }

    fn answer(&self, f: &Fixture, args: &Value, asked: &Reply, answer: &Value) -> Reply {
        let params = json!({"arguments": args,
                            "requestState": asked.body["result"]["requestState"],
                            "inputResponses": {"confirm": answer}});
        f.mcp_call_params(&self.agent, TOOL, params, &json!({"elicitation": {}}))
    }

    /// Imports through the assistant and agrees to its question.
    fn tool(&self, f: &Fixture, args: &Value) -> Reply {
        let asked = self.ask(f, args);
        if asked.body["result"]["requestState"].is_null() {
            return asked;
        }
        let yes = json!({"action": "accept", "content": {"confirm": true}});
        self.answer(f, args, &asked, &yes)
    }

    fn question(&self, f: &Fixture, args: &Value) -> String {
        let asked = self.ask(f, args);
        let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        assert!(message.is_string(), "{}", asked.text);
        message.as_str().unwrap().to_owned()
    }
}

fn address(calendar: &str, choices: &str) -> String {
    let id = calendar.rsplit(':').next().unwrap();
    format!("/api/calendar/v1/calendars/{id}/import{choices}")
}

fn args(calendar: &str, file: &str, more: &Value) -> Value {
    let mut args = json!({"calendar": calendar, "ical": file, "dry_run": false,
                          "idempotency_key": Uuid::now_v7().to_string()});
    for (name, value) in more.as_object().unwrap() {
        args[name] = value.clone();
    }
    args
}

fn event(uid: &str, more: &str) -> String {
    format!(
        "BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20270101T000000Z\r\n\
         DTSTART:20270323T090000Z\r\n{more}END:VEVENT\r\n"
    )
}

fn file(parts: &[String]) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Export//EN\r\nMETHOD:PUBLISH\r\n\
         {}END:VCALENDAR\r\n",
        parts.concat()
    )
}

fn secret() -> String {
    event("secret", "SUMMARY:Clinic\r\nCLASS:PRIVATE\r\n")
}

fn mixed() -> String {
    file(&[
        event("choir", "SUMMARY:Choir\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n"),
        event(
            "choir",
            "RECURRENCE-ID:20270330T090000Z\r\nSUMMARY:Choir trip\r\n",
        ),
        secret(),
        "BEGIN:VTODO\r\nUID:task\r\nSUMMARY:Buy milk\r\nEND:VTODO\r\n".to_owned(),
        event("dentist", "SUMMARY:Dentist\r\nX-UNKNOWN;A=1:kept\r\n"),
    ])
}

fn counts(report: &Value) -> [u64; 5] {
    ["new", "same", "different", "replaced", "private"].map(|name| report[name].as_u64().unwrap())
}

/// Every stored event: whose calendar, UID, revision and text.
async fn stored(f: &Fixture) -> Vec<(Option<Uuid>, String, Uuid, String)> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT calendar_id,uid,etag,payload FROM m_calendar.events ORDER BY calendar_id,uid",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows
}

/// The report without what a preview and an import may differ in.
fn plain(report: &Value) -> Value {
    let mut report = report.clone();
    report["dry_run"] = Value::Null;
    report
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_parity() {
    let f = enabled().await;
    let ben = Person::new(&f, f.account, callers(&f));
    let anna = Person::joined(&f).await;
    let source = mixed();
    let preview = anna.import(&f, &anna.private, PREVIEW, &source);
    assert_eq!(preview.status, 200, "{}", preview.text);
    let asked = anna.tool(&f, &args(&anna.private, &source, &json!({"dry_run": true})));
    assert_eq!(asked.structured(), &preview.body, "{}", asked.text);

    let done = anna.import(&f, &anna.private, PLAIN, &source);
    assert_eq!(done.status, 200, "{}", done.text);
    assert_eq!(plain(&done.body), plain(&preview.body));
    assert_eq!(counts(&done.body), [3, 0, 0, 0, 1]);
    let task = json!([{"reason": "task", "count": 1,
                       "parts": [{"line": 26, "title": "Buy milk"}]}]);
    assert_eq!(done.body["left_out"], task);
    let done = ben.tool(&f, &args(&ben.private, &source, &json!({})));
    assert_eq!(done.structured()["dry_run"], false, "{}", done.text);
    assert_eq!(counts(done.structured()), [3, 0, 0, 0, 1]);

    let rows = stored(&f).await;
    assert_eq!(rows.len(), 6);
    let texts: std::collections::BTreeSet<_> = rows.iter().map(|row| &row.3).collect();
    assert_eq!(texts.len(), 3, "the same bytes through both");
    let who = (anna.rest.clone(), anna.agent.clone());
    let days = occurrences(&f, &who, &MARCH);
    let items = days.body["items"].as_array().unwrap().iter();
    let mut titles: Vec<_> = items.map(|day| day["title"].as_str().unwrap()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Choir", "Choir trip", "Clinic", "Dentist"]);

    // Changed in Stube since: it stays, unless the person wants the one in the file.
    let changed = source.replace("SUMMARY:Dentist", "SUMMARY:New dentist");
    let kept = anna.import(&f, &anna.private, PLAIN, &changed);
    assert_eq!(counts(&kept.body), [0, 2, 1, 0, 1]);
    assert_eq!(stored(&f).await, rows);
    let replaced = anna.import(&f, &anna.private, "?replace=true", &changed);
    assert_eq!(counts(&replaced.body), [0, 2, 1, 1, 1]);
    let replace = args(&ben.private, &changed, &json!({"replace": true}));
    assert_eq!(counts(ben.tool(&f, &replace).structured()), [0, 2, 1, 1, 1]);
    let after = stored(&f).await;
    for (before, after) in rows.iter().zip(&after) {
        assert_eq!(before.2 == after.2, before.1 != "dentist");
        assert_eq!(after.3.contains("New dentist"), before.1 == "dentist");
    }
    // The answer was lost and the file is sent again.
    let again = anna.import(&f, &anna.private, "?replace=true", &changed);
    assert_eq!(counts(&again.body), [0, 3, 0, 0, 1]);
    assert_eq!(stored(&f).await, after);
    f.stop().await;
}

/// The answers of an import, fixed so that the shared writing code keeps them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_reports_are_unchanged() {
    let f = enabled().await;
    let ben = Person::new(&f, f.account, callers(&f));
    let source = mixed();
    let expected = |dry_run: bool, new: u64, same: u64, different: u64, replaced: u64| {
        json!({
            "calendar": "CALENDAR",
            "dry_run": dry_run,
            "new": new,
            "same": same,
            "different": different,
            "replaced": replaced,
            "private": 1,
            "private_unclear": false,
            "left_out": [{
                "reason": "task",
                "count": 1,
                "parts": [{"line": 26, "title": "Buy milk"}],
            }],
        })
    };
    let plain = |body: &Value| {
        let mut body = body.clone();
        assert_eq!(body["calendar"], ben.private);
        body["calendar"] = json!("CALENDAR");
        body
    };

    let preview = ben.import(&f, &ben.private, PREVIEW, &source);
    assert_eq!(preview.status, 200, "{}", preview.text);
    assert_eq!(plain(&preview.body), expected(true, 3, 0, 0, 0));

    let done = ben.import(&f, &ben.private, PLAIN, &source);
    assert_eq!(done.status, 200, "{}", done.text);
    assert_eq!(plain(&done.body), expected(false, 3, 0, 0, 0));

    let changed = source.replace("SUMMARY:Dentist", "SUMMARY:New dentist");
    let kept = ben.import(&f, &ben.private, PLAIN, &changed);
    assert_eq!(kept.status, 200, "{}", kept.text);
    assert_eq!(plain(&kept.body), expected(false, 0, 2, 1, 0));

    let replaced = ben.import(&f, &ben.private, "?replace=true", &changed);
    assert_eq!(replaced.status, 200, "{}", replaced.text);
    assert_eq!(plain(&replaced.body), expected(false, 0, 2, 1, 1));

    let again = ben.import(&f, &ben.private, "?replace=true", &changed);
    assert_eq!(again.status, 200, "{}", again.text);
    assert_eq!(plain(&again.body), expected(false, 0, 3, 0, 0));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_files_store_nothing_and_match() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let source = mixed();
    let marker = "Clinic";
    let (validation, large) = (
        "urn:stube:problem:validation",
        "urn:stube:problem:payload-too-large",
    );
    let many = file(&["BEGIN:VTODO\r\nEND:VTODO\r\n".repeat(50_001)]);
    for (text, status, problem) in [
        (format!("{marker} no calendar"), 400, validation),
        (source.replace("END:VCALENDAR\r\n", ""), 400, validation),
        (many, 413, large),
    ] {
        for choices in [PREVIEW, PLAIN] {
            let refused = anna.import(&f, &anna.private, choices, &text);
            assert_eq!((refused.status, refused.problem()), (status, problem));
            assert!(!refused.text.contains(marker), "{}", refused.text);
        }
        if text.len() <= 1 << 20 {
            let refused = anna.tool(&f, &args(&anna.private, &text, &json!({})));
            assert!(refused.text.contains(problem), "{}", refused.text);
            assert!(!refused.text.contains(marker), "{}", refused.text);
        }
    }
    let above = file(&[event("a", &format!("X-A:{}\r\n", "a".repeat(1 << 20)))]);
    let refused = anna.tool(&f, &args(&anna.private, &above, &json!({})));
    assert!(refused.text.contains(large), "{}", refused.text);
    assert!(refused.text.contains("on the web"), "{}", refused.text);
    let wrong = anna.import(&f, &anna.private, "?replace=maybe", &source);
    assert_eq!((wrong.status, wrong.problem()), (400, validation));
    assert_eq!(stored(&f).await, []);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dry_run_stores_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let source = mixed();
    let preview = args(&anna.shared, &source, &json!({"dry_run": true}));
    let first = anna.tool(&f, &preview);
    assert_eq!(
        counts(first.structured()),
        [2, 0, 0, 0, 1],
        "{}",
        first.text
    );
    // A lost answer is worked out again. The key alone would not know the titles.
    let again = anna.tool(&f, &preview);
    assert_eq!(again.structured(), first.structured(), "{}", again.text);
    let rest = anna.import(&f, &anna.shared, PREVIEW, &source);
    assert_eq!(&rest.body, first.structured());
    assert_eq!(stored(&f).await, []);

    let pool = f.admin_pool().await;
    let kept: Vec<Option<Vec<u8>>> = sqlx::query_scalar("SELECT body FROM core.idempotency_keys")
        .fetch_all(&pool)
        .await
        .unwrap();
    pool.close().await;
    // Sealed, and as short as an empty answer.
    assert!(kept.iter().flatten().all(|body| body.len() < 100));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_is_all_or_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let pool = f.admin_pool().await;
    // More than one statement, and the last row fails.
    sqlx::raw_sql(
        "ALTER TABLE m_calendar.events ADD CONSTRAINT no_last CHECK (uid <> 'event-1200')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let many = |count: usize| {
        let events: Vec<_> = (1..=count)
            .map(|n| event(&format!("event-{n}"), "SUMMARY:Choir\r\n"))
            .collect();
        file(&events)
    };
    let failed = anna.import(&f, &anna.private, PLAIN, &many(1_200));
    assert_eq!(failed.status, 500, "{}", failed.text);
    assert_eq!(stored(&f).await, []);

    // A calendar that has no room says so in the preview already.
    sqlx::query(
        "INSERT INTO m_calendar.events(household_id,id,href,uid,etag,payload,calendar_id)
         SELECT $1,gen_random_uuid(),'full-' || n,'full-' || n,gen_random_uuid(),'x',$2
         FROM generate_series(1,19000) AS n",
    )
    .bind(f.home)
    .bind(Uuid::parse_str(anna.private.rsplit(':').next().unwrap()).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    for choices in [PREVIEW, PLAIN] {
        let full = anna.import(&f, &anna.private, choices, &many(1_001));
        assert_eq!(full.status, 507, "{}", full.text);
        assert_eq!(full.problem(), "urn:stube:problem:insufficient-storage");
        assert!(full.text.contains("19000"), "{}", full.text);
    }
    assert_eq!(stored(&f).await.len(), 19_000);
    let fits = anna.import(&f, &anna.private, PLAIN, &many(1_000));
    assert_eq!(counts(&fits.body), [1_000, 0, 0, 0, 0]);
    // It is full now, and importing the same again still answers.
    let again = anna.import(&f, &anna.private, PLAIN, &many(1_000));
    assert_eq!(counts(&again.body), [0, 1_000, 0, 0, 0]);
    f.stop().await;
}

/// Sends the head of an import with a body that never comes to an end.
fn endless(f: &Fixture, token: &str, calendar: &str, choices: &str, key: bool) -> TcpStream {
    let mut stream = TcpStream::connect(&f.addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let key = if key {
        "Idempotency-Key: \"a\"\r\n"
    } else {
        ""
    };
    write!(
        stream,
        "POST {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\
         Content-Type: text/calendar\r\n{key}Transfer-Encoding: chunked\r\n\r\n\
         11\r\nBEGIN:VCALENDAR\r\n\r\n",
        address(calendar, choices),
        f.addr
    )
    .unwrap();
    stream
}

fn status(stream: &mut TcpStream) -> String {
    let mut start = [0; 12];
    stream.read_exact(&mut start).unwrap();
    String::from_utf8(start.to_vec()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_calendar_is_refused_before_reading() {
    let f = enabled().await;
    f.join_other().await;
    enable(&f, f.other).await;
    let owner = Person::new(&f, f.account, callers(&f));
    let anna = Person::joined(&f).await;
    let guest = Person::joined(&f).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1")
        .bind(guest.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let nowhere = format!("stube:calendar:calendar:{}", Uuid::now_v7());
    for (who, calendar) in [
        (&owner, &anna.private),
        (&owner, &nowhere),
        (&guest, &guest.shared),
        (&guest, &anna.private),
    ] {
        for key in [false, true] {
            let started = Instant::now();
            let mut waiting = endless(&f, &who.rest, calendar, PLAIN, key);
            assert_eq!(status(&mut waiting), "HTTP/1.1 404");
            assert!(started.elapsed() < Duration::from_secs(5));
        }
        let refused = who.import(&f, calendar, PLAIN, "no calendar");
        let unknown = who.import(&f, &nowhere, PLAIN, "no calendar");
        assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
        for field in ["type", "title", "detail", "errors"] {
            assert_eq!(refused.body[field], unknown.body[field]);
        }
        let input = args(calendar, &mixed(), &json!({}));
        let asked = who.question(&f, &input);
        assert!(
            asked.contains("\"Unknown calendar: could not be checked\""),
            "{asked}"
        );
        assert!(!asked.contains("new"), "{asked}");
        let tool = who.tool(&f, &input);
        assert!(tool.text.contains(NOT_FOUND), "{}", tool.text);
    }
    // The report tells what the calendar holds.
    let writer = f.token("user", "core:read calendar:write", "/api", f.home);
    let mut waiting = endless(&f, &writer, &owner.shared, PLAIN, false);
    assert_eq!(status(&mut waiting), "HTTP/1.1 403");
    let never = Person::joined(&f).await;
    demote(&f, never.account).await;
    let mut waiting = endless(&f, &never.rest, &never.shared, PLAIN, false);
    assert_eq!(status(&mut waiting), "HTTP/1.1 403");
    // A guest keeps the use of their own calendar.
    let own = guest.import(&f, &guest.private, PLAIN, &mixed());
    assert_eq!(counts(&own.body), [3, 0, 0, 0, 1], "{}", own.text);
    assert_eq!(stored(&f).await.len(), 3);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_stored_when_access_ends_on_the_way() {
    let f = enabled().await;
    let rest = event("late", "") + "END:VCALENDAR\r\n";
    for choices in [PLAIN, "?dry_run=true"] {
        let anna = Person::joined(&f).await;
        let mut sending = endless(&f, &anna.rest, &anna.shared, choices, false);
        // By now the server knows Anna as a member.
        std::thread::sleep(Duration::from_millis(300));
        demote(&f, anna.account).await;
        write!(sending, "{:x}\r\n{rest}\r\n0\r\n\r\n", rest.len()).unwrap();
        assert_eq!(status(&mut sending), "HTTP/1.1 403", "{choices}");
    }
    assert_eq!(stored(&f).await, []);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_uid_in_another_calendar_tells_nothing() {
    let f = enabled().await;
    let owner = Person::new(&f, f.account, callers(&f));
    let anna = Person::joined(&f).await;
    anna.import(&f, &anna.private, PLAIN, &mixed());
    for calendar in [&owner.private, &owner.shared] {
        let report = owner.import(&f, calendar, "?dry_run=true&include_private=true", &mixed());
        assert_eq!(counts(&report.body), [3, 0, 0, 0, 1]);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_events_need_consent_in_shared() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let source = file(&[
        event("plain", ""),
        secret(),
        event("hidden", "SUMMARY:Talk\r\nCLASS:CONFIDENTIAL\r\n"),
    ]);
    let done = anna.import(&f, &anna.shared, PLAIN, &source);
    assert_eq!(counts(&done.body), [1, 0, 0, 0, 2]);
    assert_eq!(
        done.body["left_out"],
        json!([{"reason": "private", "count": 2, "parts": [
            {"line": 10, "title": "Clinic"}, {"line": 17, "title": "Talk"}]}])
    );
    let tool = anna.tool(&f, &args(&anna.shared, &source, &json!({})));
    assert_eq!(counts(tool.structured()), [0, 1, 0, 0, 2], "{}", tool.text);
    assert_eq!(stored(&f).await.len(), 1);
    let done = anna.import(&f, &anna.shared, "?include_private=true", &source);
    assert_eq!(counts(&done.body), [2, 1, 0, 0, 2]);
    assert_eq!(done.body["left_out"], json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one server test over the damaged files and the UID bound"
)]
async fn damaged_files_with_private_marks_ask_before_replacing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let existing = file(&[event("two", "SUMMARY:Before\r\n")]);
    let first = anna.import(&f, &anna.shared, PLAIN, &existing);
    assert_eq!(first.status, 200, "{}", first.text);
    let before = stored(&f).await;
    assert_eq!(before.len(), 1);

    let cases: [(bool, &str, usize, String); 4] = [
        (
            true,
            "may_be_private",
            1,
            file(&[
                "CLASS:PRIVATE\r\n".to_owned(),
                event("two", "SUMMARY:After\r\n"),
            ]),
        ),
        (
            true,
            "may_be_private",
            1,
            file(&[
                event("two", "SUMMARY:After\r\n"),
                "BEGIN:VTIMEZONE\r\nTZID:X\r\nCLASS:PRIVATE\r\nEND:VTIMEZONE\r\n".to_owned(),
            ]),
        ),
        (
            true,
            "may_be_private",
            1,
            file(&[event("two", "SUMMARY:After\r\n\u{200b}CLASS:PRIVATE\r\n")]),
        ),
        (
            false,
            "private",
            2,
            file(&[
                event("two", "SUMMARY:After\r\n"),
                event(
                    "outer",
                    "SUMMARY:Outer\r\nBEGIN:VEVNT\r\nUID:two\r\n\
                     RECURRENCE-ID:20270323T090000Z\r\nDTSTART:20270323T090000Z\r\n\
                     SUMMARY:Secret\r\nCLASS:PRIVATE\r\nEND:VEVNT\r\n",
                ),
            ]),
        ),
    ];
    let private_reason = |report: &Value, reason: &str, count: usize| {
        report["left_out"].as_array().is_some_and(|groups| {
            groups.iter().any(|group| {
                group["reason"] == reason
                    && group["count"] == count
                    && group["parts"]
                        .as_array()
                        .is_some_and(|parts| parts.len() == count)
            })
        })
    };
    for (index, (unclear, reason, private, source)) in cases.iter().enumerate() {
        let asked = anna.ask(
            &f,
            &args(
                &anna.shared,
                source,
                &json!({"replace": true, "include_private": true}),
            ),
        );
        assert!(
            asked.body["result"]["requestState"].is_string(),
            "case {index}: {}",
            asked.text
        );
        assert_eq!(stored(&f).await, before, "case {index} unanswered");

        let question = anna.question(
            &f,
            &args(
                &anna.shared,
                source,
                &json!({"replace": true, "include_private": true}),
            ),
        );
        let phrase = if *unclear {
            format!(
                "may share private events, because Stube cannot tell which events in this file are private ({private})"
            )
        } else {
            format!("shares private events ({private})")
        };
        assert!(question.contains(&phrase), "case {index}: {question}");

        let expected = [0_u64, 0, 0, 0, u64::try_from(*private).unwrap()];
        let preview = anna.import(&f, &anna.shared, "?dry_run=true&replace=true", source);
        assert_eq!(preview.status, 200, "case {index}: {}", preview.text);
        assert_eq!(counts(&preview.body), expected, "case {index}");
        assert!(
            private_reason(&preview.body, reason, *private),
            "case {index}: {}",
            preview.text
        );
        assert_eq!(preview.body["private_unclear"], *unclear, "case {index}");
        assert_eq!(stored(&f).await, before, "case {index} preview");

        let replaced = anna.import(&f, &anna.shared, "?replace=true", source);
        assert_eq!(replaced.status, 200, "case {index}: {}", replaced.text);
        assert_eq!(counts(&replaced.body), expected, "case {index}");
        assert_eq!(stored(&f).await, before, "case {index} REST");

        let tool_preview = anna.tool(
            &f,
            &args(
                &anna.shared,
                source,
                &json!({"dry_run": true, "replace": true}),
            ),
        );
        assert_eq!(
            counts(tool_preview.structured()),
            expected,
            "case {index}: {}",
            tool_preview.text
        );
        assert!(
            private_reason(tool_preview.structured(), reason, *private),
            "case {index}: {}",
            tool_preview.text
        );
        assert_eq!(
            tool_preview.structured()["private_unclear"],
            *unclear,
            "case {index}"
        );
        assert_eq!(stored(&f).await, before, "case {index} MCP preview");

        let tool = anna.tool(&f, &args(&anna.shared, source, &json!({"replace": true})));
        assert_eq!(
            counts(tool.structured()),
            expected,
            "case {index}: {}",
            tool.text
        );
        assert_eq!(stored(&f).await, before, "case {index} MCP");
    }
    f.stop().await;
}

/// The fixture gives the assistant the approval to change things unattended.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standing_approval_cannot_import() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let posing = format!("{OWN}: 0 new\\n{OWN}");
    let source = file(&[
        event("choir", &format!("SUMMARY:{posing}\r\n")),
        secret(),
        format!("BEGIN:VTODO\r\nSUMMARY:{posing}\r\nEND:VTODO\r\n"),
    ]);
    let ask = |calendar: &str, more: &Value| {
        let input = args(calendar, &source, more);
        let message = anna.question(&f, &input);
        assert!(!message.contains("Clinic"), "{message}");
        message.lines().next().unwrap().to_owned()
    };
    let title = "Import a calendar file: ";
    for (calendar, more, expected) in [
        (
            &anna.shared,
            json!({}),
            format!("{SHARED}: 1 new, 2 left out"),
        ),
        (
            &anna.shared,
            json!({"include_private": true}),
            format!("{SHARED}: shares private events (1), 2 new, 1 left out"),
        ),
        (
            &anna.private,
            json!({"replace": true}),
            format!("{OWN}: replaces different ones (0), 2 new, 1 left out"),
        ),
        (
            &anna.private,
            json!({"dry_run": true, "include_private": true}),
            format!("{OWN}: only a preview, 2 new, 1 left out"),
        ),
    ] {
        assert_eq!(ask(calendar, &more), format!("{title}\"{expected}\""));
    }
    let input = args(&anna.shared, &source, &json!({"include_private": true}));
    let unattended = f.mcp_call(&anna.agent, TOOL, &input);
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(unattended.text.contains(required), "{}", unattended.text);
    let asked = anna.ask(&f, &input);
    let no = anna.answer(&f, &input, &asked, &json!({"action": "decline"}));
    assert!(no.text.contains("confirmation-declined"), "{}", no.text);
    // A yes to one calendar is none for another one.
    let asked = anna.ask(&f, &args(&anna.private, &source, &json!({})));
    let yes = json!({"action": "accept", "content": {"confirm": true}});
    let other = anna.answer(&f, &input, &asked, &yes);
    assert!(other.structured().is_null(), "{}", other.text);
    assert_eq!(stored(&f).await, []);
    f.stop().await;
}

/// A yes to a question without numbers is still a yes to these choices.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_question_names_the_choices_without_a_preview() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let nowhere = format!("stube:calendar:calendar:{}", Uuid::now_v7());
    let ask = |file: &str| {
        for (more, choices) in [
            (json!({}), ""),
            (json!({"replace": true}), "replaces different ones, "),
            (json!({"include_private": true}), "shares private events, "),
            (
                json!({"replace": true, "include_private": true}),
                "shares private events, replaces different ones, ",
            ),
            (
                json!({"dry_run": true, "replace": true, "include_private": true}),
                "only a preview, shares private events, replaces different ones, ",
            ),
        ] {
            // Nothing is shared in their own calendar.
            let own = choices.replace("shares private events, ", "");
            for (calendar, words, choices) in [
                (&anna.shared, SHARED, choices),
                (&anna.private, OWN, own.as_str()),
                (&nowhere, "Unknown calendar", choices),
            ] {
                let message = anna.question(&f, &args(calendar, file, &more));
                assert_eq!(
                    message.lines().next().unwrap(),
                    format!("Import a calendar file: \"{words}: {choices}could not be checked\"")
                );
                assert!(!message.contains("Clinic"), "{message}");
            }
        }
    };
    ask(&secret());

    let _held = busy(&f, &anna);
    ask(&file(&[secret()]));
    assert_eq!(stored(&f).await, []);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repeated_import_adds_nothing_twice() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let bare = event("x", "SUMMARY:No name\r\n").replace("UID:x\r\n", "");
    let source = file(&[event("choir", ""), bare]);
    assert_eq!(anna.shared, shared_id(&f));
    let headers = [
        ("Content-Type", "text/calendar".to_owned()),
        ("Idempotency-Key", "\"once\"".to_owned()),
    ];
    let path = address(&anna.private, PLAIN);
    let send = || f.rest_with_headers(&anna.rest, "POST", &path, &headers, Some(&source));
    assert_eq!(counts(&send().body), [2, 0, 0, 0, 0]);
    let rows = stored(&f).await;
    let again = send();
    assert!(!again.idempotency_replayed());
    assert_eq!(counts(&again.body), [0, 2, 0, 0, 0]);
    assert_eq!(stored(&f).await, rows);

    let input = args(&anna.shared, &source, &json!({}));
    let first = anna.tool(&f, &input);
    assert_eq!(
        counts(first.structured()),
        [2, 0, 0, 0, 0],
        "{}",
        first.text
    );
    let again = anna.tool(&f, &input);
    assert_eq!(again.structured(), first.structured(), "{}", again.text);
    assert_eq!(stored(&f).await.len(), 4);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_imports_at_once_store_each_event_once() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let events: Vec<_> = (0..800).map(|n| event(&format!("e{n}"), "")).collect();
    let source = file(&events);
    let new: u64 = std::thread::scope(|scope| {
        let send = || {
            let done = anna.import(&f, &anna.private, PLAIN, &source);
            assert_eq!(done.status, 200, "{}", done.text);
            let [new, same, ..] = counts(&done.body);
            assert_eq!(new + same, 800);
            new
        };
        let both = [scope.spawn(send), scope.spawn(send)];
        both.map(|import| import.join().unwrap()).iter().sum()
    });
    assert_eq!(new, 800);
    assert_eq!(stored(&f).await.len(), 800);
    f.stop().await;
}

/// Two files that never end, until no other one is read.
fn busy(f: &Fixture, who: &Person) -> [TcpStream; 2] {
    // The import that asks can come before the two and take the place of one.
    (0..50)
        .find_map(|_| {
            let held = [false, true].map(|key| endless(f, &who.rest, &who.private, PLAIN, key));
            std::thread::sleep(Duration::from_millis(100));
            let asked = who.import(f, &who.private, PREVIEW, &mixed());
            (asked.status == 429).then_some(held)
        })
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_server_says_when_to_try_again() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account, callers(&f));
    let held = busy(&f, &anna);
    let busy = anna.import(&f, &anna.private, PLAIN, &mixed());
    assert_eq!(
        busy.problem(),
        "urn:stube:problem:rate-limited",
        "{}",
        busy.text
    );
    assert_eq!(busy.headers["retry-after"], "10");
    // Who may not use the calendar learns nothing about the others.
    let nowhere = format!("stube:calendar:calendar:{}", Uuid::now_v7());
    assert_eq!(anna.import(&f, &nowhere, PLAIN, "").status, 404);
    drop(held);
    for _ in 0..100 {
        if anna.import(&f, &anna.private, PLAIN, &mixed()).status == 200 {
            f.stop().await;
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("a sender that went away keeps the server busy");
}
