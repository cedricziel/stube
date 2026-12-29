//! What nobody but its owner learns about a private calendar.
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
#[path = "common/phone.rs"]
mod phone;

use household::{MARCH, callers, demote, enable, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use phone::Phone;
use serde_json::{Value, json};
use std::sync::Arc;
use stube_identity::{clock::SystemClock, tokens::app_passwords::AppPasswords};
use stube_sdk::{AccountId, GlobalId, db::sqlx, events::NewEvent};
use uuid::Uuid;

const API: &str = "/api/calendar/v1";
const COLLECTION: &str = "/dav/calendar/household/";
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const SECRET: &str = "Clinic appointment";

/// One person with a session, an assistant and a phone.
struct Person {
    account: AccountId,
    callers: (String, String),
    phone: Phone,
}

impl Person {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        let callers = if account == f.account {
            callers(f)
        } else {
            f.approve_account(account).await;
            let scopes = "core:read calendar:read calendar:write";
            let token = |kind, path| f.token_for(account, kind, scopes, path);
            (token("user", "/api"), token("agent", "/mcp"))
        };
        Self {
            account,
            callers,
            phone: Phone::new(f, account).await,
        }
    }

    fn rest(&self, f: &Fixture, method: &str, path: &str, tag: &str, body: &Value) -> Reply {
        let mut headers = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ];
        if !tag.is_empty() {
            headers.push(("If-Match", tag.to_owned()));
        }
        let body = matches!(method, "POST" | "PUT" | "PATCH").then(|| body.to_string());
        let path = format!("{API}{path}");
        f.rest_with_headers(&self.callers.0, method, &path, &headers, body.as_deref())
    }

    fn tool(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let mut input = input.clone();
        if !name.starts_with("list") && !name.starts_with("get") {
            input["idempotency_key"] = Uuid::now_v7().to_string().into();
        }
        f.mcp_call(&self.callers.1, &format!("calendar_{name}"), &input)
    }

    /// The shared calendar and the person's own.
    fn calendars(&self, f: &Fixture) -> [String; 2] {
        let listed = self.rest(f, "GET", "/calendars", "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let tool = self.tool(f, "list_calendars", &json!({}));
        assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        assert_eq!(listed.body["items"].as_array().unwrap().len(), 2);
        ["shared", "private"].map(|kind| {
            let items = listed.body["items"].as_array().unwrap();
            let found = items.iter().find(|item| item["kind"] == kind).unwrap();
            found["id"].as_str().unwrap().to_owned()
        })
    }

    fn create(&self, f: &Fixture, calendar: &str, title: &str) -> (String, String) {
        let made = self.rest(f, "POST", "/events", "", &event(calendar, title));
        assert_eq!(made.status, 201, "{}", made.text);
        let id = made.body["id"].as_str().unwrap().rsplit(':').next();
        (id.unwrap().to_owned(), made.headers["etag"].clone())
    }

    fn text(&self, f: &Fixture, id: &str) -> Reply {
        self.rest(f, "GET", &format!("/events/{id}"), "", &Value::Null)
    }
}

fn event(calendar: &str, title: &str) -> Value {
    let at = |time: &str| json!({"date_time": format!("2027-03-23T{time}:00"), "time_zone": "Europe/Berlin"});
    json!({"calendar": calendar, "title": title, "start": at("10:00"), "end": at("11:00"),
           "repeat": null, "location": null, "notes": null})
}

/// An owner or admin of the household who also runs the server.
async fn role(f: &Fixture, account: AccountId, role: &str) {
    set_role(f, account, role).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin=true WHERE id=$1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An answer without what differs between two requests of the same kind. Any other ID stays,
/// so that one which leaks shows.
fn shape(reply: &Reply, id: &str) -> (u16, String, Vec<String>) {
    let mut names: Vec<_> = reply.headers.keys().cloned().collect();
    names.sort();
    let mut body = reply.body.clone();
    if let Some(body) = body.as_object_mut() {
        body.remove("request_id");
        body.remove("instance");
    }
    let text = if body.is_null() {
        reply.text.clone()
    } else {
        body.to_string()
    };
    (reply.status, text.replace(id, "ID"), names)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_and_admin_find_no_private_event() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let admin = Person::new(&f, f.new_member().await).await;
    role(&f, owner.account, "owner").await;
    role(&f, admin.account, "admin").await;
    let [shared, private] = anna.calendars(&f);
    let before: Vec<_> = [&owner, &admin]
        .map(|who| occurrences(&f, &who.callers, &MARCH).body)
        .into();
    let (id, tag) = anna.create(&f, &private, SECRET);
    assert_eq!(anna.text(&f, &id).body["event"]["title"], SECRET);
    let found = occurrences(&f, &anna.callers, &MARCH);
    assert_eq!(found.body["items"][0]["calendar"], private);

    for (who, before) in [&owner, &admin].into_iter().zip(before) {
        let [same, own] = who.calendars(&f);
        assert_eq!(same, shared);
        assert_ne!(own, private);
        assert_eq!(occurrences(&f, &who.callers, &MARCH).body, before);
        let listed = who.rest(&f, "GET", "/events", "", &Value::Null);
        assert_eq!(listed.body, json!({"ids": []}));
        assert_eq!(
            who.tool(&f, "list_events", &json!({})).structured(),
            &listed.body
        );
        // The ID of the calendar is in the audit, so its owner and admins can name it.
        let mut query = MARCH.to_vec();
        query.push(("calendar", &private));
        assert_eq!(occurrences(&f, &who.callers, &query).status, 404);
        assert_same(&f, who, &id, &tag, &private);
        let name = format!("{COLLECTION}{id}.ics");
        for (method, path) in [("PROPFIND", COLLECTION), ("REPORT", COLLECTION)] {
            let body = if method == "REPORT" { QUERY } else { "" };
            let answer = who.phone.send(method, path, &[("Depth", "1")], body);
            assert_eq!(answer.status, 207);
            assert!(!answer.text.contains(&id), "{}", answer.text);
        }
        assert_eq!(who.phone.send("GET", &name, &[], "").status, 404);
        let gone = who.phone.send("DELETE", &name, &[("If-Match", &tag)], "");
        assert_eq!(gone.status, 404);
    }
    assert_eq!(anna.text(&f, &id).headers.get("etag"), None);
    assert_eq!(anna.text(&f, &id).body["etag"], tag);
    f.stop().await;
}

const QUERY: &str = r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/></D:prop><C:filter><C:comp-filter name="VCALENDAR"/></C:filter></C:calendar-query>"#;

/// Every way to name an event or a calendar answers as for an ID that never existed.
fn assert_same(f: &Fixture, who: &Person, id: &str, tag: &str, calendar: &str) {
    let nothing = Uuid::now_v7().to_string();
    let nowhere = format!("stube:calendar:calendar:{nothing}");
    let title = json!({"title": "Mine"});
    for (method, status) in [("GET", 404), ("PATCH", 404), ("DELETE", 404), ("PUT", 412)] {
        let body = if method == "PUT" {
            json!({"ical": PICKUP})
        } else {
            title.clone()
        };
        let ask = |id: &str| who.rest(f, method, &format!("/events/{id}"), tag, &body);
        let answer = ask(id);
        assert_eq!(answer.status, status, "{method} {}", answer.text);
        assert_eq!(shape(&answer, id), shape(&ask(&nothing), &nothing));
        assert!(!answer.text.contains(SECRET));
    }
    for (name, input) in [
        ("get_event", json!({})),
        ("update_event", json!({"if_match": tag, "title": "Mine"})),
        ("delete_event", json!({"if_match": tag})),
        ("put_event", json!({"if_match": tag, "ical": PICKUP})),
    ] {
        let ask = |id: &str| {
            let mut input = input.clone();
            input["id"] = format!("stube:calendar:event:{id}").into();
            who.tool(f, name, &input)
        };
        let answer = ask(id);
        assert_eq!(
            shape(&answer, id),
            shape(&ask(&nothing), &nothing),
            "{name}"
        );
        assert!(!answer.text.contains(SECRET), "{name}");
    }
    let ask = |calendar: &str| who.rest(f, "POST", "/events", "", &event(calendar, "Mine"));
    let answer = ask(calendar);
    assert_eq!(answer.status, 404);
    let of = |calendar: &str| calendar.rsplit(':').next().unwrap().to_owned();
    assert_eq!(
        shape(&answer, &of(calendar)),
        shape(&ask(&nowhere), &nothing)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_taken_id_is_not_found_and_nothing_is_replaced() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.account).await;
    let [_, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    let input = json!({"ical": PICKUP, "calendar": bert.calendars(&f)[0]});
    let refused = bert.rest(&f, "PUT", &format!("/events/{id}"), "", &input);
    assert_eq!(refused.status, 404, "{}", refused.text);
    let absent = bert.text(&f, &Uuid::now_v7().to_string());
    assert_eq!(shape(&refused, &id).1, shape(&absent, &id).1);
    assert!(!refused.headers.contains_key("etag"));
    let mut input = input;
    input["id"] = format!("stube:calendar:event:{id}").into();
    let tool = bert.tool(&f, "put_event", &input);
    assert!(tool.text.contains("not-found"), "{}", tool.text);
    assert_eq!(anna.text(&f, &id).body["etag"], tag);
    let listed = bert.rest(&f, "GET", "/events", "", &Value::Null);
    assert_eq!(listed.body, json!({"ids": []}));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_uid_is_free_in_a_private_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.account).await;
    let [shared, private] = anna.calendars(&f);
    let (id, _) = anna.create(&f, &private, SECRET);
    let ical = anna.text(&f, &id).body["ical"].as_str().unwrap().to_owned();
    // The same event, under the name that Anna's has in her calendar.
    let name = format!("{COLLECTION}{id}.ics");
    let headers = [("Content-Type", "text/calendar"), ("If-None-Match", "*")];
    let saved = bert.phone.send("PUT", &name, &headers, &ical);
    assert_eq!(saved.status, 201, "{}", saved.text);
    let days = occurrences(&f, &anna.callers, &MARCH);
    let mut places: Vec<_> = days.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|day| day["calendar"].as_str().unwrap())
        .collect();
    places.sort_unstable();
    let mut both = [shared.as_str(), private.as_str()];
    both.sort_unstable();
    assert_eq!(places, both);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_household_and_a_guest_reach_no_private_event() {
    let f = enabled().await;
    enable(&f, f.other).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [_, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    f.join_other().await;
    let scopes = "core:read calendar:read calendar:write";
    let away = f.token("user", scopes, "/api", f.other);
    let path = format!("{API}/events/{id}");
    assert_eq!(f.rest(&away, "GET", &path, None).status, 404);
    let guest = Person::new(&f, f.account).await;
    demote(&f, f.account).await;
    for (method, path) in [
        ("GET", format!("/events/{id}")),
        ("DELETE", format!("/events/{id}")),
        ("GET", "/events".into()),
        ("GET", "/calendars".into()),
    ] {
        let denied = guest.rest(&f, method, &path, &tag, &Value::Null);
        assert_eq!(denied.status, 403, "{}", denied.text);
        assert!(!denied.text.contains(&id));
    }
    f.stop().await;
}

/// One number from the whole database.
async fn count(f: &Fixture, query: &'static str) -> i64 {
    let pool = f.admin_pool().await;
    let found = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
    pool.close().await;
    found
}

const CALENDARS: &str = "SELECT count(*) FROM m_calendar.calendars";

fn audit(f: &Fixture, owner: AccountId) -> Vec<Value> {
    let token = f.token_for(owner, "user", "core:read core:admin", "/api");
    let page = f.rest(&token, "GET", "/api/v1/authz/audit?limit=200", None);
    assert_eq!(page.status, 200, "{}", page.text);
    page.body["items"].as_array().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_first_requests_make_one_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.account).await;
    let seen: Vec<_> = std::thread::scope(|threads| {
        let ask = [&anna, &bert, &anna, &bert].map(|who| threads.spawn(|| who.calendars(&f)));
        ask.map(|one| one.join().unwrap()).into()
    });
    assert_eq!(seen[0], seen[2]);
    assert_eq!(seen[1], seen[3]);
    assert_eq!(seen[0][0], seen[1][0]);
    assert_ne!(seen[0][1], seen[1][1]);
    assert_eq!(count(&f, CALENDARS).await, 3);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_open_makes_calendars_for_every_member_at_once() {
    let f = enabled().await;
    let (anna, guest) = (f.new_member().await, f.new_member().await);
    demote(&f, guest).await;
    role(&f, f.account, "owner").await;
    Person::new(&f, f.account).await.calendars(&f);
    let made: Vec<_> = audit(&f, f.account)
        .into_iter()
        .filter(|entry| entry["object"].as_str().unwrap().contains(":calendar:"))
        .collect();
    assert_eq!(made.len(), 3, "{made:?}");
    assert!(
        made.iter()
            .all(|e| e["occurred_at"] == made[0]["occurred_at"])
    );
    let text = json!(made).to_string();
    assert!(text.contains(&anna.to_string()));
    assert!(!text.contains(&guest.to_string()));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn audit_is_unchanged_when_a_member_starts_using_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    role(&f, f.account, "owner").await;
    Person::new(&f, f.account).await.calendars(&f);
    let before = audit(&f, f.account);
    let [_, private] = anna.calendars(&f);
    let (id, _) = anna.create(&f, &private, SECRET);
    assert_eq!(anna.text(&f, &id).status, 200);
    assert_eq!(audit(&f, f.account), before);
    f.stop().await;
}

async fn publish(f: &Fixture, type_: &str, account: AccountId) {
    let subject = GlobalId::from_parts("core", "account", account.uuid()).unwrap();
    let data = json!({"account": subject.to_string()}).to_string();
    let mut tx = f.db().instance_tx().await.unwrap();
    let event = NewEvent::new(format!("dev.stube.core.{type_}"), subject, data);
    stube_jobs::events::publish_instance(&mut tx, f.home, event)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Waits until the query answers with the number.
async fn reaches(f: &Fixture, query: &'static str, wanted: i64) {
    for _ in 0..200 {
        if count(f, query).await == wanted {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(count(f, query).await, wanted, "{query}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn someone_who_joins_later_gets_a_calendar_before_they_open_it() {
    let f = enabled().await;
    Person::new(&f, f.account).await.calendars(&f);
    let joined = f.new_member().await;
    publish(&f, "membership.created", joined).await;
    reaches(&f, CALENDARS, 3).await;
    let guest = f.new_member().await;
    demote(&f, guest).await;
    publish(&f, "membership.created", guest).await;
    set_role(&f, guest, "member").await;
    publish(&f, "membership.updated", guest).await;
    reaches(&f, CALENDARS, 4).await;
    f.stop().await;
}

async fn set_role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_write_leaves_no_event_activity_or_search_document() {
    const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
        + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
        + (SELECT count(*) FROM core.search_documents) + (SELECT count(*) FROM core.change_log)";
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let [_, private] = anna.calendars(&f);
    let before = count(&f, TRACES).await;
    let (id, tag) = anna.create(&f, &private, SECRET);
    let path = format!("/events/{id}");
    let changed = anna.rest(&f, "PATCH", &path, &tag, &json!({"title": "Clinic, moved"}));
    assert_eq!(changed.status, 200, "{}", changed.text);
    let gone = anna.rest(&f, "DELETE", &path, &changed.headers["etag"], &Value::Null);
    assert_eq!(gone.status, 204);
    assert_eq!(count(&f, TRACES).await, before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn put_creates_only_in_a_named_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.account).await;
    let [shared, private] = anna.calendars(&f);
    assert_eq!(shared, shared_id(&f));
    for through_tool in [false, true] {
        let id = Uuid::now_v7().to_string();
        let put = |who: &Person, tag: &str, calendar: Option<&str>| {
            let mut input = json!({"ical": PICKUP.replace("pickup@", &id)});
            if let Some(calendar) = calendar {
                input["calendar"] = calendar.into();
            }
            if !through_tool {
                let saved = who.rest(&f, "PUT", &format!("/events/{id}"), tag, &input);
                return (saved.status, saved.body["etag"].clone(), saved.text);
            }
            input["id"] = format!("stube:calendar:event:{id}").into();
            if !tag.is_empty() {
                input["if_match"] = tag.into();
            }
            let saved = who.tool(&f, "put_event", &input);
            let etag = saved.structured()["etag"].clone();
            let status = [400, 404]
                .into_iter()
                .find(|status| saved.text.contains(&format!("\"status\":{status}")));
            (status.unwrap_or(200), etag, saved.text)
        };
        let unnamed = put(&anna, "", None);
        assert_eq!(unnamed.0, 400, "{}", unnamed.2);
        assert!(unnamed.2.contains("/calendar"), "{}", unnamed.2);
        assert_eq!(put(&bert, "", Some(&private)).0, 404);
        assert_eq!(anna.text(&f, &id).status, 404);
        let made = put(&anna, "", Some(&private));
        assert_eq!(made.0, 200, "{}", made.2);
        assert_eq!(anna.text(&f, &id).body["event"]["calendar"], private);
        assert_eq!(bert.text(&f, &id).status, 404);
        // A replacement needs no name, and does not move the event.
        let tag = made.1.as_str().unwrap();
        assert_eq!(put(&anna, tag, Some(&shared)).0, 400);
        assert_eq!(put(&anna, tag, None).0, 200);
        assert_eq!(anna.text(&f, &id).body["event"]["calendar"], private);
    }
    f.stop().await;
}

async fn join(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,$3,now())",
    )
    .bind(f.home)
    .bind(account)
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    publish(f, "membership.created", account).await;
}

const LEFT: &str = "SELECT count(*) FROM m_calendar.calendars WHERE left_at IS NOT NULL";
const EVENTS: &str = "SELECT count(*) FROM m_calendar.events";

/// Anna's private and shared event, after she left.
async fn left(f: &Fixture) -> (Person, Person, [String; 2], String, String) {
    let anna = Person::new(f, f.new_member().await).await;
    let owner = Person::new(f, f.account).await;
    role(f, f.account, "owner").await;
    let calendars = anna.calendars(f);
    let (mine, _) = anna.create(f, &calendars[1], SECRET);
    let (ours, _) = anna.create(f, &calendars[0], "Bring cake");
    f.leave_home(anna.account).await;
    publish(f, "membership.removed", anna.account).await;
    reaches(f, LEFT, 1).await;
    (anna, owner, calendars, mine, ours)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removed_member_and_owner_get_nothing() {
    let f = enabled().await;
    let (anna, owner, [_, private], mine, ours) = left(&f).await;
    for path in ["/calendars".into(), format!("/events/{mine}")] {
        let denied = anna.rest(&f, "GET", &path, "", &Value::Null);
        assert!(matches!(denied.status, 401 | 403), "{}", denied.text);
        assert!(!denied.text.contains(SECRET));
    }
    let tool = anna.tool(&f, "list_calendars", &json!({}));
    assert!(!tool.text.contains(&private), "{}", tool.text);
    let phone = anna.phone.send("PROPFIND", COLLECTION, &[], "");
    assert!(matches!(phone.status, 401 | 403));
    let tag = format!("\"{}\"", Uuid::now_v7());
    assert_same(&f, &owner, &mine, &tag, &private);
    assert!(!json!(owner.calendars(&f)).to_string().contains(&private));
    assert_eq!(owner.text(&f, &ours).body["event"]["title"], "Bring cake");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_member_finds_their_events() {
    let f = enabled().await;
    let (anna, owner, [_, private], mine, _) = left(&f).await;
    // As a guest first: the private calendar is theirs in any role.
    join(&f, anna.account, "guest").await;
    reaches(&f, LEFT, 0).await;
    let read = anna.text(&f, &mine);
    assert_eq!(read.body["event"]["title"], SECRET, "{}", read.text);
    set_role(&f, anna.account, "member").await;
    publish(&f, "membership.updated", anna.account).await;
    // A repeated and late event changes nothing.
    publish(&f, "membership.removed", anna.account).await;
    assert_eq!(anna.calendars(&f)[1], private);
    assert_eq!(anna.text(&f, &mine).body["event"]["calendar"], private);
    assert_eq!(owner.text(&f, &mine).status, 404);
    assert_eq!(count(&f, CALENDARS).await, 3);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_account_leaves_no_private_event() {
    let f = enabled().await;
    let (anna, owner, _, _, ours) = left(&f).await;
    assert_eq!(count(&f, EVENTS).await, 2);
    // Also while Calendar is off: this event comes once.
    f.admin_sql(&["UPDATE core.household_modules SET enabled=false"])
        .await;
    publish(&f, "account.deleted", anna.account).await;
    reaches(&f, EVENTS, 1).await;
    assert_eq!(count(&f, CALENDARS).await, 2);
    let held = "SELECT count(*) FROM core.authz_held_tuples";
    assert_eq!(count(&f, held).await, 0);
    let kept = "SELECT count(*) FROM m_calendar.events WHERE calendar_id IS NULL";
    assert_eq!(count(&f, kept).await, 1, "{ours}");
    drop(owner);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_keeps_their_private_calendar_only() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.calendars(&f);
    let (mine, tag) = anna.create(&f, &private, SECRET);
    let (ours, theirs) = anna.create(&f, &shared, "Bring cake");
    let changed = json!({"title": "Bring two cakes"});
    let key = [
        ("If-Match", theirs.clone()),
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", "\"cakes\"".to_owned()),
    ];
    let path = format!("{API}/events/{ours}");
    let body = changed.to_string();
    let rename = || f.rest_with_headers(&anna.callers.0, "PATCH", &path, &key, Some(&body));
    assert_eq!(rename().status, 200);
    set_role(&f, anna.account, "guest").await;

    let listed = anna.rest(&f, "GET", "/calendars", "", &Value::Null);
    let only = json!({"items": [{"id": private, "kind": "private", "name": "Private",
                                 "colour": "teal", "events": 1}]});
    assert_eq!(listed.body, only);
    assert_eq!(
        anna.tool(&f, "list_calendars", &json!({})).structured(),
        &only
    );
    let days = occurrences(&f, &anna.callers, &MARCH);
    assert_eq!(days.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(days.body["items"][0]["title"], SECRET);
    let renamed = anna.rest(&f, "PATCH", &format!("/events/{mine}"), &tag, &changed);
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    anna.create(&f, &private, "Another");

    let list = anna.rest(&f, "GET", "/events", "", &Value::Null);
    assert_eq!(list.problem(), "urn:stube:problem:forbidden");
    let list = anna.tool(&f, "list_events", &json!({}));
    assert!(list.text.contains("\"status\":403"), "{}", list.text);
    assert_same(&f, &anna, &ours, &theirs, &shared);
    // Also for the answer to a request from before.
    let again = rename();
    assert_eq!(again.status, 404, "{}", again.text);
    assert!(!again.text.contains("cakes"));
    let input = json!({"ical": PICKUP, "calendar": shared});
    let saved = anna.rest(
        &f,
        "PUT",
        &format!("/events/{}", Uuid::now_v7()),
        "",
        &input,
    );
    assert_eq!(saved.status, 404);

    let home = anna
        .phone
        .send("PROPFIND", "/dav/calendar/", &[("Depth", "1")], "");
    assert_eq!(home.status, 207, "{}", home.text);
    assert!(!home.text.contains(COLLECTION));
    let name = format!("{COLLECTION}{ours}.ics");
    let headers = [("Content-Type", "text/calendar"), ("If-None-Match", "*")];
    for (method, path) in [
        ("PROPFIND", COLLECTION),
        ("REPORT", COLLECTION),
        ("GET", &name),
        ("PUT", &name),
        ("DELETE", &name),
    ] {
        let denied = anna.phone.send(method, path, &headers, PICKUP);
        assert_eq!(denied.status, 403, "{method} {}", denied.text);
        assert!(!denied.text.contains("cake"));
        assert!(!denied.headers.contains_key("etag"));
    }
    set_role(&f, anna.account, "member").await;
    publish(&f, "membership.updated", anna.account).await;
    assert_eq!(anna.calendars(&f), [shared, private]);
    assert_eq!(anna.text(&f, &mine).status, 200);
    f.stop().await;
}

const HOME: &str = "/dav/calendar/";
const PRIVATE: &str = "/dav/calendar/private/";
const ICAL: (&str, &str) = ("Content-Type", "text/calendar");
const NEW: [(&str, &str); 2] = [("If-None-Match", "*"), ICAL];
const PROPS: &str = r#"xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop>"#;

/// A phone's three ways to ask for events: by name, all, and by time.
fn reports(path: &str) -> [String; 3] {
    let query = |range: &str| {
        format!(
            r#"<C:calendar-query {PROPS}<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT">{range}</C:comp-filter></C:comp-filter></C:filter></C:calendar-query>"#
        )
    };
    [
        format!("<C:calendar-multiget {PROPS}<D:href>{path}</D:href></C:calendar-multiget>"),
        query(""),
        query(r#"<C:time-range start="20270301T000000Z" end="20270401T000000Z"/>"#),
    ]
}

/// The addresses of the calendars that a phone finds under the account's home.
fn found(phone: &Phone) -> Vec<&'static str> {
    let home = phone.send("PROPFIND", HOME, &[("Depth", "1")], "");
    assert_eq!(home.status, 207, "{}", home.text);
    [(COLLECTION, "Household"), (PRIVATE, "Private")]
        .into_iter()
        .filter(|(path, name)| {
            let listed = home.text.contains(&format!("<D:href>{path}</D:href>"));
            let named = home
                .text
                .contains(&format!("<D:displayname>{name}</D:displayname>"));
            assert_eq!(listed, named, "{}", home.text);
            listed
        })
        .map(|(path, _)| path)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_finds_both_calendars() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = &anna.phone;
    assert_eq!(found(phone), [COLLECTION, PRIVATE]);

    let source = PICKUP.replace("Practice pickup", SECRET);
    let mine = format!("{PRIVATE}pickup.ics");
    let ours = format!("{COLLECTION}pickup.ics");
    let made = phone.send("PUT", &mine, &NEW, &source);
    assert_eq!(made.status, 201, "{}", made.text);
    // The same name and UID are free in the other calendar.
    assert_eq!(phone.send("PUT", &ours, &NEW, PICKUP).status, 201);

    let [_, private] = anna.calendars(&f);
    let days = occurrences(&f, &anna.callers, &MARCH);
    let items = days.body["items"].as_array().unwrap();
    let own = items.iter().find(|item| item["title"] == SECRET).unwrap();
    assert_eq!(own["calendar"], private);

    for (collection, path, stored, other) in [
        (PRIVATE, &mine, &source, "Practice pickup"),
        (COLLECTION, &ours, &PICKUP.to_owned(), SECRET),
    ] {
        assert_eq!(phone.send("GET", path, &[], "").text, *stored);
        let listing = phone.send("PROPFIND", collection, &[("Depth", "1")], "");
        assert_eq!(listing.text.matches("pickup.ics").count(), 1);
        assert!(listing.text.contains(path), "{}", listing.text);
        for body in reports(path) {
            let report = phone.send("REPORT", collection, &[("Depth", "1")], &body);
            assert_eq!(report.status, 207, "{}", report.text);
            assert_eq!(report.text.matches("pickup.ics").count(), 1);
            assert!(report.text.contains(path), "{}", report.text);
            assert!(!report.text.contains(other), "{}", report.text);
        }
        let [named, ..] = reports(if collection == PRIVATE { &ours } else { &mine });
        assert_eq!(phone.send("REPORT", collection, &[], &named).status, 400);
        // Names the event with this UID in the same calendar.
        let twice = phone.send("PUT", &format!("{collection}twice.ics"), &NEW, stored);
        assert_eq!(twice.status, 403);
        assert!(twice.text.contains(&format!("<D:href>{path}</D:href>")));
        assert_eq!(phone.send("DELETE", collection, &[], "").status, 403);
    }
    let edit = [("If-Match", made.headers["etag"].as_str()), ICAL];
    let moved = source.replace("Clinic", "Late clinic");
    let saved = phone.send("PUT", &mine, &edit, &moved);
    assert_eq!(saved.status, 204, "{}", saved.text);
    assert_eq!(phone.send("GET", &ours, &[], "").text, PICKUP);
    let tag = [("If-Match", saved.headers["etag"].as_str())];
    assert_eq!(phone.send("DELETE", &mine, &tag, "").status, 204);
    assert_eq!(phone.send("GET", &mine, &[], "").status, 404);
    assert_eq!(phone.send("GET", &ours, &[], "").status, 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_address_shows_each_member_their_own() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let admin = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    let source = PICKUP.replace("Practice pickup", SECRET);
    let path = format!("{PRIVATE}pickup.ics");
    let made = anna.phone.send("PUT", &path, &NEW, &source);
    assert_eq!(made.status, 201);
    let tag = made.headers["etag"].as_str();
    role(&f, owner.account, "owner").await;
    role(&f, admin.account, "admin").await;
    set_role(&f, guest.account, "guest").await;

    let unknown = format!("{PRIVATE}unknown.ics");
    for other in [&owner, &admin, &guest] {
        let phone = &other.phone;
        for (method, headers, status) in [
            ("GET", vec![], 404),
            ("HEAD", vec![], 404),
            ("PROPFIND", vec![("Depth", "0")], 404),
            ("PUT", vec![("If-Match", tag), ICAL], 412),
            ("DELETE", vec![("If-Match", tag)], 404),
        ] {
            let body = if method == "PUT" { PICKUP } else { "" };
            let taken = phone.send(method, &path, &headers, body);
            let free = phone.send(method, &unknown, &headers, body);
            assert_eq!(shape(&taken, "-"), shape(&free, "-"), "{method}");
            assert_eq!(taken.status, status, "{method}");
        }
        let listing = phone.send("PROPFIND", PRIVATE, &[("Depth", "1")], "");
        assert!(!listing.text.contains(".ics"), "{}", listing.text);
        for body in reports(&path) {
            let report = phone.send("REPORT", PRIVATE, &[("Depth", "1")], &body);
            assert_eq!(report.status, 207, "{}", report.text);
            assert!(!report.text.contains("getetag"), "{}", report.text);
            assert!(!report.text.contains(SECRET), "{}", report.text);
        }
        // Nothing says that somebody else has this name and UID.
        assert_eq!(phone.send("PUT", &path, &NEW, PICKUP).status, 201);
        assert_eq!(phone.send("GET", &path, &[], "").text, PICKUP);
    }
    assert_eq!(found(&guest.phone), [PRIVATE]);
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, source);

    demote(&f, guest.account).await;
    for path in [HOME, PRIVATE, &path, &unknown, COLLECTION] {
        let denied = guest.phone.send("PROPFIND", path, &[("Depth", "1")], "");
        assert_eq!(denied.status, 403, "{}", denied.text);
        assert_eq!(denied.text, "");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoked_password_opens_neither_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let path = format!("{PRIVATE}pickup.ics");
    assert_eq!(anna.phone.send("PUT", &path, &NEW, PICKUP).status, 201);
    let passwords = AppPasswords::new(f.db().clone(), Arc::new(SystemClock));
    for password in passwords.list(anna.account).await.unwrap() {
        passwords.revoke(anna.account, password.id).await.unwrap();
    }
    for path in [HOME, COLLECTION, PRIVATE, &path] {
        let denied = anna.phone.send("PROPFIND", path, &[("Depth", "1")], "");
        assert_eq!(denied.status, 401);
        assert!(!denied.text.contains(PRIVATE));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn household_calendar_keeps_its_address() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let path = format!("{COLLECTION}pickup.ics");
    let made = phone.send("PUT", &path, &NEW, PICKUP);
    let before = phone.send("PROPFIND", COLLECTION, &[("Depth", "1")], "");
    let [_, private] = anna.calendars(&f);
    anna.create(&f, &private, SECRET);

    let after = phone.send("PROPFIND", COLLECTION, &[("Depth", "1")], "");
    assert_eq!(after.text, before.text);
    assert!(
        after
            .text
            .contains("<D:displayname>Household</D:displayname>")
    );
    assert!(after.text.contains(made.headers["etag"].trim_matches('"')));
    let tag = [("If-None-Match", made.headers["etag"].as_str())];
    assert_eq!(phone.send("GET", &path, &tag, "").status, 304);
    f.stop().await;
}

const CONFLICT: &str = "urn:stube:problem:conflict";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const STALE: &str = "urn:stube:problem:precondition-failed";
const INVALID: &str = "urn:stube:problem:validation";
const MOVE: &str = "calendar_move_event";

fn move_args(id: &str, tag: &str, calendar: &str, key: &str) -> Value {
    json!({"id": format!("stube:calendar:event:{id}"), "if_match": tag,
           "calendar": calendar, "idempotency_key": key})
}

impl Person {
    fn move_by_rest(&self, f: &Fixture, id: &str, tag: &str, calendar: &str, key: &str) -> Reply {
        let mut headers = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        if !tag.is_empty() {
            headers.push(("If-Match", tag.to_owned()));
        }
        let path = format!("{API}/events/{id}/move");
        let body = json!({"calendar": calendar}).to_string();
        f.rest_with_headers(&self.callers.0, "POST", &path, &headers, Some(&body))
    }

    /// What the assistant asks before it moves an event.
    fn asked(&self, f: &Fixture, args: &Value) -> Reply {
        f.mcp_call_as(&self.callers.1, MOVE, args, &json!({"elicitation": {}}))
    }

    /// Moves through the assistant, with an answer to its question.
    fn move_by_tool(&self, f: &Fixture, args: &Value, answer: &Value) -> Reply {
        self.answer(f, args, self.asked(f, args), answer)
    }

    fn answer(&self, f: &Fixture, args: &Value, asked: Reply, answer: &Value) -> Reply {
        let state = &asked.body["result"]["requestState"];
        if state.is_null() {
            return asked;
        }
        let params = json!({"arguments": args, "requestState": state,
                            "inputResponses": {"confirm": answer}});
        f.mcp_call_params(&self.callers.1, MOVE, params, &json!({"elicitation": {}}))
    }
}

fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

fn fresh() -> String {
    Uuid::now_v7().to_string()
}

/// The event's new ID, last part, and its revision.
fn moved(answer: &Value) -> (String, String) {
    let id = answer["id"].as_str().unwrap().rsplit(':').next().unwrap();
    (id.to_owned(), answer["etag"].as_str().unwrap().to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn move_event_parity() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    let [shared, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    let source = anna.text(&f, &id).body["ical"].clone();

    let public = anna.move_by_rest(&f, &id, &tag, &shared, "there");
    assert_eq!(public.status, 200, "{}", public.text);
    assert_eq!(public.body["calendar"], shared);
    assert_eq!(public.headers["etag"], public.body["etag"]);
    let (there, tag) = moved(&public.body);
    assert_ne!(there, id);
    let seen = ben.text(&f, &there);
    assert_eq!(seen.body["ical"], source);
    assert_eq!(seen.body["etag"], tag);

    let back = move_args(&there, &tag, &private, "back");
    let back = anna.move_by_tool(&f, &back, &yes());
    assert_eq!(back.structured()["calendar"], private, "{}", back.text);
    let (here, tag) = moved(back.structured());
    assert_eq!(anna.text(&f, &here).body["ical"], source);
    assert_eq!(ben.text(&f, &there).status, 404);

    // The other calendar holds an event with the same UID.
    let path = format!("{COLLECTION}same.ics");
    let source = source.as_str().unwrap();
    assert_eq!(anna.phone.send("PUT", &path, &NEW, source).status, 201);
    let stale = format!("\"{}\"", Uuid::now_v7());
    for (tag, target, status, problem) in [
        (&tag, &shared, 409, CONFLICT),
        (&stale, &shared, 412, STALE),
        (&tag, &private, 400, INVALID),
        (&String::new(), &shared, 400, INVALID),
    ] {
        let rest = anna.move_by_rest(&f, &here, tag, target, &fresh());
        assert_eq!((rest.status, rest.problem()), (status, problem));
        let mut args = move_args(&here, tag, target, &fresh());
        if tag.is_empty() {
            args.as_object_mut().unwrap().remove("if_match");
        }
        let tool = anna.move_by_tool(&f, &args, &yes());
        assert!(tool.text.contains(problem), "{}", tool.text);
    }
    assert_eq!(anna.text(&f, &here).status, 200);
    assert_eq!(count(&f, EVENTS).await, 2);

    let scopes = "core:read calendar:write";
    let writer = f.token_for(anna.account, "user", scopes, "/api");
    let assistant = f.token_for(anna.account, "agent", scopes, "/mcp");
    let writer = Person {
        callers: (writer, assistant),
        ..anna
    };
    let rest = writer.move_by_rest(&f, &here, &tag, &shared, "writer");
    assert_eq!(rest.status, 403, "{}", rest.text);
    let args = move_args(&here, &tag, &shared, "assistant");
    let tool = writer.move_by_tool(&f, &args, &yes());
    assert!(tool.text.contains("\"status\":403"), "{}", tool.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moved_event_has_no_old_id() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    let [_, private] = anna.calendars(&f);
    let path = format!("{COLLECTION}pickup.ics");
    let made = anna.phone.send("PUT", &path, &NEW, PICKUP);
    let listed = ben.rest(&f, "GET", "/events", "", &Value::Null);
    let id = listed.body["ids"][0].as_str().unwrap().rsplit(':').next();
    let old = id.unwrap().to_owned();
    assert_eq!(ben.text(&f, &old).status, 200);

    let answer = anna.move_by_rest(&f, &old, &made.headers["etag"], &private, "mine");
    let (new, _) = moved(&answer.body);
    let unknown = fresh();
    for (who, id) in [(&anna, &old), (&ben, &old), (&ben, &new)] {
        let gone = who.text(&f, id);
        let none = who.text(&f, &unknown);
        assert_eq!(gone.status, 404);
        assert_eq!(shape(&gone, id), shape(&none, &unknown));
    }
    let days = occurrences(&f, &ben.callers, &MARCH);
    assert_eq!(days.body["items"], json!([]));
    for phone in [&anna.phone, &ben.phone] {
        let listing = phone.send("PROPFIND", COLLECTION, &[("Depth", "1")], "");
        assert!(!listing.text.contains(".ics"), "{}", listing.text);
        assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    }
    let own = format!("{PRIVATE}{new}.ics");
    assert_eq!(anna.phone.send("GET", &own, &[], "").text, PICKUP);
    assert_eq!(ben.phone.send("GET", &own, &[], "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn move_into_a_foreign_calendar_is_not_found() {
    let f = enabled().await;
    enable(&f, f.other).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let admin = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    let gone = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    let (ours, ours_tag) = anna.create(&f, &shared, "Bring cake");
    let (own, own_tag) = {
        let [_, private] = guest.calendars(&f);
        guest.create(&f, &private, "Their own")
    };
    role(&f, owner.account, "owner").await;
    role(&f, admin.account, "admin").await;
    set_role(&f, guest.account, "guest").await;
    let theirs = |who: &Person| who.calendars(&f)[1].clone();
    let (of_owner, of_admin) = (theirs(&owner), theirs(&admin));
    let nowhere = format!("stube:calendar:calendar:{}", Uuid::now_v7());
    let anna_id = id.clone();

    // Somebody else's event, their calendar, and for a guest the household's.
    for (who, id, tag, target) in [
        (&owner, &id, &tag, &shared),
        (&owner, &id, &tag, &of_owner),
        (&owner, &ours, &ours_tag, &private),
        (&admin, &id, &tag, &of_admin),
        (&admin, &ours, &ours_tag, &private),
        (&anna, &id, &tag, &of_owner),
        (&guest, &id, &tag, &private),
        (&guest, &ours, &ours_tag, &private),
        (&guest, &own, &own_tag, &shared),
        (&guest, &own, &own_tag, &private),
    ] {
        let denied = who.move_by_rest(&f, id, tag, target, &fresh());
        assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
        let none = who.move_by_rest(&f, id, tag, &nowhere, &fresh());
        assert_eq!(shape(&denied, id), shape(&none, id));
        let args = move_args(id, tag, target, &fresh());
        // Neither the event nor what kind of calendar it is.
        let asked = who.asked(&f, &args);
        let question = &asked.text;
        if *id == anna_id {
            assert_eq!(question.contains(SECRET), who.account == anna.account);
        }
        if *target == private && who.account != anna.account {
            assert!(question.contains("To another calendar"), "{question}");
        }
        let tool = who.answer(&f, &args, asked, &yes());
        assert!(tool.text.contains(NOT_FOUND), "{}", tool.text);
    }
    f.leave_home(gone.account).await;
    let denied = gone.move_by_rest(&f, &id, &tag, &shared, &fresh());
    assert!(matches!(denied.status, 401 | 403));
    assert!(!denied.text.contains(&private));
    f.join_other().await;
    let scopes = "core:read calendar:read calendar:write";
    let away = Person {
        callers: (f.token("user", scopes, "/api", f.other), String::new()),
        ..owner
    };
    let denied = away.move_by_rest(&f, &id, &tag, &shared, &fresh());
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    assert_eq!(anna.text(&f, &id).body["etag"], tag);
    assert_eq!(anna.text(&f, &ours).body["etag"], ours_tag);
    assert_eq!(count(&f, EVENTS).await, 3);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_move_makes_one_event() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    let first = anna.move_by_rest(&f, &id, &tag, &shared, "once");
    let again = anna.move_by_rest(&f, &id, &tag, &shared, "once");
    assert!(again.idempotency_replayed());
    assert_eq!((again.status, &again.body), (200, &first.body));

    let (other, tag) = anna.create(&f, &private, "Dentist");
    let args = move_args(&other, &tag, &shared, "twice");
    let first = anna.move_by_tool(&f, &args, &yes());
    let again = anna.move_by_tool(&f, &args, &yes());
    assert_eq!(first.structured(), again.structured(), "{}", again.text);
    assert_eq!(count(&f, EVENTS).await, 2);

    // The earlier answer names an event that a guest can no longer see.
    set_role(&f, anna.account, "guest").await;
    let again = anna.move_by_rest(&f, &id, &tag, &shared, "once");
    assert!(!again.text.contains("etag"), "{}", again.text);
    assert_ne!(again.status, 200);
    let again = anna.move_by_tool(&f, &args, &yes());
    assert!(again.text.contains(NOT_FOUND), "{}", again.text);
    f.stop().await;
}

/// Also with the approval to change things unattended, which the fixture gives.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assistant_asks_before_every_move() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    let args = move_args(&id, &tag, &shared, "move");
    let refused = f.mcp_call(&anna.callers.1, MOVE, &args);
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(refused.text.contains(required), "{}", refused.text);
    let asked = anna.asked(&f, &args);
    let question = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    assert_eq!(
        *question,
        format!(
            "Move an event to another calendar: \"To Household, seen by all but guests: \
             23 March 2027, 10:00 (Europe/Berlin): {SECRET}\" (stube:calendar:event:{id})\n\
             Also named: calendar \"Household calendar\" ({shared})"
        )
    );
    let no = anna.move_by_tool(&f, &args, &json!({"action": "decline"}));
    let declined = "urn:stube:problem:mcp:confirmation-declined";
    assert!(no.text.contains(declined), "{}", no.text);
    assert_eq!(anna.text(&f, &id).body["event"]["calendar"], private);

    let answer = anna.move_by_tool(&f, &args, &yes());
    let (id, tag) = moved(answer.structured());
    let asked = anna.asked(&f, &move_args(&id, &tag, &private, "back"));
    assert!(
        asked
            .text
            .contains("To Private, seen only by you: 23 March")
    );
    f.stop().await;
}

const SAVE: &str = "calendar_put_event";
const SHARED: &str = "Household, seen by all but guests";
const OWN: &str = "Private, seen only by you";

/// Someone whose assistant asks before it changes something.
async fn careful(f: &Fixture, account: AccountId) -> Person {
    let who = Person::new(f, account).await;
    let db = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    sqlx::query("UPDATE core.mcp_approvals SET unattended_writes = false")
        .execute(&db)
        .await
        .unwrap();
    who
}

fn save_args(calendar: Option<&str>, ical: &str) -> Value {
    let mut args = json!({"id": format!("stube:calendar:event:{}", fresh()), "ical": ical,
                          "idempotency_key": fresh()});
    if let Some(calendar) = calendar {
        args["calendar"] = calendar.into();
    }
    args
}

/// The first line of the question, without the title of the tool and the event's ID.
fn question(f: &Fixture, assistant: &str, tool: &str, args: &Value) -> String {
    let asked = f.mcp_call_as(assistant, tool, args, &json!({"elicitation": {}}));
    let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    assert!(message.is_string(), "{}", asked.text);
    let message = message.as_str().unwrap();
    let id = args["id"].as_str().unwrap();
    let (_, text) = message.split_once(": \"").unwrap();
    let (text, _) = text.split_once(&format!("\" ({id})")).unwrap();
    text.to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assistant_names_the_calendar_of_a_new_event() {
    let f = enabled().await;
    let anna = careful(&f, f.new_member().await).await;
    let ben = careful(&f, f.account).await;
    let [shared, private] = anna.calendars(&f);
    let [_, foreign] = ben.calendars(&f);
    let assistant = &anna.callers.1;
    let ask = |calendar: Option<&str>, ical: &str| {
        question(&f, assistant, SAVE, &save_args(calendar, ical))
    };
    let once = PICKUP.replace("RRULE:FREQ=WEEKLY;COUNT=3\r\n", "");
    let once = once.replace("RRULE:FREQ=WEEKLY;COUNT=3\n", "");
    let day = "21 March 2027, 09:00 (Europe/Berlin)";
    let (open, close) = ("BEGIN:VEVENT\r\n", "END:VEVENT\r\n");
    let deep = format!(
        "BEGIN:VCALENDAR\r\n{}{}END:VCALENDAR\r\n",
        open.repeat(9_000),
        close.repeat(9_000)
    );
    for (calendar, words) in [(&shared, SHARED), (&private, OWN)] {
        let calendar = Some(calendar.as_str());
        assert_eq!(
            ask(calendar, &once),
            format!("{words}: {day}: Practice pickup")
        );
        assert_eq!(
            ask(calendar, PICKUP),
            format!("{words}: Repeats from {day}: Practice pickup")
        );
        // Text that cannot be read, and a title that names the other calendar.
        for unreadable in ["BEGIN:NOTHING", &deep, ""] {
            let asked = ask(calendar, unreadable);
            assert_eq!(asked, format!("{words}: A new event"));
        }
        let other = if words == SHARED { OWN } else { SHARED };
        let title = format!("{other}\\n{other}\\nTo {other}");
        let posing = ask(calendar, &once.replace("Practice pickup", &title));
        assert!(posing.starts_with(&format!("{words}: {day}: ")), "{posing}");
    }

    // One text for a calendar of somebody else, an unknown one and none.
    let nowhere = format!("stube:calendar:calendar:{}", fresh());
    for calendar in [
        Some(foreign.as_str()),
        Some(&nowhere),
        Some("Private"),
        None,
    ] {
        assert_eq!(
            ask(calendar, &once),
            format!("Unknown calendar: {day}: Practice pickup")
        );
    }

    // An app that may add events and not read them still says where one goes.
    let scopes = "core:read calendar:write";
    let writer = f.token_for(anna.account, "agent", scopes, "/mcp");
    let theirs = question(&f, &writer, SAVE, &save_args(Some(&shared), &once));
    assert!(theirs.starts_with(SHARED), "{theirs}");
    // An ID that is taken shows nothing of the event that has it.
    let (id, _) = anna.create(&f, &private, SECRET);
    let ours = ben.calendars(&f)[0].clone();
    for who in [&anna, &ben] {
        let mut args = save_args(Some(&ours), &once);
        args["id"] = format!("stube:calendar:event:{id}").into();
        let taken = question(&f, &who.callers.1, SAVE, &args);
        assert_eq!(taken, format!("{SHARED}: {day}: Practice pickup"));
    }
    assert_eq!(count(&f, EVENTS).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assistant_names_the_calendar_of_an_event_that_it_changes() {
    let f = enabled().await;
    let anna = careful(&f, f.new_member().await).await;
    let ben = careful(&f, f.account).await;
    let [_, private] = anna.calendars(&f);
    let (id, tag) = anna.create(&f, &private, SECRET);
    let args = json!({"id": format!("stube:calendar:event:{id}"), "if_match": tag,
                      "idempotency_key": fresh()});
    let mut save = args.clone();
    save["ical"] = PICKUP.into();
    for (tool, args) in [
        ("calendar_update_event", &args),
        ("calendar_delete_event", &args),
        (SAVE, &save),
    ] {
        assert_eq!(
            question(&f, &anna.callers.1, tool, args),
            format!("23 March 2027, 10:00 (Europe/Berlin), in Private: {SECRET}")
        );
        let theirs = question(&f, &ben.callers.1, tool, args);
        assert_eq!(theirs, "The whole event");
    }
    f.stop().await;
}
