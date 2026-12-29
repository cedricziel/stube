//! Calendars that a person adds, and what everyone else learns about them.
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
#[path = "common/calendar_people.rs"]
mod people;
#[path = "common/phone.rs"]
mod phone;

use household::{MARCH, demote, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use people::{API, Person, audit, count, event, join, publish, reaches, role, set_role, shape};
use serde_json::{Value, json};
use std::{
    io,
    sync::{Arc, LazyLock, Mutex},
};
use uuid::Uuid;

const NAME: &str = "Chess club Morphy";
const SECRET: &str = "Clinic appointment";
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const ADDED: &str = "SELECT count(*) FROM m_calendar.calendars WHERE added";
const INVALID: &str = "urn:stube:problem:validation";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const FULL: &str = "urn:stube:problem:insufficient-storage";

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

fn fresh() -> String {
    Uuid::now_v7().to_string()
}

impl Person {
    /// The calendars that REST and MCP both list.
    fn listed(&self, f: &Fixture) -> Vec<Value> {
        let listed = self.rest(f, "GET", "/calendars", "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let tool = self.tool(f, "list_calendars", &json!({}));
        assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        listed.body["items"].as_array().unwrap().clone()
    }

    /// The ID of the listed calendar with this name.
    fn calendar(&self, f: &Fixture, name: &str) -> String {
        let listed = self.listed(f);
        let found = listed.iter().find(|item| item["name"] == name).unwrap();
        found["id"].as_str().unwrap().to_owned()
    }

    /// Adds a calendar and returns its ID.
    fn add(&self, f: &Fixture, name: &str) -> String {
        let made = self.rest(f, "POST", "/calendars", "", &json!({"name": name}));
        assert_eq!(made.status, 201, "{}", made.text);
        made.body["id"].as_str().unwrap().to_owned()
    }

    /// The calendars that they can restore, as REST and MCP both list them.
    fn deleted(&self, f: &Fixture) -> Vec<Value> {
        let listed = self.rest(f, "GET", "/calendars?deleted=true", "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let tool = self.tool(f, "list_calendars", &json!({"deleted": true}));
        assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        listed.body["items"].as_array().unwrap().clone()
    }

    /// Deletes or restores through REST.
    fn step(&self, f: &Fixture, method: &str, id: &str) -> Reply {
        let restore = if method == "POST" { "/restore" } else { "" };
        let path = format!("/calendars/{}{restore}", last(id));
        self.rest(f, method, &path, "", &Value::Null)
    }

    /// What the assistant asks before a call, which must have an idempotency key.
    fn asked(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let name = format!("calendar_{name}");
        f.mcp_call_as(&self.callers.1, &name, input, &json!({"elicitation": {}}))
    }

    fn answered(&self, f: &Fixture, name: &str, input: &Value, answer: &Value) -> Reply {
        let asked = self.asked(f, name, input);
        let state = &asked.body["result"]["requestState"];
        if state.is_null() {
            return asked;
        }
        let params = json!({"arguments": input, "requestState": state,
                            "inputResponses": {"confirm": answer}});
        let name = format!("calendar_{name}");
        f.mcp_call_params(&self.callers.1, &name, params, &json!({"elicitation": {}}))
    }

    /// A call with a yes to its question.
    fn confirmed(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let mut input = input.clone();
        if input["idempotency_key"].is_null() {
            input["idempotency_key"] = fresh().into();
        }
        self.answered(f, name, &input, &yes())
    }

    /// The same request through REST and MCP, which are refused alike.
    fn refused(&self, f: &Fixture, body: &Value, status: u16, problem: &str) -> Value {
        let rest = self.rest(f, "POST", "/calendars", "", body);
        assert_eq!((rest.status, rest.problem()), (status, problem), "{body}");
        let tool = self.tool(f, "create_calendar", body);
        assert!(tool.text.contains(problem), "{body}: {}", tool.text);
        rest.body["errors"][0]["pointer"].clone()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_calendar_parity() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let draft = json!({"name": "  Club ", "colour": "red"});
    let club = anna.rest(&f, "POST", "/calendars", "", &draft);
    assert_eq!(club.status, 201, "{}", club.text);
    // Teal and blue are taken by Private and Household, and red by the first.
    let work = anna.tool(&f, "create_calendar", &json!({"name": "Work"}));
    let work = work.structured();
    let look = |calendar: &Value| {
        ["kind", "name", "colour", "events"].map(|field| calendar[field].clone())
    };
    assert_eq!(
        look(&club.body),
        [json!("added"), json!("Club"), json!("red"), json!(0)]
    );
    assert_eq!(
        look(work),
        [json!("added"), json!("Work"), json!("purple"), json!(0)]
    );
    let id = club.body["id"].as_str().unwrap();
    assert!(id.starts_with("stube:calendar:added:"), "{id}");
    anna.create(&f, id, SECRET);

    let listed = anna.listed(&f);
    let looks: Vec<_> = listed.iter().map(look).collect();
    assert_eq!(
        json!(looks),
        json!([
            ["shared", "Household", "blue", 0],
            ["private", "Private", "teal", 0],
            ["added", "Club", "red", 1],
            ["added", "Work", "purple", 0],
        ])
    );
    assert_eq!(
        (&listed[2]["id"], &listed[3]["id"]),
        (&club.body["id"], &work["id"])
    );

    let path = format!("/calendars/{}", last(id));
    let renamed = anna.rest(&f, "PATCH", &path, "", &json!({"name": "Chess"}));
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    assert_eq!(
        look(&renamed.body),
        [json!("added"), json!("Chess"), json!("red"), json!(1)]
    );
    let input = json!({"calendar": work["id"], "colour": "grey"});
    let recoloured = anna.tool(&f, "update_calendar", &input);
    assert_eq!(
        recoloured.structured()["colour"],
        "grey",
        "{}",
        recoloured.text
    );
    assert_eq!(anna.calendar(&f, "Chess"), id);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_creation_makes_one_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", "\"club\"".to_owned()),
    ];
    let body = json!({"name": NAME}).to_string();
    let rest = || {
        let path = format!("{API}/calendars");
        f.rest_with_headers(&anna.callers.0, "POST", &path, &headers, Some(&body))
    };
    let made = rest();
    let again = rest();
    assert_eq!((made.status, again.status), (201, 201));
    assert_eq!(again.body, made.body);
    let input = json!({"name": NAME, "idempotency_key": "club by assistant"});
    let tool = || f.mcp_call(&anna.callers.1, "calendar_create_calendar", &input);
    let made = tool();
    assert_eq!(tool().structured(), made.structured());
    assert_eq!(count(&f, ADDED).await, 2);

    // The stored answer names a calendar that a guest does not see any more.
    set_role(&f, anna.account, "guest").await;
    for again in [rest(), tool()] {
        assert!(again.text.contains(FORBIDDEN), "{}", again.text);
        assert!(!again.text.contains(NAME), "{}", again.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_adds_no_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    anna.listed(&f);
    let draft = json!({"name": NAME});
    set_role(&f, anna.account, "guest").await;
    anna.refused(&f, &draft, 403, FORBIDDEN);
    assert_eq!(count(&f, ADDED).await, 0);
    f.stop().await;
}

/// The answer names a calendar and counts its events, so a change needs both scopes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_scope_alone_adds_and_changes_nothing() {
    let f = enabled().await;
    let mut anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, "Club");
    let whole = anna.callers.clone();
    let path = format!("/calendars/{}", last(&club));
    for scopes in ["core:read calendar:read", "core:read calendar:write"] {
        let token = |kind, path| f.token_for(anna.account, kind, scopes, path);
        anna.callers = (token("user", "/api"), token("agent", "/mcp"));
        for (method, path, tool) in [
            ("POST", "/calendars", "create_calendar"),
            ("PATCH", path.as_str(), "update_calendar"),
        ] {
            let mut body = json!({"name": NAME});
            let rest = anna.rest(&f, method, path, "", &body);
            assert_eq!(rest.status, 403, "{method}: {}", rest.text);
            if method == "PATCH" {
                body["calendar"] = club.as_str().into();
            }
            let tool = anna.tool(&f, tool, &body);
            for answer in [rest, tool] {
                let text = answer.text;
                assert!(
                    !text.contains(":added:") && !text.contains("Club"),
                    "{text}"
                );
            }
        }
    }
    anna.callers = whole;
    assert_eq!(anna.calendar(&f, "Club"), club);
    assert_eq!(count(&f, ADDED).await, 1);
    f.stop().await;
}

/// Sharing comes later. Until then the core refuses it, also for the owner.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_cannot_share_an_added_calendar_yet() {
    const RELATIONS: &str = "SELECT count(*) FROM core.authz_tuples
        WHERE object_type='calendar/added'";
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, NAME);
    assert_eq!(count(&f, RELATIONS).await, 1);
    let person = format!("stube:core:account:{}", ben.account.uuid());
    let household = format!("stube:core:household:{}", f.home.uuid());
    for subject in [&person, &household] {
        for role in ["viewer", "editor", "owner"] {
            let share = json!({"object": club, "subject": subject, "role": role});
            let rest = f.rest(
                &anna.callers.0,
                "POST",
                "/api/v1/shares",
                Some(share.clone()),
            );
            let tool = f.mcp_call(&anna.callers.1, "core_share", &share);
            for answer in [rest, tool] {
                assert!(
                    answer.text.contains("urn:stube:problem:validation"),
                    "{share}: {}",
                    answer.text
                );
            }
        }
    }
    assert_eq!(count(&f, RELATIONS).await, 1);
    assert_eq!(ben.listed(&f).len(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn twenty_first_calendar_is_refused() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    for n in 1..20 {
        anna.add(&f, &format!("Calendar {n}"));
    }
    // Two at once for the last place.
    let mut statuses = std::thread::scope(|threads| {
        let ask = [0, 1].map(|_| {
            threads.spawn(|| {
                let made = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "Last"}));
                made.status
            })
        });
        ask.map(|one| one.join().unwrap())
    });
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 507]);
    anna.refused(&f, &json!({"name": "More"}), 507, FULL);
    assert_eq!(count(&f, ADDED).await, 20);
    // Each person has their own limit.
    ben.add(&f, "Work");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn misleading_names_are_refused() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let long = "x".repeat(61);
    for name in [
        "",
        "  ",
        &long,
        "Private",
        " household ",
        "PRIVATE",
        "Priv\u{200d}ate",
        "Club\nHousehold",
        "\u{202e}bulC",
        "Clu\u{200b}b",
        "\u{fe0f}",
    ] {
        let at = anna.refused(&f, &json!({"name": name}), 400, INVALID);
        assert_eq!(at, "/name", "{name:?}");
    }
    let rest = json!({"name": "Club", "colour": "#ff0000"});
    assert_eq!(anna.refused(&f, &rest, 400, INVALID), "/colour");
    anna.refused(&f, &json!({"colour": "red"}), 400, INVALID);
    assert_eq!(count(&f, ADDED).await, 0);

    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{2764}\u{fe0f} Zoë";
    let club = anna.add(&f, family);
    assert_eq!(anna.calendar(&f, family), club);
    let path = format!("/calendars/{}", last(&club));
    for change in [
        json!({"name": "Private"}),
        json!({"colour": "mauve"}),
        json!({}),
    ] {
        let kept = anna.rest(&f, "PATCH", &path, "", &change);
        assert_eq!((kept.status, kept.problem()), (400, INVALID), "{change}");
    }
    // Everyone has the other two, under names that say who sees them.
    for name in ["Private", "Household"] {
        let id = anna.calendar(&f, name);
        let path = format!("/calendars/{}", last(&id));
        let change = json!({"name": "Family"});
        let kept = anna.rest(&f, "PATCH", &path, "", &change);
        assert_eq!((kept.status, kept.problem()), (400, INVALID));
        let input = json!({"calendar": id, "name": "Family"});
        let kept = anna.tool(&f, "update_calendar", &input);
        assert!(kept.text.contains(INVALID), "{}", kept.text);
    }
    assert_eq!(anna.calendar(&f, family), club);
    f.stop().await;
}

/// Everything that names a calendar, with this one.
fn ask(f: &Fixture, who: &Person, calendar: &str, own: &(String, String)) -> Vec<Reply> {
    let id = last(calendar);
    let mut answers = Vec::new();
    for (method, path, tag, body) in [
        (
            "PATCH",
            format!("/calendars/{id}"),
            "",
            json!({"name": "Mine"}),
        ),
        ("GET", format!("/calendars/{id}/export"), "", Value::Null),
        ("POST", "/events".into(), "", event(calendar, "Mine")),
        (
            "PUT",
            format!("/events/{}", fresh()),
            "",
            json!({"ical": PICKUP, "calendar": calendar}),
        ),
        (
            "POST",
            format!("/events/{}/move", own.0),
            &own.1,
            json!({"calendar": calendar}),
        ),
    ] {
        answers.push(who.rest(f, method, &path, tag, &body));
    }
    let file = [("Content-Type", "text/calendar".to_owned())];
    let path = format!("{API}/calendars/{id}/import");
    answers.push(f.rest_with_headers(&who.callers.0, "POST", &path, &file, Some(PICKUP)));
    let mut query = MARCH.to_vec();
    query.push(("calendar", calendar));
    answers.push(occurrences(f, &who.callers, &query));
    for (name, input) in [
        (
            "update_calendar",
            json!({"calendar": calendar, "name": "Mine"}),
        ),
        ("create_event", event(calendar, "Mine")),
        (
            "import_events",
            json!({"calendar": calendar, "ical": PICKUP, "dry_run": true}),
        ),
    ] {
        answers.push(who.tool(f, name, &input));
    }
    let share = json!({"object": calendar, "role": "viewer",
                       "subject": format!("stube:core:account:{}", who.account.uuid())});
    let resolve = json!({"ids": [calendar]});
    for (path, body) in [
        ("/api/v1/shares", share),
        ("/api/v1/objects/resolve", resolve),
    ] {
        answers.push(f.rest(&who.callers.0, "POST", path, Some(body)));
    }
    answers.push(who.step(f, "DELETE", calendar));
    let named = json!({"calendar": calendar});
    answers.push(who.confirmed(f, "delete_calendar", &named));
    let folder = format!("/dav/calendar/{id}/");
    let file = format!("{folder}pickup.ics");
    for (method, path) in [("PROPFIND", &folder), ("REPORT", &folder), ("GET", &file)] {
        answers.push(who.phone.send(method, path, &[("Depth", "1")], ""));
    }
    answers
}

/// One person each, because the household's people share the MCP client's rate limit here.
async fn finds_no_added_calendar(set: &str) {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let who = &Person::new(&f, f.new_member().await).await;
    // An owner or admin also runs the server here; a member has no rights beyond their own.
    if set != "member" {
        role(&f, who.account, set).await;
    }
    let club = anna.add(&f, NAME);
    let (id, tag) = anna.create(&f, &club, SECRET);
    let nowhere = format!("stube:calendar:added:{}", fresh());
    assert_eq!(who.listed(&f).len(), 2);
    let private = who.calendar(&f, "Private");
    let own = who.create(&f, &private, "Mine");
    let seen = occurrences(&f, &who.callers, &MARCH);
    assert_eq!(seen.body["items"].as_array().unwrap().len(), 1);
    let events = who.rest(&f, "GET", "/events", "", &Value::Null);
    assert_eq!(events.body, json!({"ids": []}));

    let theirs = ask(&f, who, &club, &own);
    let unknown = ask(&f, who, &nowhere, &own);
    for (n, (theirs, unknown)) in theirs.iter().zip(&unknown).enumerate() {
        assert_eq!(
            shape(theirs, last(&club)),
            shape(unknown, last(&nowhere)),
            "{n}"
        );
        assert!(!theirs.text.contains(NAME) && !theirs.text.contains(SECRET));
    }
    assert!(theirs[..7].iter().all(|answer| answer.status == 404));
    // The ID with the type of the default calendars names nothing either.
    let other = club.replace(":added:", ":calendar:");
    let mut query = MARCH.to_vec();
    query.push(("calendar", &other));
    assert_eq!(occurrences(&f, &who.callers, &query).status, 404);

    for (method, body) in [
        ("GET", Value::Null),
        ("PATCH", json!({"title": "Mine"})),
        ("DELETE", Value::Null),
        ("PUT", json!({"ical": PICKUP})),
    ] {
        let ask = |id: &str| who.rest(&f, method, &format!("/events/{id}"), &tag, &body);
        let (theirs, nothing) = (ask(&id), fresh());
        assert_eq!(
            shape(&theirs, &id),
            shape(&ask(&nothing), &nothing),
            "{method}"
        );
    }
    for path in [
        "/dav/calendar/",
        "/dav/calendar/household/",
        "/dav/calendar/private/",
    ] {
        let answer = who.phone.send("PROPFIND", path, &[("Depth", "1")], "");
        assert_eq!(answer.status, 207);
        assert!(!answer.text.contains(&id) && !answer.text.contains(NAME));
    }
    assert_eq!(anna.text(&f, &id).body["etag"], tag);
    assert_eq!(anna.calendar(&f, NAME), club);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_finds_no_added_calendar() {
    finds_no_added_calendar("owner").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn admin_finds_no_added_calendar() {
    finds_no_added_calendar("admin").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn member_finds_no_added_calendar() {
    finds_no_added_calendar("member").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_guest_loses_sight_of_what_they_added() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, NAME);
    let (id, _) = anna.create(&f, &club, SECRET);
    set_role(&f, anna.account, "guest").await;
    publish(&f, "membership.updated", anna.account).await;
    let names: Vec<_> = anna
        .listed(&f)
        .iter()
        .map(|item| item["name"].clone())
        .collect();
    assert_eq!(names, ["Private"]);
    assert_eq!(anna.text(&f, &id).status, 404);
    // Someone who joins gets the default calendars, whatever others have added.
    let joined = f.new_member().await;
    publish(&f, "membership.created", joined).await;
    let all = "SELECT count(*) FROM m_calendar.calendars";
    reaches(&f, all, 5).await;
    let never = Person::new(&f, f.new_member().await).await;
    demote(&f, never.account).await;
    let none = never.rest(&f, "GET", "/calendars", "", &Value::Null);
    assert_eq!(none.status, 403);
    set_role(&f, anna.account, "member").await;
    assert_eq!(anna.calendar(&f, NAME), club);
    assert_eq!(anna.text(&f, &id).body["event"]["title"], SECRET);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_move_and_export_reach_an_added_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    let club = anna.add(&f, "Zoë’s \"Club\"");
    let path = format!("{API}/calendars/{}", last(&club));
    let private = PICKUP.replace("BEGIN:VEVENT\r\n", "BEGIN:VEVENT\r\nCLASS:PRIVATE\r\n");
    let private = private.replace("BEGIN:VEVENT\nUID", "BEGIN:VEVENT\nCLASS:PRIVATE\nUID");
    assert!(private.contains("CLASS:PRIVATE"));
    let file = [("Content-Type", "text/calendar".to_owned())];
    let import = format!("{path}/import");
    let read = f.rest_with_headers(&anna.callers.0, "POST", &import, &file, Some(&private));
    assert_eq!(read.status, 200, "{}", read.text);
    // Nobody else sees the calendar, so nothing is left out.
    assert_eq!(
        (&read.body["new"], &read.body["calendar"]),
        (&json!(1), &json!(club))
    );

    let mut query = MARCH.to_vec();
    query.push(("calendar", &club));
    let days = occurrences(&f, &anna.callers, &query);
    let day = &days.body["items"][0];
    assert_eq!(day["calendar"], club);
    let saved = f.rest(&anna.callers.0, "GET", &format!("{path}/export"), None);
    assert!(saved.text.contains("Practice pickup"), "{}", saved.text);
    assert_eq!(
        saved.headers["content-disposition"],
        "attachment; filename=\"Zo__s _Club_.ics\"; \
         filename*=UTF-8''Zo%C3%AB%E2%80%99s%20%22Club%22.ics"
    );
    let resolve = json!({"ids": [club]});
    let named = f.rest(
        &anna.callers.0,
        "POST",
        "/api/v1/objects/resolve",
        Some(resolve),
    );
    assert_eq!(
        named.body["items"][0]["title"], "Zoë’s \"Club\"",
        "{}",
        named.text
    );
    assert_eq!(named.body["items"][0]["type"], "calendar/added");

    let old = last(day["id"].as_str().unwrap()).to_owned();
    let tag = day["etag"].as_str().unwrap();
    let to = json!({"calendar": shared_id(&f)});
    let moved = anna.rest(&f, "POST", &format!("/events/{old}/move"), tag, &to);
    assert_eq!(moved.status, 200, "{}", moved.text);
    let new = last(moved.body["id"].as_str().unwrap()).to_owned();
    assert_eq!(ben.text(&f, &new).status, 200);
    assert_eq!(anna.text(&f, &old).status, 404);
    let to = json!({"calendar": club});
    let tag = moved.body["etag"].as_str().unwrap();
    let back = anna.rest(&f, "POST", &format!("/events/{new}/move"), tag, &to);
    assert_eq!(back.body["calendar"], club, "{}", back.text);
    assert_eq!(ben.text(&f, &new).status, 404);
    f.stop().await;
}

/// What the server wrote to its log.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

static LOG: LazyLock<Log> = LazyLock::new(|| {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .init();
    log
});

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn added_calendar_leaves_no_name_in_audit_events_or_logs() {
    const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
        + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
        + (SELECT count(*) FROM core.search_documents) + (SELECT count(*) FROM core.change_log)";
    let secret = "Quiet matters";
    LazyLock::force(&LOG);
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    role(&f, f.account, "owner").await;
    anna.listed(&f);
    let before = count(&f, TRACES).await;
    let entries = audit(&f, f.account).len();
    let id = anna.add(&f, secret);
    let path = format!("/calendars/{}", last(&id));
    let change = json!({"name": format!("{secret} two"), "colour": "pink"});
    assert_eq!(anna.rest(&f, "PATCH", &path, "", &change).status, 200);
    let bad = json!({"name": format!("{secret}\nx")});
    assert_eq!(anna.rest(&f, "PATCH", &path, "", &bad).status, 400);
    anna.create(&f, &id, SECRET);
    f.rest(&anna.callers.0, "GET", &format!("{API}{path}/export"), None);
    assert_eq!(count(&f, TRACES).await, before);

    let after = audit(&f, f.account);
    assert_eq!(after.len(), entries + 1);
    let text = json!(after).to_string();
    assert!(text.contains(last(&id)));
    let log = String::from_utf8_lossy(&LOG.0.lock().unwrap()).into_owned();
    assert_ne!(log, "");
    for text in [text, log] {
        assert!(!text.contains(secret) && !text.contains(SECRET), "{text}");
    }
    let token = f.token_for(anna.account, "user", "core:read", "/api");
    let denied = f.rest(&token, "GET", "/api/v1/authz/audit", None);
    assert_eq!(denied.status, 403, "{}", denied.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assistant_says_who_sees_an_added_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, "Household, seen by all but guests");
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let ask = |tool: &str, args: &Value| {
        let asked = f.mcp_call_as(&anna.callers.1, tool, args, &json!({"elicitation": {}}));
        let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        assert!(message.is_string(), "{}", asked.text);
        message.as_str().unwrap().to_owned()
    };
    let change = json!({"calendar": club, "name": "Work", "colour": "red",
                        "idempotency_key": fresh()});
    let asked = ask("calendar_update_calendar", &change);
    // The name says something false, so it stands after what is true.
    let words = "\"Added calendar, seen only by you (Household, seen by all but gue…): \
                 new colour red, new name Work\"";
    assert!(asked.contains(words), "{asked}");
    let (event, tag) = anna.create(&f, &anna.calendar(&f, "Private"), "Pickup");
    let event = format!("stube:calendar:event:{event}");
    let step = json!({"id": event, "if_match": tag, "calendar": club,
                      "idempotency_key": fresh()});
    let asked = ask("calendar_move_event", &step);
    assert!(asked.contains("gue…): "), "{asked}");
    let import = json!({"calendar": club, "ical": PICKUP, "dry_run": false,
                        "idempotency_key": fresh()});
    let asked = ask("calendar_import_events", &import);
    let words = "Added calendar, seen only by you (Household, seen by all but gue…): 1 new";
    assert!(asked.contains(words), "{asked}");
    let id = format!("stube:calendar:event:{}", fresh());
    let save = json!({"id": id, "ical": PICKUP, "calendar": club, "idempotency_key": fresh()});
    let asked = ask("calendar_put_event", &save);
    assert!(
        asked.contains("\"Added calendar, seen only by you ("),
        "{asked}"
    );
    assert_eq!(count(&f, ADDED).await, 1);
    f.stop().await;
}

/// The owner gets the same answers as for a calendar that never was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_calendar_is_unknown_everywhere() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, NAME);
    let (id, tag) = anna.create(&f, &club, SECRET);
    let own = anna.create(&f, &anna.calendar(&f, "Private"), "Mine");
    assert_eq!(anna.step(&f, "DELETE", &club).status, 204);

    let nowhere = format!("stube:calendar:added:{}", fresh());
    let theirs = ask(&f, &anna, &club, &own);
    let unknown = ask(&f, &anna, &nowhere, &own);
    for (n, (theirs, unknown)) in theirs.iter().zip(&unknown).enumerate() {
        assert_eq!(
            shape(theirs, last(&club)),
            shape(unknown, last(&nowhere)),
            "{n}"
        );
        assert!(!theirs.text.contains(NAME) && !theirs.text.contains(SECRET));
    }
    assert_eq!(anna.listed(&f).len(), 2);
    let seen = occurrences(&f, &anna.callers, &MARCH);
    assert_eq!(seen.body["items"].as_array().unwrap().len(), 1);
    for (method, body) in [
        ("GET", Value::Null),
        ("PATCH", json!({"title": "Mine"})),
        ("DELETE", Value::Null),
        ("PUT", json!({"ical": PICKUP})),
    ] {
        let ask = |id: &str| anna.rest(&f, method, &format!("/events/{id}"), &tag, &body);
        let nothing = fresh();
        assert_eq!(
            shape(&ask(&id), &id),
            shape(&ask(&nothing), &nothing),
            "{method}"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_calendar_keeps_ids_and_etags() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, NAME);
    let before = anna.listed(&f);
    let (id, tag) = anna.create(&f, &club, SECRET);
    let event = anna.text(&f, &id).body;
    assert_eq!(anna.step(&f, "DELETE", &club).status, 204);
    f.admin_sql(&[
        "UPDATE m_calendar.calendars SET deleted_at=now()-interval '29 days'
        WHERE deleted_at IS NOT NULL",
    ])
    .await;
    let restored = anna.step(&f, "POST", &club);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let mut listed = anna.listed(&f);
    assert_eq!(listed[2], restored.body);
    listed[2]["events"] = 0.into();
    assert_eq!(listed, before);
    assert_eq!(anna.text(&f, &id).body, event);
    assert_eq!(event["etag"], tag);
    assert_eq!(anna.deleted(&f), Vec::<Value>::new());

    // The days are over, also when the daily job has not run yet.
    assert_eq!(anna.step(&f, "DELETE", &club).status, 204);
    f.admin_sql(&[
        "UPDATE m_calendar.calendars SET deleted_at=now()-interval '31 days'
        WHERE deleted_at IS NOT NULL",
    ])
    .await;
    assert_eq!(anna.step(&f, "POST", &club).status, 404);
    assert_eq!(anna.deleted(&f), Vec::<Value>::new());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_owner_deletes_or_restores() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    role(&f, f.account, "owner").await;
    let club = anna.add(&f, NAME);
    let nobody = |who: &Person, method: &str| {
        let answer = who.step(&f, method, &club);
        assert_eq!(answer.status, 404, "{method}: {}", answer.text);
        assert!(!answer.text.contains(NAME));
    };
    nobody(&ben, "DELETE");
    nobody(&ben, "POST");
    let input = json!({"calendar": club});
    let missing = "urn:stube:problem:not-found";
    let tool = ben.tool(&f, "restore_calendar", &input);
    assert!(tool.text.contains(missing), "{}", tool.text);
    // A calendar that is there cannot be restored.
    nobody(&anna, "POST");
    set_role(&f, anna.account, "guest").await;
    nobody(&anna, "DELETE");
    set_role(&f, anna.account, "member").await;
    assert_eq!(anna.step(&f, "DELETE", &club).status, 204);
    nobody(&anna, "DELETE");
    nobody(&ben, "POST");
    assert_eq!(ben.deleted(&f), Vec::<Value>::new());
    set_role(&f, anna.account, "guest").await;
    nobody(&anna, "POST");
    assert_eq!(anna.deleted(&f), Vec::<Value>::new());
    set_role(&f, anna.account, "member").await;

    for name in ["Private", "Household"] {
        let id = anna.calendar(&f, name);
        let kept = anna.step(&f, "DELETE", &id);
        assert_eq!((kept.status, kept.problem()), (400, INVALID));
        let kept = anna.confirmed(&f, "delete_calendar", &json!({"calendar": id}));
        assert!(kept.text.contains(INVALID), "{}", kept.text);
    }
    let wrong = anna.rest(&f, "GET", "/calendars?deleted=maybe", "", &Value::Null);
    assert_eq!((wrong.status, wrong.problem()), (400, INVALID));

    // A deleted one takes a place until it is gone for good.
    for n in 1..20 {
        anna.add(&f, &format!("Calendar {n}"));
    }
    let more = anna.rest(&f, "POST", "/calendars", "", &json!({"name": "More"}));
    assert_eq!((more.status, more.problem()), (507, FULL));
    assert_eq!(anna.step(&f, "POST", &club).status, 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_calendar_parity() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (club, work) = (anna.add(&f, "Club"), anna.add(&f, "Work"));
    for id in [&club, &work] {
        anna.create(&f, id, SECRET);
    }
    let before = anna.listed(&f);
    assert_eq!(anna.step(&f, "DELETE", &club).status, 204);
    let input = json!({"calendar": work});
    let gone = anna.confirmed(&f, "delete_calendar", &input);
    assert_eq!(
        gone.structured(),
        &json!({"deleted": true}),
        "{}",
        gone.text
    );
    let mut deleted = anna.deleted(&f);
    for calendar in &mut deleted {
        let fields = calendar.as_object_mut().unwrap();
        let until = fields.remove("restorable_until").unwrap();
        assert!(until.as_str().unwrap().ends_with('Z'), "{until}");
    }
    assert_eq!(deleted, before[2..]);
    assert_eq!(anna.listed(&f), before[..2]);

    assert_eq!(anna.step(&f, "POST", &club).body, before[2]);
    let back = anna.tool(&f, "restore_calendar", &input);
    assert_eq!(back.structured(), &before[3], "{}", back.text);
    assert_eq!(anna.listed(&f), before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_deletion_answers_once() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, NAME);
    let send = |method: &str, step: &str, key: &str| {
        let key = [("Idempotency-Key", format!("\"{key}\""))];
        let path = format!("{API}/calendars/{}{step}", last(&club));
        f.rest_with_headers(&anna.callers.0, method, &path, &key, None)
    };
    assert_eq!(send("DELETE", "", "delete").status, 204);
    let again = send("DELETE", "", "delete");
    assert_eq!((again.status, again.idempotency_replayed()), (204, true));
    let back = send("POST", "/restore", "restore");
    let again = send("POST", "/restore", "restore");
    assert_eq!((again.status, &again.body), (200, &back.body));
    assert!(again.idempotency_replayed());
    // A late repetition of the deletion takes nothing away.
    assert_eq!(send("DELETE", "", "delete").status, 204);
    assert_eq!(anna.calendar(&f, NAME), club);

    let input = json!({"calendar": club, "idempotency_key": "delete by assistant"});
    let gone = anna.confirmed(&f, "delete_calendar", &input);
    let again = anna.confirmed(&f, "delete_calendar", &input);
    assert_eq!(gone.structured(), again.structured(), "{}", again.text);
    // The stored answer to the restore names a calendar that is deleted now.
    let again = send("POST", "/restore", "restore");
    assert_eq!(again.status, 404, "{}", again.text);
    assert!(!again.text.contains(NAME));
    assert_eq!(anna.deleted(&f).len(), 1);
    f.stop().await;
}

/// The fixture's approval lets an assistant change things without a question.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standing_approval_cannot_delete_a_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, "Household, seen by all but guests");
    anna.create(&f, &club, SECRET);
    let input = json!({"calendar": club, "idempotency_key": "delete"});
    let refused = f.mcp_call(&anna.callers.1, "calendar_delete_calendar", &input);
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(refused.text.contains(required), "{}", refused.text);
    let question = |asked: &Reply| {
        let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        message.as_str().unwrap().to_owned()
    };
    let asked = question(&anna.asked(&f, "delete_calendar", &input));
    // What is true comes first, and the name that says something false last.
    let words = "Delete a calendar: \"With its 1 event, restorable for 30 days: Added calendar, \
                 seen only by you (Household, seen by all but gue…)\"";
    assert!(asked.starts_with(words), "{asked}");
    let no = json!({"action": "decline"});
    let kept = anna.answered(&f, "delete_calendar", &input, &no);
    assert!(
        kept.text
            .contains("urn:stube:problem:mcp:confirmation-declined"),
        "{}",
        kept.text
    );
    assert_eq!(anna.listed(&f).len(), 3);
    // The longest question is not cut before the name.
    f.admin_sql(&["INSERT INTO m_calendar.events
        (household_id,id,href,uid,etag,payload,indexed,calendar_id)
        SELECT household_id,gen_random_uuid(),n::text,n::text,gen_random_uuid(),payload,true,calendar_id
        FROM m_calendar.events, generate_series(1,19999) n WHERE calendar_id IS NOT NULL"])
        .await;
    let asked = question(&anna.asked(&f, "delete_calendar", &input));
    assert!(
        asked.contains("all 20000 events") && asked.contains("gue…)\""),
        "{asked}"
    );
    f.stop().await;
}

const LEFT: &str = "SELECT count(*) FROM m_calendar.calendars WHERE added AND left_at IS NOT NULL";

/// Anna's calendar with one event, after she was removed.
async fn removed(f: &Fixture) -> (Person, Person, String, String) {
    let anna = Person::new(f, f.new_member().await).await;
    let owner = Person::new(f, f.account).await;
    role(f, f.account, "owner").await;
    let club = anna.add(f, NAME);
    let (id, _) = anna.create(f, &club, SECRET);
    f.leave_home(anna.account).await;
    publish(f, "membership.removed", anna.account).await;
    reaches(f, LEFT, 1).await;
    (anna, owner, club, id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_owner_finds_added_calendars() {
    let f = enabled().await;
    let (anna, owner, club, id) = removed(&f).await;
    let denied = anna.rest(&f, "GET", "/calendars", "", &Value::Null);
    assert!(matches!(denied.status, 401 | 403), "{}", denied.text);
    assert_eq!(owner.listed(&f).len(), 2);
    assert_eq!(owner.step(&f, "DELETE", &club).status, 404);
    // As a guest it is not theirs to use yet, and it is not deleted either.
    join(&f, anna.account, "guest").await;
    reaches(&f, LEFT, 0).await;
    assert_eq!(anna.listed(&f).len(), 1);
    assert_eq!(anna.text(&f, &id).status, 404);
    set_role(&f, anna.account, "member").await;
    assert_eq!(anna.calendar(&f, NAME), club);
    let read = anna.text(&f, &id);
    assert_eq!(read.body["event"]["title"], SECRET, "{}", read.text);
    let renamed = json!({"name": "Chess"});
    let path = format!("/calendars/{}", last(&club));
    let renamed = anna.rest(&f, "PATCH", &path, "", &renamed);
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    assert_eq!(owner.text(&f, &id).status, 404);
    f.stop().await;
}

/// Lets someone see or change an added calendar. The core refuses its shares until the
/// type has share roles.
async fn let_in(f: &Fixture, calendar: &str, role: &str, person: &Person) {
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.authz_tuples (id,household_id,object_type,object_id,relation,
             subject_type,subject_id,created_at)
         VALUES (gen_random_uuid(),$1,'calendar/added',$2::uuid,$3,'core/account',$4,now())",
    )
    .bind(f.home.uuid())
    .bind(last(calendar))
    .bind(role)
    .bind(person.account.uuid())
    .execute(&f.admin_pool().await)
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_account_leaves_what_others_see() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    role(&f, f.account, "owner").await;
    let (club, alone) = (anna.add(&f, NAME), anna.add(&f, "Diary"));
    let (id, _) = anna.create(&f, &club, SECRET);
    anna.create(&f, &alone, "Alone");
    let_in(&f, &club, "viewer", &bert).await;
    assert_eq!(bert.text(&f, &id).status, 200);
    f.leave_home(anna.account).await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(&f, ADDED, 1).await;
    let read = bert.text(&f, &id);
    assert_eq!(read.body["event"]["title"], SECRET, "{}", read.text);
    // The household's owner still learns nothing, and Bert got no new right.
    assert_eq!(owner.text(&f, &id).status, 404);
    assert_eq!(owner.step(&f, "DELETE", &club).status, 404);
    assert_eq!(owner.listed(&f).len(), 2);
    assert!(matches!(bert.step(&f, "DELETE", &club).status, 403 | 404));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_account_leaves_no_added_calendar() {
    const EVENTS: &str = "SELECT count(*) FROM m_calendar.events";
    const RIGHTS: &str = "SELECT (SELECT count(*) FROM core.authz_tuples
            WHERE object_type='calendar/added')
        + (SELECT count(*) FROM core.authz_held_tuples WHERE object_type='calendar/added')";
    let f = enabled().await;
    let (anna, owner, ..) = removed(&f).await;
    let work = owner.add(&f, "Work");
    owner.create(&f, &work, "Review");
    // Also while Calendar is off: this event comes once.
    f.admin_sql(&["UPDATE core.household_modules SET enabled=false"])
        .await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(&f, ADDED, 1).await;
    assert_eq!(count(&f, EVENTS).await, 1);
    assert_eq!(count(&f, RIGHTS).await, 1);
    f.stop().await;
}
