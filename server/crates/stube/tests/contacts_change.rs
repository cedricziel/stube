//! Changing and deleting whole contacts through REST, MCP and a phone.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/contacts.rs"]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use household::{BOOK, CARDS, PHONE_A, Phone, books, callers, demote, enabled};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;

/// What a question says first about a contact in the shared book.
const SEEN: &str = "Household, seen by all but guests";
const WRITE_ONLY: &str = "core:read contacts:write";

/// The card of `ada.vcf` with the time of `PHONE_A`, which every change moves on.
fn apart_from_time(phone: &Phone) -> String {
    let time = |line: &&str| line.starts_with("REV:");
    let card = phone.card("ada.vcf");
    let (now, before) = (
        card.lines().find(time).unwrap(),
        PHONE_A.lines().find(time).unwrap(),
    );
    assert_ne!(now, before);
    card.replace(now, before)
}

/// A change or, without a body, a deletion of one revision.
fn send(f: &Fixture, token: &str, name: &str, revision: &str, body: Option<&Value>) -> Reply {
    send_once(f, token, name, revision, body, None)
}

fn send_once(
    f: &Fixture,
    token: &str,
    name: &str,
    revision: &str,
    body: Option<&Value>,
    key: Option<&str>,
) -> Reply {
    let mut headers = vec![
        ("Content-Type", "application/json".to_owned()),
        ("If-Match", format!("\"{revision}\"")),
    ];
    headers.extend(key.map(|key| ("Idempotency-Key", format!("\"{key}\""))));
    let method = if body.is_some() { "PATCH" } else { "DELETE" };
    let body = body.map(ToString::to_string);
    f.rest_with_headers(
        token,
        method,
        &format!("{CARDS}/{name}"),
        &headers,
        body.as_deref(),
    )
}

fn call(f: &Fixture, agent: &str, name: &str, revision: &str, body: Option<&Value>) -> Reply {
    let mut args = body.cloned().unwrap_or_else(|| json!({}));
    args["card"] = json!(name);
    args["revision"] = json!(revision);
    args["idempotency_key"] = json!(uuid::Uuid::now_v7());
    let tool = if body.is_some() {
        "contacts_update_card"
    } else {
        "contacts_delete_card"
    };
    f.mcp_call(agent, tool, &args)
}

fn new_number(number: &str) -> Value {
    json!({"phones": [{"id": 0}, {"id": 1, "value": number}, {"id": 2}]})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn update_card_parity() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    let first = phone.save("ada.vcf", PHONE_A);
    let changed = send(
        &f,
        &who.0,
        "ada.vcf",
        &first,
        Some(&new_number("+1 202 555 0111")),
    );
    assert_eq!(changed.status, 200, "{}", changed.text);
    let second = changed.body["revision"].as_str().unwrap();
    assert_ne!(second, first);
    assert_eq!(changed.headers["etag"], format!("\"{second}\""));
    assert_eq!(
        apart_from_time(&phone),
        PHONE_A.replace("555 0101", "555 0111")
    );
    let read = f.rest(&who.0, "GET", &format!("{CARDS}/ada.vcf"), None);
    assert_eq!(read.body, changed.body);

    let tool = call(
        &f,
        &who.1,
        "ada.vcf",
        second,
        Some(&new_number("+1 202 555 0101")),
    );
    let third = tool.structured()["revision"].as_str().unwrap();
    assert_eq!(apart_from_time(&phone), PHONE_A);
    // The same content again is no new revision for phones to load.
    let same = send(
        &f,
        &who.0,
        "ada.vcf",
        third,
        Some(&new_number("+1 202 555 0101")),
    );
    assert_eq!(&same.body, tool.structured());

    let wrong = json!({"emails": [{"id": 0}, {"value": "nobody"}], "birthday": "12.4."});
    let refused = send(&f, &who.0, "ada.vcf", third, Some(&wrong));
    let pointers: Vec<_> = refused.body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["pointer"].as_str().unwrap())
        .collect();
    assert_eq!(pointers, ["/birthday", "/emails/1/value"]);
    let tool = call(&f, &who.1, "ada.vcf", third, Some(&wrong));
    assert_eq!(tool.tool_problem()["errors"], refused.body["errors"]);
    let unknown = json!({"nickname": "Ada"});
    assert_eq!(
        send(&f, &who.0, "ada.vcf", third, Some(&unknown)).status,
        refused.status
    );
    assert_eq!(apart_from_time(&phone), PHONE_A);
    // Without a revision, a change could undo someone else's.
    let path = format!("{CARDS}/ada.vcf");
    assert_eq!(
        f.rest(&who.0, "PATCH", &path, Some(json!({}))).status,
        refused.status
    );
    assert_eq!(f.rest(&who.0, "DELETE", &path, None).status, refused.status);

    let [shared, _] = books(&f, &who);
    let full = json!({"book": shared, "first_name": "Cy", "last_name": "Test", "company": "Shop",
        "emails": [{"value": "cy@example.test", "label": "work"}],
        "addresses": [{"city": "Springfield", "label": "home"}]});
    let made = f.rest(&who.0, "POST", CARDS, Some(full.clone()));
    assert_eq!(made.status, 201, "{}", made.text);
    let place = made.headers["location"].clone();
    assert!(place.ends_with(&format!("?book={shared}")), "{place}");
    let read = f.rest(&who.0, "GET", &place, None);
    assert_eq!(read.headers["etag"], made.headers["etag"]);
    let tool = f.mcp_call(&who.1, "contacts_create_card", &full);
    let other = f.rest(
        &who.0,
        "GET",
        &format!("{CARDS}/{}", tool.structured()["href"].as_str().unwrap()),
        None,
    );
    assert_eq!(read.body["contact"], other.body["contact"]);
    assert_eq!(read.body["contact"]["name"], "Cy Test");
    assert_eq!(read.body["contact"]["addresses"][0]["label"], "home");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_change_keeps_newer_card() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    let first = phone.save("ada.vcf", PHONE_A);
    let newer = send(&f, &who.0, "ada.vcf", &first, Some(&new_number("5")));
    assert_eq!(newer.status, 200, "{}", newer.text);
    let now = phone.card("ada.vcf");
    let body = json!({"notes": "Older"});
    for change in [Some(&body), None] {
        let stale = send(&f, &who.0, "ada.vcf", &first, change);
        assert_eq!(stale.status, 412, "{}", stale.text);
        assert_eq!(stale.problem(), "urn:stube:problem:precondition-failed");
        let tool = call(&f, &who.1, "ada.vcf", &first, change);
        assert_eq!(tool.tool_problem()["type"], stale.problem());
        let gone = send(&f, &who.0, "nobody.vcf", &first, change);
        assert_eq!(gone.problem(), "urn:stube:problem:not-found");
        let tool = call(&f, &who.1, "nobody.vcf", &first, change);
        assert_eq!(tool.tool_problem()["type"], gone.problem());
        assert_eq!(phone.card("ada.vcf"), now);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn denied_change_and_replay() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    let first = phone.save("ada.vcf", PHONE_A);
    let writer = (
        f.token("user", WRITE_ONLY, "/api", f.home),
        f.token("agent", WRITE_ONLY, "/mcp", f.home),
    );
    let body = new_number("5");
    // Who may write but not read gets one answer, whether the contact is there or not.
    for name in ["ada.vcf", "nobody.vcf"] {
        for revision in [first.as_str(), "019f0000-0000-7000-8000-000000000001"] {
            let refused = send(&f, &writer.0, name, revision, Some(&body));
            assert_eq!(refused.status, 403, "{}", refused.text);
            let tool = call(&f, &writer.1, name, revision, Some(&body));
            assert_eq!(tool.tool_problem()["status"], 403, "{}", tool.text);
            let mut old = json!({"href": name, "revision": revision, "phone": "5"});
            let path = format!("{CARDS}/phone");
            assert_eq!(
                f.rest(&writer.0, "PUT", &path, Some(old.clone())).status,
                403
            );
            old["idempotency_key"] = json!(uuid::Uuid::now_v7());
            let tool = f.mcp_call(&writer.1, "contacts_update_phone", &old);
            assert_eq!(tool.tool_problem()["status"], 403, "{}", tool.text);
        }
        let wrong = "019f0000-0000-7000-8000-000000000001";
        assert_eq!(send(&f, &writer.0, name, wrong, None).status, 412);
        let tool = call(&f, &writer.1, name, wrong, None);
        assert_eq!(tool.tool_problem()["status"], 412, "{}", tool.text);
    }
    let blind = Phone::allowed(&f, f.account, &["contacts:write"]).await;
    let tag = format!("\"{first}\"");
    for name in ["ada.vcf", "nobody.vcf"] {
        for condition in [("If-None-Match", "*"), ("If-Match", tag.as_str())] {
            let headers = [condition, ("Content-Type", "text/vcard")];
            let refused = blind.send("PUT", &format!("{BOOK}{name}"), &headers, PHONE_A);
            assert_eq!((refused.status, refused.text.as_str()), (403, ""));
        }
        let headers = [("If-Match", "\"019f0000-0000-7000-8000-000000000001\"")];
        let refused = blind.send("DELETE", &format!("{BOOK}{name}"), &headers, "");
        assert_eq!((refused.status, refused.text.as_str()), (412, ""));
    }
    assert_eq!(phone.card("ada.vcf"), PHONE_A);

    // A repeated change is refused to a caller who lost the right to read.
    let changed = send_once(&f, &who.0, "ada.vcf", &first, Some(&body), Some("one"));
    assert_eq!(changed.status, 200, "{}", changed.text);
    let again = send_once(&f, &who.0, "ada.vcf", &first, Some(&body), Some("one"));
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, changed.body);
    let lost = send_once(&f, &writer.0, "ada.vcf", &first, Some(&body), Some("one"));
    assert_eq!(lost.status, 403, "{}", lost.text);
    assert!(!lost.text.contains("Ada"));
    let kept = phone.card("ada.vcf");
    let second = changed.body["revision"].as_str().unwrap().to_owned();
    demote(&f, f.account).await;
    for change in [Some(&body), None] {
        assert_eq!(send(&f, &who.0, "ada.vcf", &second, change).status, 403);
        let tool = call(&f, &who.1, "ada.vcf", &second, change);
        assert_eq!(tool.tool_problem()["status"], 403);
    }
    let lost = send_once(&f, &who.0, "ada.vcf", &first, Some(&body), Some("one"));
    assert_eq!(lost.status, 403);
    let member = f.new_member().await;
    assert_eq!(Phone::new(&f, member).await.card("ada.vcf"), kept);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_book_says_nothing_about_its_contacts() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    phone.save("ada.vcf", PHONE_A);
    let admin = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    sqlx::query(
        "INSERT INTO m_contacts.cards (household_id,href,uid,etag,payload) \
         SELECT $1, n || '.vcf', n::text, gen_random_uuid(), 'x' FROM generate_series(2, 10000) n",
    )
    .bind(f.home)
    .execute(&admin)
    .await
    .unwrap();
    let [shared, _] = books(&f, &callers(&f));
    let writer = f.token("user", WRITE_ONLY, "/api", f.home);
    let answers = ["Ada Example", "Nobody"].map(|name| {
        let made = f.rest(
            &writer,
            "POST",
            CARDS,
            Some(json!({"book": shared, "name": name, "phone": "5"})),
        );
        assert_eq!(
            made.problem(),
            "urn:stube:problem:insufficient-storage",
            "{}",
            made.text
        );
        (made.status, made.body["detail"].clone())
    });
    assert_eq!(answers[0], answers[1]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_delete_answers_once() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    let revision = phone.save("ada.vcf", PHONE_A);
    let first = send_once(&f, &who.0, "ada.vcf", &revision, None, Some("gone"));
    assert_eq!((first.status, first.text.as_str()), (204, ""));
    let again = send_once(&f, &who.0, "ada.vcf", &revision, None, Some("gone"));
    assert_eq!(again.status, 204);
    assert!(again.idempotency_replayed());
    assert_eq!(
        phone.send("GET", &format!("{BOOK}ada.vcf"), &[], "").status,
        404
    );

    let revision = phone.save("bo.vcf", PHONE_A);
    let args = json!({"card": "bo.vcf", "revision": revision, "idempotency_key": "bo"});
    for _ in 0..2 {
        let deleted = f.mcp_call(&who.1, "contacts_delete_card", &args);
        assert_eq!(
            deleted.structured(),
            &json!({"deleted": true}),
            "{}",
            deleted.text
        );
    }
    assert_eq!(f.rest(&who.0, "GET", CARDS, None).body["items"], json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approval_names_the_contact() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let revision = phone.save("ada.vcf", PHONE_A);
    let db = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    sqlx::query("UPDATE core.mcp_approvals SET unattended_writes = false")
        .execute(&db)
        .await
        .unwrap();
    let reader = callers(&f).1;
    let writer = f.token("agent", WRITE_ONLY, "/mcp", f.home);
    let ask = json!({"elicitation": {}});
    let asked = |agent: &str, tool: &str, args: &Value| {
        let asked = f.mcp_call_as(agent, tool, args, &ask);
        let question = &asked.body["result"]["inputRequests"]["confirm"]["params"];
        question["message"]
            .as_str()
            .unwrap_or(&asked.text)
            .to_owned()
    };
    for (tool, key, title) in [
        ("contacts_delete_card", "card", "Delete a contact"),
        ("contacts_update_card", "card", "Change a contact"),
        (
            "contacts_update_phone",
            "href",
            "Change first shared phone number",
        ),
    ] {
        let named = |name: &str| {
            let mut args = json!({key: name, "revision": revision, "idempotency_key": "one"});
            if key == "href" {
                args["phone"] = json!("1");
            }
            args
        };
        let (known, unknown) = if tool == "contacts_delete_card" {
            (", restorable for 30 days", "Restorable for 30 days: ")
        } else {
            ("", "")
        };
        assert_eq!(
            asked(&reader, tool, &named("ada.vcf")),
            format!("{title}: \"{SEEN}{known}: Dr. Ada Mary Example Jr.\"")
        );
        // Who may not read learns nothing from the question.
        for (agent, name) in [
            (&writer, "ada.vcf"),
            (&writer, "no.vcf"),
            (&reader, "no.vcf"),
        ] {
            assert_eq!(
                asked(agent, tool, &named(name)),
                format!("{title}: \"{unknown}{name}\"")
            );
        }
    }
    // What an assistant writes into a field never stands in for the contact.
    let id = "stube:photos:album:0190aa00-0000-7000-8000-000000000003";
    for field in [
        json!({"notes": id}),
        json!({"name": id, "first_name": id}),
        json!({"job_title": id}),
        json!({"phones": [{"value": id, "label": id}]}),
    ] {
        let mut args = field;
        args["card"] = json!("ada.vcf");
        args["revision"] = json!(revision);
        args["idempotency_key"] = json!("one");
        let question = asked(&reader, "contacts_update_card", &args);
        assert_eq!(
            question.lines().next(),
            Some(format!("Change a contact: \"{SEEN}: Dr. Ada Mary Example Jr.\"").as_str()),
            "{question}"
        );
    }
    let mut args = json!({"href": "ada.vcf", "revision": revision, "phone": id});
    args["idempotency_key"] = json!("one");
    let question = asked(&reader, "contacts_update_phone", &args);
    assert!(
        question.starts_with(&format!(
            "Change first shared phone number: \"{SEEN}: Dr. Ada"
        )),
        "{question}"
    );
    assert_eq!(phone.card("ada.vcf"), PHONE_A);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn large_photo_is_refused() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    let first = phone.save("ada.vcf", PHONE_A);
    let picture = |length: usize| {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.resize(length, 7);
        (json!({"photo": STANDARD.encode(&bytes)}), bytes)
    };
    let (large, _) = picture(512 * 1024 + 1);
    let refused = [
        send(&f, &who.0, "ada.vcf", &first, Some(&large)).body,
        call(&f, &who.1, "ada.vcf", &first, Some(&large))
            .tool_problem()
            .clone(),
    ];
    for problem in refused {
        assert_eq!(problem["type"], "urn:stube:problem:payload-too-large");
    }
    let text = json!({"photo": STANDARD.encode("<html>")});
    let page = send(&f, &who.0, "ada.vcf", &first, Some(&text));
    assert_eq!(page.body["errors"][0]["pointer"], "/photo");
    assert_eq!(phone.card("ada.vcf"), PHONE_A);

    let path = format!("{CARDS}/ada.vcf/photo");
    let (largest, bytes) = picture(512 * 1024);
    let saved = send(&f, &who.0, "ada.vcf", &first, Some(&largest));
    assert_eq!(saved.status, 200, "{}", saved.text);
    assert_eq!(f.rest(&who.0, "GET", &path, None).bytes, bytes);
    let revision = saved.body["revision"].as_str().unwrap();
    let (small, bytes) = picture(64);
    let saved = call(&f, &who.1, "ada.vcf", revision, Some(&small));
    assert_eq!(f.rest(&who.0, "GET", &path, None).bytes, bytes);
    let revision = saved.structured()["revision"].as_str().unwrap();
    let without = send(
        &f,
        &who.0,
        "ada.vcf",
        revision,
        Some(&json!({"photo": null})),
    );
    assert_eq!(without.body["contact"]["has_photo"], false);
    assert_eq!(f.rest(&who.0, "GET", &path, None).status, 404);

    let mut new = small;
    new["first_name"] = json!("Cy");
    new["book"] = json!(books(&f, &who)[0]);
    let made = f.rest(&who.0, "POST", CARDS, Some(new));
    assert_eq!(made.body["has_photo"], true, "{}", made.text);
    f.stop().await;
}
