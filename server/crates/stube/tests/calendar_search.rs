//! Finding events through household search on the real server, and who never does.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/calendar_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/phone.rs"]
mod phone;

use household::enabled;
use parity::{Fixture, Reply};
use people::{API, Person, count, event, join, publish, reaches, role, set_role};
use serde_json::{Value, json};
use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};
use stube_sdk::time;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

const NOBODY: [&str; 0] = [];

/// Everything that search keeps of events.
const KEPT: &str = "SELECT (SELECT count(*) FROM core.search_documents WHERE kind='calendar/event')
    + (SELECT count(*) FROM core.search_pending WHERE kind='calendar/event' AND op='upsert')";

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

impl Person {
    /// The shared calendar and the person's own.
    fn calendars(&self, f: &Fixture) -> [String; 2] {
        let listed = self.rest(f, "GET", "/calendars", "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        ["shared", "private"].map(|kind| {
            let items = listed.body["items"].as_array().unwrap();
            let found = items.iter().find(|item| item["kind"] == kind).unwrap();
            found["id"].as_str().unwrap().to_owned()
        })
    }

    fn save(&self, f: &Fixture, calendar: &str, title: &str, more: Value) -> (String, String) {
        let mut event = event(calendar, title);
        if let Value::Object(more) = more {
            event.as_object_mut().unwrap().extend(more);
        }
        let made = self.rest(f, "POST", "/events", "", &event);
        assert_eq!(made.status, 201, "{}", made.text);
        let id = last(made.body["id"].as_str().unwrap()).to_owned();
        (id, made.headers["etag"].clone())
    }

    fn found(&self, f: &Fixture, q: &str) -> Vec<String> {
        let answer = search(f, &self.callers.0, q);
        let items = answer.body["items"].as_array().unwrap();
        let titles = items.iter().map(|item| item["title"].as_str().unwrap());
        let mut titles: Vec<_> = titles.map(str::to_owned).collect();
        titles.sort();
        titles
    }

    /// Waits until the index job has made `q` find these titles.
    async fn finds(&self, f: &Fixture, q: &str, wanted: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let found = self.found(f, q);
            if found == wanted {
                return;
            }
            assert!(Instant::now() < deadline, "{q}: {found:?}");
            sleep(Duration::from_millis(50)).await;
        }
    }

    /// Adds a calendar, or deletes or restores one.
    fn step(&self, f: &Fixture, method: &str, path: &str, body: &Value) -> Reply {
        let done = self.rest(f, method, &format!("/calendars{path}"), "", body);
        assert!(done.status < 300, "{method} {path}: {}", done.text);
        done
    }

    fn import(&self, f: &Fixture, calendar: &str, file: &str) -> Value {
        let path = format!("{API}/calendars/{}/import?replace=true", last(calendar));
        let headers = [("Content-Type", "text/calendar".to_owned())];
        let done = f.rest_with_headers(&self.callers.0, "POST", &path, &headers, Some(file));
        assert_eq!(done.status, 200, "{}", done.text);
        done.body
    }
}

fn search(f: &Fixture, token: &str, q: &str) -> Reply {
    let path = format!(
        "/api/v1/search?mode=lexical&query={}",
        q.replace(' ', "%20")
    );
    let answer = f.rest(token, "GET", &path, None);
    assert_eq!(answer.status, 200, "{}", answer.text);
    answer
}

fn hit(f: &Fixture, who: &Person, q: &str) -> Value {
    search(f, &who.callers.0, q).body["items"][0].clone()
}

async fn reindex(f: &Fixture) {
    let token = f.token("user", "core:write core:admin", "/api", f.home);
    let key = Uuid::now_v7().to_string();
    let path = "/api/v1/search/reindex";
    // The server may be busy with a run of its own, for the version of a source.
    loop {
        let started = f.rest_with_idempotency(&token, "POST", path, Some(json!({})), &key);
        if started.status == 202 {
            break;
        }
        assert_eq!(started.status, 409, "{}", started.text);
        sleep(Duration::from_millis(100)).await;
    }
    let running = "SELECT count(*) FROM core.search_reindex_runs WHERE finished_at IS NULL";
    reaches(f, running, 0).await;
}

/// Anna, and Bert who manages the household and the server.
async fn two(f: &Fixture) -> [Person; 2] {
    let anna = Person::new(f, f.new_member().await).await;
    role(f, f.account, "owner").await;
    [anna, Person::new(f, f.account).await]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_is_found_by_title_place_and_note() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    let words = json!({"location": "Harbour Hall", "notes": "Ask for the winter plan"});
    let (id, _) = anna.save(&f, &shared, "Choir concert", words);
    for q in ["choir", "harbour hall", "winter plan"] {
        bert.finds(&f, q, &["Choir concert"]).await;
    }
    anna.save(&f, &private, "Clinic", json!({}));
    anna.finds(&f, "clinic", &["Clinic"]).await;

    let shown = hit(&f, &bert, "choir");
    assert_eq!(shown["type"], "calendar/event");
    assert_eq!(shown["id"], format!("stube:calendar:event:{id}"));
    let address = format!("/calendar/event/{id}?day=2027-03-23");
    assert_eq!(shown["deep_link"], address);
    assert_eq!(shown["subtitle"], day("Tue 23 Mar 2027, 10:00 · Household"));
    let line = day("Tue 23 Mar 2027, 10:00 · Private");
    let clinic = hit(&f, &anna, "clinic");
    assert_eq!(clinic["subtitle"], line);
    // The parts of the line, for a client that says them in another language.
    let at = |place: &str| json!({"day": "2027-03-23", "time": "10:00", "place": place});
    assert_eq!(shown["line"], at("household"));
    assert_eq!(clinic["line"], at("private"));

    // An event without a title is found by its note.
    let nameless = file("zeppelin", "").replace("SUMMARY:", "DESCRIPTION:glacier");
    anna.import(&f, &private, &nameless);
    anna.finds(&f, "glacier", &["Untitled"]).await;
    assert_eq!(hit(&f, &anna, "glacier")["line"]["untitled"], true);
    f.stop().await;
}

/// Reads the English line of an event back from its parts.
fn said(item: &Value) -> String {
    let line = &item["line"];
    let part = |key: &str| line[key].as_str();
    let place = match part("place").unwrap() {
        "private" => "Private",
        "household" => "Household",
        _ => part("place_name").unwrap(),
    };
    let Some(day) = part("day") else {
        return place.to_owned();
    };
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let date = time::Date::parse(day, format).unwrap();
    let time = part("time").map_or_else(String::new, |time| format!(", {time}"));
    let zone = part("zone").map_or_else(String::new, |zone| format!(" {zone}"));
    let year = if date.year() == time::OffsetDateTime::now_utc().year() {
        String::new()
    } else {
        format!(" {}", date.year())
    };
    format!(
        "{} {} {}{year}{time}{zone} · {place}",
        &date.weekday().to_string()[..3],
        date.day(),
        &date.month().to_string()[..3],
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_parts_of_a_line_say_what_the_english_line_says() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, _] = anna.calendars(&f);
    let club = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    let club = club["id"].as_str().unwrap().to_owned();
    let event = |title: &str, more: &str| {
        format!(
            "BEGIN:VEVENT\r\nUID:{title}\r\nSUMMARY:Harbour {title}\r\n{more}\r\nEND:VEVENT\r\n"
        )
    };
    let calendar = |events: &[String]| {
        let events = events.concat();
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n")
    };
    let days = "DTSTART;VALUE=DATE:20270105\r\nDTEND;VALUE=DATE:20270109";
    let weekly = "DTSTART;TZID=Europe/Berlin:20200107T193000\r\nRRULE:FREQ=WEEKLY";
    let ours = calendar(&[event("trip", days), event("choir", weekly)]);
    anna.import(&f, &shared, &ours);
    let theirs = calendar(&[event("call", "DTSTART:20270105T140000Z")]);
    anna.import(&f, &club, &theirs);
    anna.finds(
        &f,
        "harbour",
        &["Harbour call", "Harbour choir", "Harbour trip"],
    )
    .await;

    let rest = search(&f, &anna.callers.0, "harbour");
    for item in rest.body["items"].as_array().unwrap() {
        assert_eq!(item["subtitle"], said(item), "{item}");
        assert_eq!(item["line"].get("untitled"), None, "{item}");
    }
    let trip = json!({"day": "2027-01-05", "place": "household"});
    assert_eq!(hit(&f, &anna, "trip")["line"], trip);
    let call = json!({"day": "2027-01-05", "time": "14:00", "zone": "UTC",
        "place": "named", "place_name": "Club"});
    assert_eq!(hit(&f, &anna, "call")["line"], call);
    let asked = json!({"query": "harbour", "mode": "lexical"});
    let lines = |body: &Value| -> Vec<Value> {
        let items = body["items"].as_array().unwrap();
        items.iter().map(|item| item["line"].clone()).collect()
    };
    let tool = f.mcp_call(&anna.callers.1, "core_search", &asked);
    assert_eq!(lines(tool.structured()), lines(&rest.body), "{}", tool.text);

    // Bert may not see the calendar, so he gets neither the line nor its parts.
    let answer = search(&f, &bert.callers.0, "harbour");
    assert_eq!(lines(&answer.body).len(), 2, "{}", answer.text);
    let tool = f.mcp_call(&bert.callers.1, "core_search", &asked);
    for text in [&answer.text, &tool.text] {
        assert!(!text.contains("Club") && !text.contains("UTC"), "{text}");
    }
    f.stop().await;
}

/// The line of a result. It leaves out the year while that is this one.
fn day(line: &str) -> String {
    let year = time::OffsetDateTime::now_utc().year();
    line.replace(&format!(" {year},"), ",")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repeating_event_shows_its_next_day() {
    let f = enabled().await;
    let [anna, _] = two(&f).await;
    let [_, private] = anna.calendars(&f);
    let now = time::OffsetDateTime::now_utc();
    let tomorrow = now.date().next_day().unwrap();
    let start = tomorrow - time::Duration::weeks(5);
    let text = |day: time::Date| {
        format!(
            "{:04}{:02}{:02}",
            day.year(),
            u8::from(day.month()),
            day.day()
        )
    };
    let series = |rule: &str| {
        format!(
            "BEGIN:VEVENT\r\nUID:choir{rule}\r\nSUMMARY:Choir {rule}\r\nDTSTART;TZID=Europe/Berlin:{}T193000\r\nRRULE:FREQ=WEEKLY{rule}\r\nEND:VEVENT\r\n",
            text(start)
        )
    };
    let file = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}{}END:VCALENDAR\r\n",
        series(""),
        series(";COUNT=2")
    );
    anna.import(&f, &private, &file);
    anna.finds(&f, "choir", &["Choir", "Choir ;COUNT=2"]).await;
    let items = search(&f, &anna.callers.0, "choir").body["items"].clone();
    let line = |title: &str| {
        let items = items.as_array().unwrap();
        let item = items.iter().find(|item| item["title"] == title).unwrap();
        item["subtitle"].as_str().unwrap().to_owned()
    };
    for (title, wanted) in [
        ("Choir", tomorrow),
        ("Choir ;COUNT=2", start + time::Duration::weeks(1)),
    ] {
        let weekday = &wanted.weekday().to_string()[..3];
        let month = &wanted.month().to_string()[..3];
        let shown = format!(
            "{weekday} {} {month} {}, 19:30 · Private",
            wanted.day(),
            wanted.year()
        );
        assert_eq!(line(title), day(&shown));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rest_and_mcp_find_the_same_events() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    anna.create(&f, &shared, "Harbour");
    anna.create(&f, &private, "Harbour clinic");
    anna.finds(&f, "harbour", &["Harbour", "Harbour clinic"])
        .await;
    for (who, wanted) in [(&anna, 2), (&bert, 1)] {
        let rest = search(&f, &who.callers.0, "harbour");
        let asked = json!({"query": "harbour", "mode": "lexical"});
        let tool = f.mcp_call(&who.callers.1, "core_search", &asked);
        let ids = |body: &Value| -> Vec<Value> {
            let items = body["items"].as_array().unwrap();
            items.iter().map(|item| item["id"].clone()).collect()
        };
        assert_eq!(ids(&rest.body).len(), wanted);
        assert_eq!(ids(tool.structured()), ids(&rest.body), "{}", tool.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_events_are_found_after_the_upgrade() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    anna.create(&f, &shared, "Harbour");
    anna.create(&f, &private, "Harbour clinic");
    let added = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    let added = added["id"].as_str().unwrap();
    anna.create(&f, added, "Harbour club");
    let kept = anna.step(&f, "POST", "", &json!({"name": "Team"})).body;
    anna.create(&f, kept["id"].as_str().unwrap(), "Harbour team");
    let mine = ["Harbour", "Harbour clinic", "Harbour club", "Harbour team"];
    anna.finds(&f, "harbour", &mine).await;
    // As the version before left them, with a calendar that was deleted then.
    f.admin_sql(&[
        "UPDATE m_calendar.events SET revision=0",
        "UPDATE m_calendar.calendars SET deleted_at=now() WHERE name='Club'",
        "DELETE FROM core.search_documents",
        "DELETE FROM core.search_pending",
    ])
    .await;
    assert_eq!(anna.found(&f, "harbour"), NOBODY);
    reindex(&f).await;
    let left = ["Harbour", "Harbour clinic", "Harbour team"];
    anna.finds(&f, "harbour", &left).await;
    bert.finds(&f, "harbour", &["Harbour"]).await;
    assert_eq!(count(&f, KEPT).await, 3);
    f.stop().await;
}

fn file(uid: &str, title: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20270101T000000Z\r\nDTSTART:20270323T100000Z\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_is_found() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [_, private] = anna.calendars(&f);
    // The second file replaces the event of the first.
    for title in ["Glacier", "Summit"] {
        anna.import(&f, &private, &file("boat", title));
        anna.finds(&f, &title.to_lowercase(), &[title]).await;
    }
    assert_eq!(anna.found(&f, "glacier"), NOBODY);
    assert_eq!(bert.found(&f, "summit"), NOBODY);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_from_a_phone_is_found() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let path = "/dav/calendar/private/boat.ics";
    let mut tag = String::new();
    for title in ["Glacier", "Summit"] {
        let condition = if tag.is_empty() {
            ("If-None-Match", "*")
        } else {
            ("If-Match", tag.as_str())
        };
        let headers = [("Content-Type", "text/calendar"), condition];
        let saved = anna.phone.send("PUT", path, &headers, &file("boat", title));
        assert!(saved.status < 300, "{}", saved.text);
        tag = saved.headers["etag"].clone();
        anna.finds(&f, &title.to_lowercase(), &[title]).await;
    }
    assert_eq!(anna.found(&f, "glacier"), NOBODY);
    let gone = anna.phone.send("DELETE", path, &[("If-Match", &tag)], "");
    assert_eq!(gone.status, 204, "{}", gone.text);
    assert_eq!(anna.found(&f, "summit"), NOBODY);
    assert_eq!(bert.found(&f, "summit"), NOBODY);
    f.stop().await;
}

/// An answer without what differs between two requests for the same thing.
fn plain(mut answer: Reply) -> Value {
    let more = answer.body["next_cursor"].is_string();
    answer.body["next_cursor"] = more.into();
    answer.body
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_and_admin_find_no_private_event_in_search() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    for title in ["Harbour north", "Harbour south"] {
        anna.create(&f, &shared, title);
    }
    bert.finds(&f, "harbour", &["Harbour north", "Harbour south"])
        .await;
    let ask = || {
        [
            "query=harbour",
            "query=harbour&limit=1",
            "query=harbour&limit=2&facets=kind",
            "query=harbuor",
            "query=clinic",
            "limit=2",
        ]
        .map(|q| {
            let path = format!("/api/v1/search?mode=lexical&{q}");
            let answer = f.rest(&bert.callers.0, "GET", &path, None);
            assert_eq!(answer.status, 200, "{q}: {}", answer.text);
            plain(answer)
        })
    };
    let before = ask();
    let sizes = before
        .each_ref()
        .map(|page| page["items"].as_array().unwrap().len());
    assert_eq!(sizes, [2, 1, 2, 2, 0, 2]);
    let added = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    for at in 0..30 {
        let calendar = [&private, added["id"].as_str().unwrap()][at % 2];
        anna.create(&f, calendar, &format!("Harbour clinic {at}"));
    }
    let indexed = "SELECT count(*) FROM core.search_documents WHERE kind='calendar/event'";
    reaches(&f, indexed, 32).await;
    assert_eq!(anna.found(&f, "clinic").len(), 20);
    assert_eq!(ask(), before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_guest_finds_only_their_private_events() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    anna.create(&f, &private, "Harbour clinic");
    let added = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    anna.create(&f, added["id"].as_str().unwrap(), "Harbour club");
    bert.create(&f, &shared, "Harbour");
    anna.finds(
        &f,
        "harbour",
        &["Harbour", "Harbour clinic", "Harbour club"],
    )
    .await;
    let others = bert.step(&f, "POST", "", &json!({"name": "Team"})).body;
    bert.create(&f, others["id"].as_str().unwrap(), "Harbour team");
    bert.finds(&f, "harbour", &["Harbour", "Harbour team"])
        .await;
    set_role(&f, anna.account, "guest").await;
    assert_eq!(anna.found(&f, "harbour"), ["Harbour clinic"]);
    let asked = json!({"query": "harbour", "mode": "lexical"});
    let tool = f.mcp_call(&anna.callers.1, "core_search", &asked);
    let items = tool.structured()["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", tool.text);
    assert_eq!(items[0]["title"], "Harbour clinic");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_calendar_read_nothing_is_found() {
    let f = enabled().await;
    let [anna, _] = two(&f).await;
    let [_, private] = anna.calendars(&f);
    anna.create(&f, &private, "Harbour");
    anna.finds(&f, "harbour", &["Harbour"]).await;
    let app = f.token_for(anna.account, "user", "core:read", "/api");
    let answer = search(&f, &app, "harbour");
    assert_eq!(plain(answer), plain(search(&f, &app, "nothing")));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_moved_to_private_is_gone_at_once() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &shared, "Harbour");
    bert.finds(&f, "harbour", &["Harbour"]).await;
    let to = json!({"calendar": private});
    let moved = anna.rest(&f, "POST", &format!("/events/{id}/move"), &tag, &to);
    assert_eq!(moved.status, 200, "{}", moved.text);
    assert_eq!(bert.found(&f, "harbour"), NOBODY);
    anna.finds(&f, "harbour", &["Harbour"]).await;
    assert_eq!(bert.found(&f, "harbour"), NOBODY);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn when_the_owner_leaves_nobody_finds_it_and_a_return_brings_it_back() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [shared, private] = anna.calendars(&f);
    anna.create(&f, &private, "Harbour clinic");
    anna.create(&f, &shared, "Harbour");
    anna.finds(&f, "harbour", &["Harbour", "Harbour clinic"])
        .await;
    f.leave_home(anna.account).await;
    let path = "/api/v1/search?mode=lexical&query=harbour";
    let denied = f.rest(&anna.callers.0, "GET", path, None);
    assert!(!denied.text.contains("Harbour"), "{}", denied.text);
    assert_eq!(bert.found(&f, "harbour"), ["Harbour"]);
    join(&f, anna.account, "member").await;
    // As after a new sign-in.
    let scopes = "core:read calendar:read";
    let anna = Person {
        callers: (
            f.token_for(anna.account, "user", scopes, "/api"),
            String::new(),
        ),
        ..anna
    };
    anna.finds(&f, "harbour", &["Harbour", "Harbour clinic"])
        .await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_thirty_days_or_with_the_account_nothing_is_left_in_the_search_tables() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let carl = Person::new(&f, f.new_member().await).await;
    for who in [&anna, &carl] {
        let [_, private] = who.calendars(&f);
        who.create(&f, &private, "Harbour");
        let club = who.step(&f, "POST", "", &json!({"name": "Club"})).body;
        who.create(&f, club["id"].as_str().unwrap(), "Harbour club");
        who.finds(&f, "harbour", &["Harbour", "Harbour club"]).await;
    }
    assert_eq!(count(&f, KEPT).await, 4);

    f.leave_home(anna.account).await;
    publish(&f, "membership.removed", anna.account).await;
    let left = "SELECT count(*) FROM m_calendar.calendars WHERE left_at IS NOT NULL";
    reaches(&f, left, 2).await;
    assert_eq!(count(&f, KEPT).await, 4);
    f.admin_sql(&[
        "UPDATE m_calendar.calendars SET left_at=now()-interval '31 days' WHERE left_at IS NOT NULL",
        "UPDATE core.job_schedules SET next_run_at=now()
         WHERE name IN ('calendar.members','calendar.added')",
    ])
    .await;
    reaches(&f, KEPT, 2).await;

    publish(&f, "account.deleted", carl.account).await;
    reaches(&f, KEPT, 0).await;
    reindex(&f).await;
    assert_eq!(count(&f, KEPT).await, 0);
    assert_eq!(bert.found(&f, "harbour"), NOBODY);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_calendar_is_not_found() {
    let f = enabled().await;
    let [anna, _] = two(&f).await;
    let added = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    let club = added["id"].as_str().unwrap();
    anna.create(&f, club, "Harbour");
    anna.finds(&f, "harbour", &["Harbour"]).await;
    let line = hit(&f, &anna, "harbour")["subtitle"].clone();
    assert_eq!(line, day("Tue 23 Mar 2027, 10:00 · Club"));
    anna.step(&f, "DELETE", &format!("/{}", last(club)), &Value::Null);
    assert_eq!(anna.found(&f, "harbour"), NOBODY);
    assert_eq!(count(&f, KEPT).await, 0);
    reindex(&f).await;
    assert_eq!(count(&f, KEPT).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restored_calendar_is_found_by_its_owner_only() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let added = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    let path = format!("/{}", last(added["id"].as_str().unwrap()));
    anna.create(&f, added["id"].as_str().unwrap(), "Harbour");
    anna.finds(&f, "harbour", &["Harbour"]).await;
    // Twice, because an index run after the first one could hide a revision that stays.
    for _ in 0..2 {
        anna.step(&f, "DELETE", &path, &Value::Null);
        assert_eq!(anna.found(&f, "harbour"), NOBODY);
        anna.step(&f, "POST", &format!("{path}/restore"), &Value::Null);
        anna.finds(&f, "harbour", &["Harbour"]).await;
    }
    assert_eq!(bert.found(&f, "harbour"), NOBODY);
    f.stop().await;
}

/// What REST and an assistant find, which is the same.
fn both(f: &Fixture, who: &Person, q: &str) -> Vec<String> {
    let asked = json!({"query": q, "mode": "lexical"});
    let tool = f.mcp_call(&who.callers.1, "core_search", &asked);
    let items = tool.structured()["items"].as_array().unwrap().clone();
    let titles = items.iter().map(|item| item["title"].as_str().unwrap());
    let mut titles: Vec<_> = titles.map(str::to_owned).collect();
    titles.sort();
    assert_eq!(titles, who.found(f, q), "{}", tool.text);
    titles
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_ended_share_ends_the_match_at_once() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let carl = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    set_role(&f, guest.account, "guest").await;
    let added = anna.step(&f, "POST", "", &json!({"name": "Club"})).body;
    let club = added["id"].as_str().unwrap();
    anna.create(&f, club, "Harbour");
    anna.finds(&f, "harbour", &["Harbour"]).await;
    let named = format!("stube:core:account:{}", bert.account.uuid());
    let home = format!("stube:core:household:{}", f.home.uuid());
    // By name, and with the household. Only the second one lets Carl in.
    for (share, carl_finds) in [
        (
            json!({"object": club, "subject": named, "role": "viewer"}),
            &NOBODY[..],
        ),
        (
            json!({"object": club, "subject": home, "audience": "members", "role": "viewer"}),
            &["Harbour"][..],
        ),
    ] {
        for who in [&bert, &carl, &guest] {
            assert_eq!(both(&f, who, "harbour"), NOBODY);
        }
        let made = f.rest(&anna.callers.0, "POST", "/api/v1/shares", Some(share));
        assert!(made.status < 300, "{}", made.text);
        // The index has the event already, so nobody waits for a job.
        assert_eq!(both(&f, &bert, "harbour"), ["Harbour"]);
        assert_eq!(both(&f, &carl, "harbour"), carl_finds);
        assert_eq!(both(&f, &guest, "harbour"), NOBODY);
        let path = format!("/api/v1/shares/{}", made.body["id"].as_str().unwrap());
        let ended = f.rest(&anna.callers.0, "DELETE", &path, None);
        assert_eq!(ended.status, 204, "{}", ended.text);
    }
    for who in [&bert, &carl, &guest] {
        assert_eq!(both(&f, who, "harbour"), NOBODY);
    }
    assert_eq!(both(&f, &anna, "harbour"), ["Harbour"]);
    f.stop().await;
}

/// What the server logs.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn neither_the_audit_nor_the_log_tells_of_an_event_or_a_query() {
    let log = Log::default();
    let writer = log.clone();
    // For every thread of the server. Other tests of this file may write to it too.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(move || writer.clone())
        .init();
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let [_, private] = anna.calendars(&f);
    let before = people::audit(&f, bert.account);
    anna.save(&f, &private, "Xylophon", json!({"notes": "Zaunpfosten"}));
    anna.finds(&f, "zaunpfosten", &["Xylophon"]).await;
    reindex(&f).await;
    assert_eq!(people::audit(&f, bert.account), before);
    f.stop().await;
    tracing::info!("the end");
    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("the end"));
    let text = text.to_lowercase();
    for word in ["xylophon", "zaunpfosten", "stube:calendar:event:"] {
        assert!(!text.contains(word), "{word}");
    }
}
