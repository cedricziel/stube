//! The birthdays of contacts in the calendar: whoever may not see the contact gets nothing.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/log.rs"]
mod log;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/calendar_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/phone.rs"]
mod phone;

use household::{MARCH, enable, occurrences};
use log::Log;
use parity::{Fixture, Reply};
use people::{API, Person, count, event, role, set_role, shape};
use serde_json::{Value, json};
use stube_sdk::{AccountId, db::sqlx};
use uuid::Uuid;

const BOOKS: &str = "/api/contacts/v1/books";
const CARDS: &str = "/api/contacts/v1/cards";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const SCOPES: &str =
    "core:read core:write calendar:read calendar:write contacts:read contacts:write";
const FILE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Test//EN\r\n\
    BEGIN:VEVENT\r\nUID:pickup\r\nDTSTAMP:20270301T080000Z\r\nDTSTART:20270323T150000Z\r\n\
    SUMMARY:Pickup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

async fn both() -> Fixture {
    let burst = ("STUBE_MCP__RATE_LIMIT__TOOL_CALL_BURST", "1000");
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_calendar::Calendar::default()),
    ];
    let f = Fixture::with_modules_and_env(modules, &[burst]).await;
    enable(&f, f.home).await;
    f
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn scoped(f: &Fixture, account: AccountId, scopes: &str) -> (String, String) {
    let token = |kind, path| f.token_for(account, kind, scopes, path);
    (token("user", "/api"), token("agent", "/mcp"))
}

/// A person who may read and change calendars and contacts.
async fn person(f: &Fixture, account: AccountId) -> Person {
    let mut person = Person::new(f, account).await;
    person.callers = scoped(f, account, SCOPES);
    person
}

async fn member(f: &Fixture) -> Person {
    person(f, f.new_member().await).await
}

/// A request to Contacts that has to work.
fn contacts(f: &Fixture, who: &Person, method: &str, path: &str, tag: &str, body: &Value) -> Value {
    let mut headers = vec![
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    if !tag.is_empty() {
        headers.push(("If-Match", format!("\"{tag}\"")));
    }
    let body = (!body.is_null()).then(|| body.to_string());
    let done = f.rest_with_headers(&who.callers.0, method, path, &headers, body.as_deref());
    assert!((200..300).contains(&done.status), "{method} {}", done.text);
    done.body
}

fn book(f: &Fixture, who: &Person, kind: &str) -> String {
    let books = contacts(f, who, "GET", BOOKS, "", &Value::Null);
    let mut items = books["items"].as_array().unwrap().iter();
    let found = items.find(|book| book["kind"] == kind).unwrap();
    found["id"].as_str().unwrap().to_owned()
}

fn add_book(f: &Fixture, who: &Person) -> String {
    let made = contacts(f, who, "POST", BOOKS, "", &json!({"name": "Club"}));
    made["id"].as_str().unwrap().to_owned()
}

/// Saves a contact. Returns its path and its revision.
fn contact(f: &Fixture, who: &Person, book: &str, name: &str, birthday: &str) -> (String, String) {
    let card = json!({"book": book, "first_name": name, "birthday": birthday});
    let made = contacts(f, who, "POST", CARDS, "", &card);
    let path = format!("{CARDS}/{}?book={book}", made["href"].as_str().unwrap());
    (path, made["revision"].as_str().unwrap().to_owned())
}

/// The calendars as REST and MCP both list them.
fn calendars(f: &Fixture, who: &Person) -> Vec<Value> {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    assert_eq!(list.status, 200, "{}", list.text);
    let tool = who.tool(f, "list_calendars", &json!({}));
    assert_eq!(tool.structured(), &list.body, "{}", tool.text);
    list.body["items"].as_array().unwrap().clone()
}

fn entry(f: &Fixture, who: &Person) -> Option<Value> {
    let mut found = calendars(f, who);
    found.retain(|item| item["birthdays"] == true);
    assert!(found.len() < 2);
    found.pop()
}

fn entry_id(f: &Fixture, who: &Person) -> String {
    entry(f, who).unwrap()["id"].as_str().unwrap().to_owned()
}

fn days(f: &Fixture, who: &Person, query: &[(&str, &str)]) -> Vec<Value> {
    let shown = occurrences(f, &who.callers, query);
    assert_eq!(shown.status, 200, "{}", shown.text);
    assert_eq!(shown.body["incomplete"], false, "{}", shown.text);
    shown.body["items"].as_array().unwrap().clone()
}

fn between<'a>(from: &'a str, to: &'a str) -> [(&'a str, &'a str); 3] {
    [("from", from), ("to", to), ("time_zone", "Europe/Berlin")]
}

fn titles(items: &[Value]) -> Vec<&str> {
    let titles = items.iter().map(|item| item["title"].as_str().unwrap());
    titles.collect()
}

/// Whose birthdays this person gets in March 2027, and how many the entry counts.
fn sees(f: &Fixture, who: &Person) -> (Vec<String>, i64) {
    let mut items = days(f, who, &MARCH);
    items.retain(|item| item.get("birthday").is_some());
    let names = titles(&items).into_iter().map(str::to_owned).collect();
    (names, entry(f, who).unwrap()["events"].as_i64().unwrap())
}

#[track_caller]
fn assert_sees(f: &Fixture, who: &Person, names: &[&str]) {
    let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
    let number = i64::try_from(names.len()).unwrap();
    assert_eq!(sees(f, who), (names, number));
}

/// Lets one person see an added book, as a share does.
async fn let_see(f: &Fixture, book: &str, who: &Person) {
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.authz_tuples (id,household_id,object_type,object_id,relation,
             subject_type,subject_id,subject_relation,created_at)
         VALUES (gen_random_uuid(),$1,'contacts/added',$2::uuid,'viewer','core/account',$3,
             NULL,now())",
    )
    .bind(f.home.uuid())
    .bind(last(book))
    .bind(who.account.uuid())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}

async fn switch_contacts(f: &Fixture, who: &Person, on: bool) {
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.household_modules (household_id,module_id,enabled,updated_by)
         VALUES ($1,'contacts',$2,$3)
         ON CONFLICT (household_id,module_id) DO UPDATE SET enabled=$2",
    )
    .bind(f.home)
    .bind(on)
    .bind(f.account)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    // The server keeps the old answer for up to 5 seconds. A real switch would have told it.
    let mut tries = 0;
    loop {
        let modules = f.rest(&who.callers.0, "GET", "/api/v1/household/modules", None);
        let mut items = modules.body["items"].as_array().unwrap().iter();
        if items.any(|item| item["id"] == "contacts" && item["enabled"] == true) == on {
            return;
        }
        tries += 1;
        assert!(tries < 120, "the server never saw the switch");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn others_never_get_a_private_birthday() {
    const SECRET: &str = "Clinic Example";
    let f = both().await;
    let anna = member(&f).await;
    let club = add_book(&f, &anna);
    contact(&f, &anna, &book(&f, &anna, "private"), SECRET, "1987-03-10");
    contact(&f, &anna, &club, SECRET, "1987-03-11");
    assert_sees(&f, &anna, &[SECRET, SECRET]);
    let theirs = entry_id(&f, &anna);
    let unknown = format!("stube:calendar:birthdays:{}", Uuid::now_v7());

    for set in ["member", "owner", "admin", "guest"] {
        let who = member(&f).await;
        // A guest who was a member before keeps their own calendar and book.
        assert_sees(&f, &who, &[]);
        if set == "guest" {
            set_role(&f, who.account, set).await;
        } else if set != "member" {
            role(&f, who.account, set).await;
        }
        assert_sees(&f, &who, &[]);
        assert_ne!(entry_id(&f, &who), theirs);
        let ask = |calendar: &str| {
            let mut query = MARCH.to_vec();
            query.push(("calendar", calendar));
            occurrences(&f, &who.callers, &query)
        };
        let refused = ask(&theirs);
        assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
        assert_eq!(shape(&refused, &theirs), shape(&ask(&unknown), &unknown));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_household_gets_no_birthday() {
    let f = both().await;
    let mut both_homes = person(&f, f.account).await;
    let shared = book(&f, &both_homes, "shared");
    contact(&f, &both_homes, &shared, "Robin", "1987-03-10");
    assert_sees(&f, &both_homes, &["Robin"]);

    f.join_other().await;
    enable(&f, f.other).await;
    both_homes.callers = (
        f.token("user", SCOPES, "/api", f.other),
        f.token("agent", SCOPES, "/mcp", f.other),
    );
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    assert_sees(&f, &both_homes, &[]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn birthday_follows_the_contact() {
    let f = both().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let [shared, private] = ["shared", "private"].map(|kind| book(&f, &anna, kind));
    let (card, tag) = contact(&f, &anna, &shared, "Robin", "1987-03-10");
    assert_sees(&f, &anna, &["Robin"]);
    assert_sees(&f, &ben, &["Robin"]);

    // Corrected.
    let change = json!({"first_name": "Robyn", "birthday": "1987-03-12"});
    let changed = contacts(&f, &anna, "PATCH", &card, &tag, &change);
    let tag = changed["revision"].as_str().unwrap();
    assert_sees(&f, &ben, &["Robyn"]);
    assert_eq!(days(&f, &ben, &MARCH)[0]["start"], "2027-03-12");

    // Moved out of sight, and only once for the one who moved it.
    let to = json!({"to": private});
    let moved = contacts(&f, &anna, "POST", &card.replace('?', "/move?"), tag, &to);
    assert_sees(&f, &ben, &[]);
    assert_sees(&f, &anna, &["Robyn"]);

    // Without a birthday, and deleted.
    let card = format!("{CARDS}/{}?book={private}", moved["href"].as_str().unwrap());
    let tag = moved["revision"].as_str().unwrap();
    let bare = contacts(&f, &anna, "PATCH", &card, tag, &json!({"birthday": null}));
    assert_sees(&f, &anna, &[]);
    let tag = bare["revision"].as_str().unwrap();
    let back = json!({"birthday": "1987-03-12"});
    let back = contacts(&f, &anna, "PATCH", &card, tag, &back);
    assert_sees(&f, &anna, &["Robyn"]);
    let tag = back["revision"].as_str().unwrap();
    contacts(&f, &anna, "DELETE", &card, tag, &Value::Null);
    assert_sees(&f, &anna, &[]);

    // A share begins and ends.
    let club = add_book(&f, &anna);
    contact(&f, &anna, &club, "Kim", "1990-03-05");
    assert_sees(&f, &ben, &[]);
    let_see(&f, &club, &ben).await;
    assert_sees(&f, &ben, &["Kim"]);
    f.admin_sql(&[
        "DELETE FROM core.authz_tuples WHERE object_type='contacts/added'
        AND relation='viewer'",
    ])
    .await;
    assert_sees(&f, &ben, &[]);

    // The book goes and comes back, for its owner.
    let_see(&f, &club, &ben).await;
    let path = format!("{BOOKS}/{}", last(&club));
    contacts(&f, &anna, "DELETE", &path, "", &Value::Null);
    assert_sees(&f, &anna, &[]);
    assert_sees(&f, &ben, &[]);
    contacts(
        &f,
        &anna,
        "POST",
        &format!("{path}/restore"),
        "",
        &json!({}),
    );
    assert_sees(&f, &anna, &["Kim"]);

    // A guest keeps only their own, and one who left gets nothing.
    contact(&f, &anna, &shared, "Lee", "--03-20");
    let own = book(&f, &ben, "private");
    contact(&f, &ben, &own, "Ben's friend", "1991-03-21");
    assert_sees(&f, &ben, &["Lee", "Ben's friend"]);
    set_role(&f, ben.account, "guest").await;
    assert_sees(&f, &ben, &["Ben's friend"]);
    f.leave_home(ben.account).await;
    people::publish(&f, "membership.removed", ben.account).await;
    let line = "/occurrences?from=2027-03-01&to=2027-04-01&time_zone=Europe/Berlin";
    for path in ["/calendars", line] {
        let refused = ben.rest(&f, "GET", path, "", &Value::Null);
        assert_eq!(refused.status, 401, "{}", refused.text);
    }
    assert_sees(&f, &anna, &["Kim", "Lee"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_scope_alone_shows_no_birthdays() {
    let f = both().await;
    let mut anna = member(&f).await;
    contact(&f, &anna, &book(&f, &anna, "shared"), "Robin", "1987-03-23");
    let household = calendars(&f, &anna)[0]["id"].clone();
    anna.create(&f, household.as_str().unwrap(), "Practice");
    let theirs = entry_id(&f, &anna);
    assert_eq!(titles(&days(&f, &anna, &MARCH)), ["Robin", "Practice"]);

    anna.callers = scoped(&f, anna.account, "core:read calendar:read");
    assert_eq!(entry(&f, &anna), None);
    assert_eq!(titles(&days(&f, &anna, &MARCH)), ["Practice"]);
    let mut query = MARCH.to_vec();
    query.push(("calendar", &theirs));
    let refused = occurrences(&f, &anna.callers, &query);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));

    anna.callers = scoped(&f, anna.account, "core:read contacts:read");
    for path in [
        "/calendars",
        "/occurrences?from=2027-03-01&to=2027-04-01&time_zone=UTC",
    ] {
        let refused = anna.rest(&f, "GET", path, "", &Value::Null);
        assert_eq!((refused.status, refused.problem()), (403, FORBIDDEN));
    }
    f.stop().await;
}

/// The number of rows with one of these texts, for each table outside Contacts and search.
async fn traces(f: &Fixture, texts: &[&str]) -> Vec<(String, i64)> {
    let pool = f.admin_pool().await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I',table_schema,table_name) FROM information_schema.tables
         WHERE table_type='BASE TABLE' AND (table_schema='core' OR table_schema LIKE 'm\\_%')
           AND table_schema<>'m_contacts' AND table_name NOT LIKE 'search%' ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(tables.contains(&"m_calendar.birthdays".to_owned()));
    let texts: Vec<_> = texts.iter().map(|text| format!("%{text}%")).collect();
    let mut found = Vec::new();
    for table in tables {
        let query = format!("SELECT count(*) FROM {table} AS t WHERE t::text ILIKE ANY($1)");
        let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(&texts)
            .fetch_one(&pool)
            .await
            .unwrap();
        if rows > 0 {
            found.push((table, rows));
        }
    }
    pool.close().await;
    found
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn birthdays_leave_no_trace() {
    const TEXTS: [&str; 3] = ["quillfeather", "1953-03-17", "2027-03-17"];
    let log = Log::start();
    let f = both().await;
    let anna = member(&f).await;
    let private = book(&f, &anna, "private");
    contact(&f, &anna, &private, "Quillfeather", "1953-03-17");
    let before = traces(&f, &TEXTS).await;
    assert_sees(&f, &anna, &["Quillfeather"]);
    let one = entry_id(&f, &anna);
    let mut query = MARCH.to_vec();
    query.push(("calendar", &one));
    assert_eq!(titles(&days(&f, &anna, &query)), ["Quillfeather"]);
    let after = traces(&f, &TEXTS).await;
    assert_eq!(after, before);
    assert!(!after.iter().any(|(table, _)| table.starts_with("m_")));
    f.stop().await;
    log.holds_none_of(&TEXTS);
}

/// Everything that takes a calendar or an event, except asking for its days.
fn writes(f: &Fixture, who: &Person, calendar: &str, own: &(String, String)) -> Vec<Reply> {
    let id = last(calendar);
    let path = format!("/calendars/{id}");
    let saved = json!({"ical": FILE, "calendar": calendar});
    let to = json!({"calendar": calendar});
    let mut answers = Vec::new();
    for (method, path, tag, body) in [
        ("PATCH", path.clone(), "", json!({"name": "Mine"})),
        ("DELETE", path.clone(), "", Value::Null),
        ("POST", format!("{path}/restore"), "", json!({})),
        ("POST", format!("{path}/take-over"), "", json!({})),
        ("GET", format!("{path}/export"), "", Value::Null),
        ("POST", "/events".into(), "", event(calendar, "Mine")),
        ("PUT", format!("/events/{}", Uuid::now_v7()), "", saved),
        (
            "POST",
            format!("/events/{}/move", own.0),
            &own.1,
            to.clone(),
        ),
    ] {
        answers.push(who.rest(f, method, &path, tag, &body));
    }
    let file = [("Content-Type", "text/calendar".to_owned())];
    let import = format!("{API}{path}/import");
    answers.push(f.rest_with_headers(&who.callers.0, "POST", &import, &file, Some(FILE)));
    let event_id = format!("stube:calendar:event:{}", own.0);
    for (name, input) in [
        (
            "update_calendar",
            json!({"calendar": calendar, "name": "Mine"}),
        ),
        ("delete_calendar", to.clone()),
        ("restore_calendar", to.clone()),
        ("take_over_calendar", to.clone()),
        ("create_event", event(calendar, "Mine")),
        (
            "import_events",
            json!({"calendar": calendar, "ical": FILE, "dry_run": false}),
        ),
        (
            "move_event",
            json!({"calendar": calendar, "id": event_id, "if_match": own.1}),
        ),
    ] {
        answers.push(who.confirmed(f, name, &input));
    }
    let share = json!({"object": calendar, "role": "viewer",
                       "subject": format!("stube:core:account:{}", who.account.uuid())});
    answers.push(f.rest(&who.callers.0, "POST", "/api/v1/shares", Some(share)));
    let folder = format!("/dav/calendar/{id}/");
    let file = format!("{folder}pickup.ics");
    for (method, path, body) in [
        ("PROPFIND", &folder, ""),
        ("REPORT", &folder, ""),
        ("PUT", &file, FILE),
        ("DELETE", &file, ""),
    ] {
        answers.push(who.phone.send(method, path, &[("Depth", "1")], body));
    }
    answers
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_write_reaches_the_birthdays() {
    let f = both().await;
    let anna = member(&f).await;
    contact(&f, &anna, &book(&f, &anna, "shared"), "Robin", "1987-03-10");
    let household = calendars(&f, &anna)[0]["id"].as_str().unwrap().to_owned();
    let own = anna.create(&f, &household, "Practice");
    let before = (calendars(&f, &anna), days(&f, &anna, &MARCH));
    let (one, unknown) = (
        entry_id(&f, &anna),
        format!("stube:calendar:birthdays:{}", Uuid::now_v7()),
    );
    let without_state = |reply: &Reply, id: &str| {
        let (status, text, headers) = shape(reply, id);
        (status, text.replace(last(id), "UUID"), headers)
    };
    let taken = writes(&f, &anna, &one, &own);
    let free = writes(&f, &anna, &unknown, &own);
    for (n, (taken, free)) in taken.iter().zip(&free).enumerate() {
        assert_eq!(
            without_state(taken, &one),
            without_state(free, &unknown),
            "{n}"
        );
        let refused = taken.status >= 400
            || taken.body["result"]["isError"] == true
            || taken.body["error"].is_object();
        assert!(refused, "{n}: {} {}", taken.status, taken.text);
        if taken.status == 200 {
            assert!(taken.text.contains("not-found"), "{n}: {}", taken.text);
        }
    }

    // The ID of the contact is no event.
    let birthday = &before.1[0];
    let (id, tag) = (
        birthday["id"].as_str().unwrap(),
        birthday["etag"].as_str().unwrap(),
    );
    let path = format!("/events/{}", last(id));
    for (method, body) in [
        ("GET", Value::Null),
        ("PATCH", json!({"title": "Mine"})),
        ("DELETE", Value::Null),
    ] {
        let refused = anna.rest(&f, method, &path, tag, &body);
        let other = format!("/events/{}", Uuid::now_v7());
        let none = anna.rest(&f, method, &other, tag, &body);
        assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
        assert_eq!(shape(&refused, last(id)), shape(&none, last(&other)));
    }
    for (name, mut input) in [
        ("update_event", json!({"title": "Mine"})),
        ("delete_event", json!({})),
        ("move_event", json!({"calendar": household})),
    ] {
        input["id"] = id.into();
        input["if_match"] = tag.into();
        let refused = anna.confirmed(&f, name, &input);
        let error = refused.body["result"]["isError"] == true || refused.body["error"].is_object();
        assert!(error, "{name}: {}", refused.text);
    }

    // A phone finds none of it, and nothing changed.
    let home = anna
        .phone
        .send("PROPFIND", "/dav/calendar/", &[("Depth", "1")], "");
    assert_eq!(home.status, 207);
    assert!(!home.text.contains("irthday") && !home.text.contains(last(&one)));
    assert_eq!((calendars(&f, &anna), days(&f, &anna, &MARCH)), before);
    let events = "SELECT count(*) FROM m_calendar.events";
    assert_eq!(count(&f, events).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn birthdays_parity() {
    let f = both().await;
    let anna = member(&f).await;
    let [shared, private] = ["shared", "private"].map(|kind| book(&f, &anna, kind));
    let (_, tag) = contact(&f, &anna, &shared, "Robin", "1987-04-12");
    contact(&f, &anna, &private, "Kim", "2000-02-29");
    contact(&f, &anna, &private, "Lee", "--04-20");
    let household = calendars(&f, &anna)[0]["id"].as_str().unwrap().to_owned();
    anna.create(&f, &household, "Practice");

    let one = entry(&f, &anna).unwrap();
    let id = one["id"].as_str().unwrap();
    let wanted = json!({
        "id": id, "kind": "private", "name": "Birthdays", "colour": "pink", "hidden": false,
        "events": 3, "can_change": false, "seen_by": "you", "birthdays": true,
    });
    assert_eq!(one, wanted);
    assert_eq!(calendars(&f, &anna).last(), Some(&one));
    let deleted = anna.rest(&f, "GET", "/calendars?deleted=true", "", &Value::Null);
    assert_eq!(deleted.body["items"], json!([]), "{}", deleted.text);

    let april = days(&f, &anna, &between("2027-04-01", "2027-05-01"));
    assert_eq!(titles(&april), ["Robin", "Lee"]);
    let robin = json!({
        "id": april[0]["id"], "calendar": id, "etag": format!("\"{tag}\""), "title": "Robin",
        "place": null, "start": "2027-04-12", "end": "2027-04-13", "all_day": true,
        "repeats": true, "first": false, "changed": false, "recurrence_id": "2027-04-12",
        "too_often": false, "birthday": {"age": 40},
    });
    assert_eq!(april[0], robin);
    let contact = april[0]["id"].as_str().unwrap();
    assert!(contact.starts_with("stube:contacts:card:"), "{contact}");
    assert_eq!(april[1]["birthday"], json!({"age": null}));

    // Not before the day of birth, on which nobody has an age.
    let names = |from, to| {
        let items = days(&f, &anna, &between(from, to));
        let named = items.iter().map(|item| {
            let age = item["birthday"]["age"].as_i64();
            (item["title"].as_str().unwrap().to_owned(), age)
        });
        named.collect::<Vec<_>>()
    };
    assert_eq!(names("1986-04-01", "1986-04-15"), []);
    assert_eq!(names("1987-04-01", "1987-04-15"), [("Robin".into(), None)]);
    for (from, to, day, age) in [
        ("2027-02-01", "2027-03-02", "2027-02-28", 27),
        ("2028-02-01", "2028-03-02", "2028-02-29", 28),
    ] {
        let items = days(&f, &anna, &between(from, to));
        assert_eq!(titles(&items), ["Kim"]);
        assert_eq!(
            (&items[0]["start"], &items[0]["birthday"]["age"]),
            (&json!(day), &json!(age))
        );
    }
    for zone in ["Pacific/Kiritimati", "Pacific/Honolulu"] {
        for (from, to, wanted) in [
            ("2027-04-12", "2027-04-13", &["Robin"][..]),
            ("2027-04-11", "2027-04-12", &[]),
            ("2027-04-13", "2027-04-14", &[]),
        ] {
            let query = [("from", from), ("to", to), ("time_zone", zone)];
            assert_eq!(titles(&days(&f, &anna, &query)), wanted, "{zone} {from}");
        }
    }

    // Alone, and beside a named calendar.
    let mut query = between("2027-03-01", "2027-05-01").to_vec();
    query.push(("calendar", id));
    assert_eq!(titles(&days(&f, &anna, &query)), ["Robin", "Lee"]);
    query[3].1 = &household;
    assert_eq!(titles(&days(&f, &anna, &query)), ["Practice"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn birthdays_come_between_events_and_pages() {
    let f = both().await;
    let anna = member(&f).await;
    let shared = book(&f, &anna, "shared");
    for (name, day) in [
        ("After", "--03-24"),
        ("Same day", "--03-23"),
        ("Before", "--03-22"),
    ] {
        contact(&f, &anna, &shared, name, day);
    }
    let household = calendars(&f, &anna)[0]["id"].as_str().unwrap().to_owned();
    anna.create(&f, &household, "Practice");
    let all = ["Before", "Same day", "Practice", "After"];
    assert_eq!(titles(&days(&f, &anna, &MARCH)), all);
    for limit in ["1", "2", "3"] {
        let mut found = Vec::new();
        let mut cursor = Value::Null;
        for _ in 0..4 {
            let mut query = MARCH.to_vec();
            query.push(("limit", limit));
            if let Some(cursor) = cursor.as_str() {
                query.push(("cursor", cursor));
            }
            let page = occurrences(&f, &anna.callers, &query);
            let items = page.body["items"].as_array().unwrap();
            found.extend(titles(items).into_iter().map(str::to_owned));
            cursor = page.body["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        assert_eq!(found, all, "{limit}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_works_without_contacts() {
    let f = both().await;
    let anna = member(&f).await;
    contact(&f, &anna, &book(&f, &anna, "shared"), "Robin", "1987-03-10");
    let household = calendars(&f, &anna)[0]["id"].as_str().unwrap().to_owned();
    anna.create(&f, &household, "Practice");
    let one = entry(&f, &anna);
    let id = one.as_ref().unwrap()["id"].as_str().unwrap().to_owned();
    assert_eq!(titles(&days(&f, &anna, &MARCH)), ["Robin", "Practice"]);

    switch_contacts(&f, &anna, false).await;
    assert_eq!(calendars(&f, &anna).len(), 2);
    assert_eq!(titles(&days(&f, &anna, &MARCH)), ["Practice"]);
    let mut query = MARCH.to_vec();
    query.push(("calendar", &id));
    let gone = occurrences(&f, &anna.callers, &query);
    assert_eq!((gone.status, gone.problem()), (404, NOT_FOUND));

    switch_contacts(&f, &anna, true).await;
    assert_eq!(entry(&f, &anna), one);
    assert_eq!(titles(&days(&f, &anna, &MARCH)), ["Robin", "Practice"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failing_contacts_leave_the_events() {
    let f = both().await;
    let anna = member(&f).await;
    contact(&f, &anna, &book(&f, &anna, "shared"), "Robin", "1987-03-10");
    let household = calendars(&f, &anna)[0]["id"].as_str().unwrap().to_owned();
    anna.create(&f, &household, "Practice");
    f.admin_sql(&["ALTER TABLE m_contacts.cards RENAME COLUMN birthday TO broken"])
        .await;
    let shown = occurrences(&f, &anna.callers, &MARCH);
    assert_eq!(
        (shown.status, &shown.body["incomplete"]),
        (200, &json!(true))
    );
    assert_eq!(
        titles(shown.body["items"].as_array().unwrap()),
        ["Practice"]
    );
    assert_eq!(calendars(&f, &anna).len(), 3);
    f.stop().await;
}

/// An assistant can hold on to the output schemas from before the birthdays. The file has them
/// as `tools/list` gave them then: do not renew it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connected_assistant_accepts_birthdays() {
    let held: Value =
        serde_json::from_str(include_str!("data/calendar_before_birthdays.json")).unwrap();
    let f = both().await;
    let anna = member(&f).await;
    contact(&f, &anna, &book(&f, &anna, "shared"), "Robin", "1987-03-10");
    let query = json!({"from": "2027-03-01", "to": "2027-04-01", "time_zone": "Europe/Berlin"});
    let list = anna.tool(&f, "list_calendars", &json!({}));
    let days = anna.tool(&f, "list_occurrences", &query);
    let one = entry(&f, &anna).unwrap();
    let choice = json!({"calendar": one["id"], "colour": "red"});
    let shown = anna.tool(&f, "set_display", &choice);
    assert_eq!(days.structured()["items"][0]["title"], "Robin");
    let mut new_kind = one.clone();
    new_kind["kind"] = "birthdays".into();
    for (tool, answer, accepted) in [
        ("calendar_list_calendars", list.structured(), true),
        ("calendar_list_occurrences", days.structured(), true),
        ("calendar_set_display", shown.structured(), true),
        ("calendar_set_display", &new_kind, false),
        (
            "calendar_list_calendars",
            &json!({"items": [new_kind]}),
            false,
        ),
    ] {
        assert!(held[tool].is_object(), "{tool}");
        assert_eq!(
            jsonschema::is_valid(&held[tool], answer),
            accepted,
            "{tool}"
        );
    }
    f.stop().await;
}

fn display(f: &Fixture, who: &Person, calendar: &str, choice: &Value) -> Reply {
    let path = format!("/calendars/{}/display", last(calendar));
    who.rest(f, "PATCH", &path, "", choice)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn somebody_elses_entry_is_not_found() {
    let f = both().await;
    let (anna, mut ben) = (member(&f).await, member(&f).await);
    let theirs = entry_id(&f, &anna);
    let unknown = format!("stube:calendar:birthdays:{}", Uuid::now_v7());
    let mine = entry_id(&f, &ben);
    let choice = json!({"hidden": true, "colour": "green"});
    let refused = |ben: &Person, calendar: &str| {
        let rest = display(&f, ben, calendar, &choice);
        assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND));
        let mut input = choice.clone();
        input["calendar"] = calendar.into();
        let tool = ben.tool(&f, "set_display", &input);
        assert!(tool.text.contains(NOT_FOUND), "{}", tool.text);
        shape(&rest, last(calendar))
    };
    assert_eq!(refused(&ben, &theirs), refused(&ben, &unknown));
    // Their own, for an app that may not read contacts.
    let all = std::mem::replace(
        &mut ben.callers,
        scoped(&f, ben.account, "core:read calendar:read calendar:write"),
    );
    refused(&ben, &mine);
    ben.callers = all;
    for who in [&anna, &ben] {
        let entry = entry(&f, who).unwrap();
        assert_eq!(
            (&entry["hidden"], &entry["colour"]),
            (&json!(false), &json!("pink"))
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn display_parity_for_birthdays() {
    let f = both().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    contact(&f, &anna, &book(&f, &anna, "shared"), "Robin", "1987-03-10");
    let household = calendars(&f, &anna)[0]["id"].as_str().unwrap().to_owned();
    anna.create(&f, &household, "Practice");
    let one = entry_id(&f, &anna);
    let bens = entry(&f, &ben);
    for (choice, hidden, colour) in [
        (json!({"hidden": true}), true, "pink"),
        (json!({"colour": "green"}), true, "green"),
        (json!({"hidden": false}), false, "green"),
        (json!({"colour": null}), false, "pink"),
        (json!({"hidden": true, "colour": "red"}), true, "red"),
    ] {
        let rest = display(&f, &anna, &one, &choice);
        assert_eq!(rest.status, 200, "{}", rest.text);
        assert_eq!(
            (&rest.body["hidden"], &rest.body["colour"]),
            (&json!(hidden), &json!(colour))
        );
        let own = (colour != "pink").then(|| json!("pink"));
        assert_eq!(rest.body.get("calendar_colour"), own.as_ref(), "{choice}");
        assert_eq!(rest.body["events"], 1);
        let mut input = choice.clone();
        input["calendar"] = one.as_str().into();
        let tool = anna.tool(&f, "set_display", &input);
        assert_eq!(tool.structured(), &rest.body, "{}", tool.text);
        assert_eq!(entry(&f, &anna).as_ref(), Some(&rest.body));
    }
    let wrong = display(&f, &anna, &one, &json!({}));
    assert_eq!(wrong.status, 400, "{}", wrong.text);

    // Hidden: gone with `shown`, there without.
    let mut query = MARCH.to_vec();
    assert_eq!(titles(&days(&f, &anna, &query)), ["Robin", "Practice"]);
    query.push(("shown", "true"));
    assert_eq!(titles(&days(&f, &anna, &query)), ["Practice"]);
    assert_eq!(titles(&days(&f, &ben, &query)), ["Robin", "Practice"]);
    query.push(("calendar", &one));
    assert_eq!(days(&f, &anna, &query).len(), 0);
    assert_eq!(entry(&f, &ben), bens);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_colour_answers_once() {
    let f = both().await;
    let anna = member(&f).await;
    let one = entry_id(&f, &anna);
    let path = format!("{API}/calendars/{}/display", last(&one));
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    let green = json!({"colour": "green"}).to_string();
    let send = |token: &str| f.rest_with_headers(token, "PATCH", &path, &headers, Some(&green));
    let first = send(&anna.callers.0);
    assert_eq!(
        (first.status, &first.body["colour"]),
        (200, &json!("green"))
    );
    let input = json!({"calendar": one, "colour": "red", "idempotency_key": Uuid::now_v7()});
    let tool = || f.mcp_call(&anna.callers.1, "calendar_set_display", &input);
    let red = tool();
    assert_eq!(red.structured()["colour"], "red");

    // The answer of then, and the colour of now.
    display(&f, &anna, &one, &json!({"colour": "blue"}));
    let again = send(&anna.callers.0);
    assert!(again.idempotency_replayed());
    assert_eq!((again.status, &again.body), (200, &first.body));
    assert_eq!(tool().structured(), red.structured());
    assert_eq!(entry(&f, &anna).unwrap()["colour"], "blue");

    // Without Contacts, the earlier answer is not given either.
    switch_contacts(&f, &anna, false).await;
    assert_eq!(send(&anna.callers.0).status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_calendar_takes_another_colour_than_birthdays() {
    let f = both().await;
    let anna = member(&f).await;
    let add = |n: usize| {
        let made = anna.rest(
            &f,
            "POST",
            "/calendars",
            "",
            &json!({"name": format!("Club {n}")}),
        );
        assert_eq!(made.status, 201, "{}", made.text);
        made.body["colour"].as_str().unwrap().to_owned()
    };
    let one = entry_id(&f, &anna);
    let first = add(1);
    display(&f, &anna, &one, &json!({"colour": "grey"}));
    let mut colours = vec![first];
    colours.extend((2..5).map(add));
    colours.sort();
    assert!(!colours.contains(&"grey".to_owned()), "{colours:?}");
    colours.dedup();
    assert_eq!(colours.len(), 4);
    f.stop().await;
}
