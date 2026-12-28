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

async fn role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin=true WHERE id=$1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An answer without what differs between two requests of the same kind.
fn shape(reply: &Reply, id: &str) -> (u16, String, Vec<String>) {
    let mut names: Vec<_> = reply.headers.keys().cloned().collect();
    names.sort();
    let mut body = reply.body.clone();
    if let Some(body) = body.as_object_mut() {
        body.remove("request_id");
        body.remove("instance");
    }
    let mut text = if body.is_null() {
        reply.text.clone()
    } else {
        body.to_string()
    };
    for uuid in text
        .split(|c: char| !c.is_ascii_hexdigit() && c != '-')
        .filter(|word| word.len() == 36 && *word != id)
        .map(str::to_owned)
        .collect::<Vec<_>>()
    {
        text = text.replace(&uuid, "ID");
    }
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
    promote(&f, guest).await;
    publish(&f, "membership.updated", guest).await;
    reaches(&f, CALENDARS, 4).await;
    f.stop().await;
}

async fn promote(f: &Fixture, account: AccountId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='member' WHERE account_id=$1")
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
