//! Saving a whole calendar as one file.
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

use household::{MARCH, callers, demote, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read as _, Write as _},
    net::TcpStream,
    time::Duration,
};
use stube_sdk::db::sqlx;
use uuid::Uuid;

const NOT_FOUND: &str = "urn:stube:problem:not-found";

fn private_id(f: &Fixture, token: &str) -> String {
    let listed = f.rest(token, "GET", "/api/calendar/v1/calendars", None);
    let items = listed.body["items"].as_array().unwrap();
    let own = items.iter().find(|item| item["kind"] == "private").unwrap();
    own["id"].as_str().unwrap().to_owned()
}

fn path(calendar: &str, action: &str) -> String {
    let id = calendar.rsplit(':').next().unwrap();
    format!("/api/calendar/v1/calendars/{id}/{action}")
}

fn save(f: &Fixture, token: &str, calendar: &str) -> Reply {
    let mut saved = f.rest(token, "GET", &path(calendar, "export"), None);
    if saved.status == 200 {
        saved.text = whole(&saved.text);
    }
    saved
}

/// The body of an answer that came in chunks (RFC 9112, section 7.1), all of them.
fn whole(chunks: &str) -> String {
    let (mut rest, mut body) = (chunks, String::new());
    loop {
        let (size, after) = rest.split_once("\r\n").unwrap();
        let size = usize::from_str_radix(size, 16).unwrap();
        if size == 0 {
            return body;
        }
        body.push_str(&after[..size]);
        rest = &after[size + 2..];
    }
}

fn import(f: &Fixture, token: &str, calendar: &str, file: &str) -> Value {
    let headers = [("Content-Type", "text/calendar".to_owned())];
    let path = path(calendar, "import?include_private=true");
    let done = f.rest_with_headers(token, "POST", &path, &headers, Some(file));
    assert_eq!(done.status, 200, "{}", done.text);
    done.body
}

/// The lines of every stored event, without the calendar around them.
async fn events(f: &Fixture, calendar: Option<&str>) -> Vec<(String, String)> {
    let calendar = calendar.map(|id| Uuid::parse_str(id.rsplit(':').next().unwrap()).unwrap());
    let pool = f.admin_pool().await;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT uid,payload FROM m_calendar.events
         WHERE calendar_id IS NOT DISTINCT FROM $1 ORDER BY uid",
    )
    .bind(calendar)
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows.into_iter()
        .map(|(uid, text)| {
            let start = text.find("BEGIN:VEVENT").unwrap();
            let end = text.rfind("END:VEVENT").unwrap();
            (uid, text[start..end].to_owned())
        })
        .collect()
}

/// The days of a calendar in March, with their times.
fn days(f: &Fixture, who: &(String, String), calendar: &str) -> Vec<[String; 3]> {
    let (mut days, mut cursor) = (Vec::new(), None);
    loop {
        let mut query = MARCH.to_vec();
        query.extend(cursor.as_deref().map(|cursor| ("cursor", cursor)));
        let page = occurrences(f, who, &query).body;
        for day in page["items"].as_array().unwrap() {
            if day["calendar"] == calendar {
                days.push(["title", "start", "end"].map(|name| day[name].to_string()));
            }
        }
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            days.sort();
            return days;
        }
    }
}

/// Every sample, as one event each.
fn samples() -> Vec<String> {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/calendar/samples"
    );
    let paths = fs::read_dir(folder)
        .unwrap()
        .map(|file| file.unwrap().path());
    let mut paths: Vec<_> = paths
        .filter(|path| path.extension().unwrap() == "ics")
        .collect();
    paths.sort();
    let sources = paths.iter().enumerate().map(|(n, path)| {
        let source = fs::read_to_string(path).unwrap();
        source.replace("\r\nUID:", &format!("\r\nUID:{n:02}-"))
    });
    sources.collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_file_round_trips_every_event() {
    let f = enabled().await;
    let who = callers(&f);
    let token = &who.0;
    let (shared, private) = (shared_id(&f), private_id(&f, token));
    let samples = samples();
    for source in &samples {
        let id = Uuid::now_v7();
        let body = json!({"calendar": shared, "ical": source});
        let put = f.rest(
            token,
            "PUT",
            &format!("/api/calendar/v1/events/{id}"),
            Some(body),
        );
        assert_eq!(put.status, 200, "{}", put.text);
    }
    // More than one step reads.
    let many: Vec<_> = (0..1_100)
        .map(|n| {
            format!(
                "BEGIN:VEVENT\r\nUID:many-{n}\r\nDTSTART:20270601T090000Z\r\nSUMMARY:N{n}\r\n\
                 END:VEVENT\r\n"
            )
        })
        .collect();
    let many = many.concat();
    let many = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{many}END:VCALENDAR\r\n");
    assert_eq!(import(&f, token, &shared, &many)["new"], 1_100);

    let saved = save(&f, token, &shared);
    assert_eq!(saved.status, 200, "{}", saved.text);
    let header = |name: &str| saved.headers[name].as_str();
    assert_eq!(header("content-type"), "text/calendar; charset=utf-8");
    assert_eq!(
        header("content-disposition"),
        "attachment; filename=\"Household calendar.ics\""
    );
    assert_eq!(header("x-content-type-options"), "nosniff");
    assert_eq!(header("content-security-policy"), "sandbox");
    assert_eq!(header("cache-control"), "no-store");
    assert_eq!(saved.text.matches("BEGIN:VCALENDAR").count(), 1);
    assert_eq!(saved.text.matches("TZID:Europe/Berlin\r\n").count(), 1);

    let before = days(&f, &who, &shared);
    assert!(before.len() > 40, "{before:?}");
    let report = import(&f, token, &private, &saved.text);
    assert_eq!(report["new"], 1_100 + samples.len());
    assert_eq!(report["left_out"], json!([]));
    assert_eq!(events(&f, Some(&private)).await, events(&f, None).await);
    // Nothing is new in the calendar that the file came from.
    assert_eq!(
        import(&f, token, &shared, &saved.text)["same"],
        report["new"]
    );

    // Every day is at the same time.
    assert_eq!(days(&f, &who, &private), before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_calendar_cannot_be_saved() {
    let f = enabled().await;
    let (owner, _) = callers(&f);
    let member = |account| {
        let scopes = "core:read calendar:read calendar:write";
        f.token_for(account, "user", scopes, "/api")
    };
    let anna = f.new_member().await;
    let theirs = private_id(&f, &member(anna));
    let resolve = |token: &str, id: &str| {
        let body = json!({"ids": [id]});
        f.rest(token, "POST", "/api/v1/objects/resolve", Some(body))
            .body
    };
    let nowhere = format!("stube:calendar:calendar:{}", Uuid::now_v7());
    let unknown = save(&f, &owner, &nowhere);
    let refused = save(&f, &owner, &theirs);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    assert_eq!(refused.body["detail"], unknown.body["detail"]);
    assert_eq!(resolve(&owner, &theirs)["items"], json!([]));

    // Their own, also when nothing is in it.
    let empty = save(&f, &member(anna), &theirs);
    assert_eq!(
        (empty.status, empty.text.lines().last()),
        (200, Some("END:VCALENDAR"))
    );
    let named = resolve(&member(anna), &theirs);
    assert_eq!(named["items"][0]["title"], "Private calendar");
    assert_eq!(named["items"][0]["type"], "calendar/calendar");
    let named = resolve(&owner, &shared_id(&f));
    assert_eq!(named["items"][0]["title"], "Household calendar");

    let writer = f.token("user", "core:read calendar:write", "/api", f.home);
    assert_eq!(save(&f, &writer, &shared_id(&f)).status, 403);
    let guest = f.new_member().await;
    demote(&f, guest).await;
    assert_eq!(save(&f, &member(guest), &shared_id(&f)).status, 403);
    assert_eq!(resolve(&member(guest), &shared_id(&f))["items"], json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_breaks_off_when_access_ends() {
    let f = enabled().await;
    let shared = shared_id(&f);
    let member = f.new_member().await;
    let token = f.token_for(member, "user", "core:read calendar:read", "/api");
    // More than the buffers between the server and a reader that waits.
    f.admin_sql(&[
        "INSERT INTO m_calendar.events (household_id,id,href,uid,etag,payload) \
         SELECT household_id,gen_random_uuid(),n||'.ics','u-'||n,gen_random_uuid(), \
                E'BEGIN:VCALENDAR\\r\\nBEGIN:VEVENT\\r\\nX-A:'||repeat('x',1000000) \
                ||E'\\r\\nEND:VEVENT\\r\\nEND:VCALENDAR\\r\\n' \
         FROM m_calendar.calendars, generate_series(1,100) n WHERE account_id IS NULL",
    ])
    .await;
    let mut stream = TcpStream::connect(&f.addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "GET {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n",
        path(&shared, "export"),
        f.addr
    )
    .unwrap();
    // The first events are here, so the walk through them has begun.
    let mut start = vec![0; 100_000];
    stream.read_exact(&mut start).unwrap();
    assert!(start.starts_with(b"HTTP/1.1 200"));
    demote(&f, member).await;
    let mut rest = Vec::new();
    // It may also end in an error, which is as clear to a browser.
    let _ = stream.read_to_end(&mut rest);
    assert!(rest.len() < 90_000_000, "{}", rest.len());
    let end = String::from_utf8_lossy(&rest[rest.len().saturating_sub(100)..]);
    assert!(!end.contains("END:VCALENDAR"), "{end}");
    assert!(!end.ends_with("\r\n0\r\n\r\n"), "{end}");
    f.stop().await;
}
