//! Whole contacts as people and assistants read and find them, through REST and MCP.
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

use household::{CARDS, PHONE_A, PHONE_B, Phone, books, callers, demote, enabled, same};
use serde_json::json;
use stube_sdk::db::sqlx;
use uuid::Uuid;

const GROUP: &str = include_str!("../../../../docs/contacts/samples/group.vcf");

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn card_details_parity() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    let revision = phone.save("ada.vcf", PHONE_A);
    let path = format!("{CARDS}/ada.vcf");
    let read = f.rest(&who.0, "GET", &path, None);
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.headers["etag"], format!("\"{revision}\""));
    assert_eq!(read.body["revision"], revision.as_str());
    assert_eq!(read.body["href"], "ada.vcf");
    let contact = &read.body["contact"];
    assert_eq!(contact["phones"].as_array().unwrap().len(), 3);
    assert_eq!(contact["phones"][2]["label"], "Ski hut");
    assert_eq!(contact["addresses"][0]["city"], "Springfield");
    assert_eq!(contact["birthday"], "--04-12");
    assert_eq!(contact["has_photo"], true);
    let tool = f.mcp_call(&who.1, "contacts_get_card", &json!({"card": "ada.vcf"}));
    assert_eq!(tool.structured(), &read.body, "{}", tool.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_gets_no_details() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    phone.save("ada.vcf", PHONE_A);
    let writer = (
        f.token("user", "core:read contacts:write", "/api", f.home),
        f.token("agent", "core:read contacts:write", "/mcp", f.home),
    );
    demote(&f, f.account).await;
    for who in [who, writer] {
        // A name that nobody has gets the same answer.
        for name in ["ada.vcf", "nobody.vcf"] {
            let refused = same(&f, &who, name);
            assert_eq!(refused.status, 403, "{}", refused.text);
            assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
            assert!(!refused.text.contains("Ada"));
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_household_card_is_not_found() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    phone.save("ada.vcf", PHONE_A);
    f.join_other().await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let scopes = "core:read contacts:read";
    let away = (
        f.token("user", scopes, "/api", f.other),
        f.token("agent", scopes, "/mcp", f.other),
    );
    for name in ["ada.vcf", "nobody.vcf", "%2e%2e"] {
        let refused = same(&f, &away, name);
        assert_eq!(refused.status, 404, "{}", refused.text);
        assert_eq!(refused.problem(), "urn:stube:problem:not-found");
    }
    f.stop().await;
}

/// Hub and the web open a contact by its ID. Whoever may not see it gets one answer, which does
/// not say whether there is one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_id_that_opens_nothing_says_nothing() {
    let f = enabled().await;
    let anna = callers(&f);
    let [shared, private] = books(&f, &anna);
    let create = |book: &str, name: &str| {
        let body = json!({"book": book, "first_name": name}).to_string();
        let made = f.rest_with_headers(&anna.0, "POST", CARDS, &write(None), Some(&body));
        assert_eq!(made.status, 201, "{}", made.text);
        let text = |key: &str| made.body[key].as_str().unwrap().to_owned();
        (text("href"), text("revision"))
    };
    create(&private, "Hidden");
    create(&shared, "Shown");
    let gone = create(&shared, "Gone");
    let ids: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT summary->>'name',id FROM m_contacts.cards")
            .fetch_all(&f.admin_pool().await)
            .await
            .unwrap();
    let id = |name: &str| {
        let found = ids.iter().find(|(of, _)| of == name).unwrap();
        format!("stube:contacts:card:{}", found.1)
    };
    let path = format!("{CARDS}/{}?book={shared}", gone.0);
    let deleted = f.rest_with_headers(&anna.0, "DELETE", &path, &write(Some(&gone.1)), None);
    assert!(deleted.status < 300, "{}", deleted.text);

    let account = f.new_member().await;
    f.approve_account(account).await;
    let scopes = "core:read contacts:read";
    let bert = (
        f.token_for(account, "user", scopes, "/api"),
        f.token_for(account, "agent", scopes, "/mcp"),
    );
    f.join_other().await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let away = (
        f.token("user", scopes, "/api", f.other),
        f.token("agent", scopes, "/mcp", f.other),
    );
    assert_eq!(same(&f, &bert, &id("Shown")).status, 200);
    let nobody = Uuid::now_v7();
    let answer = |who: &(String, String), name: &str| {
        let refused = same(&f, who, name);
        let mut body = refused.body.clone();
        for key in ["request_id", "instance"] {
            body.as_object_mut().unwrap().remove(key);
        }
        (refused.status, body)
    };
    let unknown = answer(&bert, &format!("stube:contacts:card:{nobody}"));
    assert_eq!(unknown.0, 404);
    for (what, who, name) in [
        ("another person's", &bert, id("Hidden")),
        ("another household's", &away, id("Shown")),
        ("deleted", &bert, id("Gone")),
        ("deleted, for its owner", &anna, id("Gone")),
        ("another type", &bert, id("Shown").replace("card", "book")),
        (
            "another module",
            &bert,
            id("Shown").replace("contacts", "calendar"),
        ),
        ("malformed", &bert, "stube:contacts:card:x".to_owned()),
    ] {
        assert_eq!(answer(who, &name), unknown, "{what}");
    }
    f.stop().await;
}

/// The headers of a change.
fn write(revision: Option<&str>) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    headers.extend(revision.map(|tag| ("If-Match", format!("\"{tag}\""))));
    headers
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn finds_a_second_number_and_an_email() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let who = callers(&f);
    phone.save("ada.vcf", PHONE_A);
    phone.save("bo.vcf", PHONE_B);
    phone.save("family.vcf", GROUP);
    for (q, names) in [
        // By her name, not by her title.
        ("", &["Dr. Ada Mary Example Jr.", "Bo Sample"][..]),
        ("1 202 555-0101", &["Dr. Ada Mary Example Jr."]),
        ("ada.work@", &["Dr. Ada Mary Example Jr."]),
        ("sample gmbh", &["Bo Sample"]),
        ("030 5550104", &["Bo Sample"]),
        ("example", &["Dr. Ada Mary Example Jr.", "Bo Sample"]),
        ("family", &[]),
        ("zoe", &[]),
    ] {
        let path = format!("{CARDS}?q={}", q.replace(' ', "%20"));
        let page = f.rest(&who.0, "GET", &path, None);
        assert_eq!(page.status, 200, "{}", page.text);
        let items = page.body["items"].as_array().unwrap();
        let found: Vec<_> = items.iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(found, names, "{q}");
        let tool = f.mcp_call(&who.1, "contacts_list_cards", &json!({"q": q}));
        assert_eq!(tool.structured(), &page.body, "{}", tool.text);
    }
    // A cursor belongs to its search.
    let first = f.rest(&who.0, "GET", &format!("{CARDS}?limit=1&q=example"), None);
    let cursor = first.body["next_cursor"].as_str().unwrap();
    let next = |q: &str| {
        f.rest(
            &who.0,
            "GET",
            &format!("{CARDS}?q={q}&cursor={cursor}"),
            None,
        )
    };
    assert_eq!(first.body["items"][0]["sort_name"], "Ada Mary Example Jr.");
    assert_eq!(next("example").body["items"][0]["href"], "bo.vcf");
    assert_eq!(next("sample").status, 400);
    let long = f.rest(
        &who.0,
        "GET",
        &format!("{CARDS}?q={}", "a".repeat(201)),
        None,
    );
    assert_eq!(long.body["errors"][0]["pointer"], "/q", "{}", long.text);
    f.stop().await;
}
