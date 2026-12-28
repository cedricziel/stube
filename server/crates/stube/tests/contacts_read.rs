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

use household::{CARDS, PHONE_A, PHONE_B, Phone, callers, demote, enabled, same};
use serde_json::json;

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
