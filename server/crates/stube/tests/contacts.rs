//! Two independent app passwords against a real gateway and household database.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use base64::Engine as _;
use parity::{Fixture, Reply};
use std::sync::Arc;
use stube_identity::{
    clock::SystemClock,
    tokens::app_passwords::{AppPasswords, NewAppPassword},
};
use stube_sdk::{AccountId, db::sqlx};

const BOOK: &str = "/dav/contacts/household/";
const SHOP: &str = "/dav/contacts/household/shop.vcf";
const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:shop\r\nN:Shop;;;;\r\nFN:Shop\r\nTEL:+12025550100\r\nEND:VCARD\r\n";

struct Phone {
    address: String,
    auth: String,
}

impl Phone {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        let mut tx = f.db().instance_tx().await.unwrap();
        let name: String = sqlx::query_scalar("SELECT username FROM core.accounts WHERE id=$1")
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                account,
                f.home,
                &NewAppPassword {
                    name: "test phone",
                    scopes: &["contacts:read", "contacts:write"],
                },
            )
            .await
            .unwrap();
        let encoded = base64::engine::general_purpose::STANDARD
            .encode(format!("{name}:{}", password.value.as_str()));
        Self {
            address: f.addr.clone(),
            auth: format!("Basic {encoded}"),
        }
    }

    fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        let mut all = vec![
            ("Authorization".into(), self.auth.clone()),
            ("Content-Length".into(), body.len().to_string()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(k, v)| (String::from(*k), String::from(*v))),
        );
        parity::request(&self.address, method, path, &all, Some(body))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_accounts_share_one_number() {
    let f = Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await;
    let second = f.new_member().await;
    let a = Phone::new(&f, f.account).await;
    let b = Phone::new(&f, second).await;
    let discovery = parity::request(&f.addr, "PROPFIND", "/.well-known/carddav", &[], None);
    assert_eq!(discovery.status, 301);
    assert_eq!(discovery.headers["location"], "/dav/contacts/");
    let create = [("If-None-Match", "*"), ("Content-Type", "text/vcard")];
    let private = CARD.replace("shop", "private");
    let mixed = a.send("PUT", SHOP, &create, &format!("{CARD}{private}"));
    assert_eq!(mixed.status, 403);
    let imported = a.send("PUT", SHOP, &create, CARD);
    assert_eq!(imported.status, 201);
    let other = CARD
        .replace("shop", "school")
        .replace("Shop", "School")
        .replace("0100", "0102");
    assert_eq!(
        a.send("PUT", "/dav/contacts/household/school.vcf", &create, &other)
            .status,
        201
    );
    let updated = CARD.replace("0100", "0101");
    let edit = [
        ("If-Match", imported.headers["etag"].as_str()),
        ("Content-Type", "text/vcard"),
    ];
    let corrected = a.send("PUT", SHOP, &edit, &updated);
    assert_eq!(corrected.status, 204);
    assert_eq!(a.send("PUT", SHOP, &edit, CARD).status, 412);
    let listing = b.send("PROPFIND", BOOK, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207);
    assert!(listing.text.contains(SHOP));
    assert!(listing.text.contains("school.vcf"));
    assert!(!listing.text.contains("private"));
    let query = format!(
        r#"<C:addressbook-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav"><D:prop><D:getetag/><C:address-data/></D:prop><D:href>{SHOP}</D:href></C:addressbook-multiget>"#
    );
    let refresh = b.send("REPORT", BOOK, &[("Depth", "1")], &query);
    assert_eq!(refresh.status, 207);
    assert!(refresh.text.contains("+12025550101"));
    assert!(!refresh.text.contains("private"));
    let export = b.send("GET", SHOP, &[], "");
    assert_eq!(export.text, updated);
    let school = b.send("GET", "/dav/contacts/household/school.vcf", &[], "");
    assert_eq!(school.text, other);
    assert!(!format!("{}{}", export.text, school.text).contains("+12025550100"));
    assert_eq!(export.headers["etag"], corrected.headers["etag"]);
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(second)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let condition = [("If-Match", export.headers["etag"].as_str())];
    for (method, path, body) in [
        ("GET", SHOP, ""),
        ("REPORT", BOOK, &query),
        ("DELETE", SHOP, ""),
        ("PUT", SHOP, CARD),
    ] {
        let denied = b.send(method, path, &condition, body);
        assert!(matches!(denied.status, 401 | 403));
        assert!(!denied.text.contains("+12025550101"));
    }
    assert_eq!(a.send("GET", SHOP, &[], "").text, updated);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_card_with_an_embedded_photo_is_kept() {
    let f = Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await;
    let phone = Phone::new(&f, f.account).await;
    let card_of = |bytes: usize| {
        let photo = format!(
            "PHOTO;ENCODING=b;TYPE=JPEG:{}\r\nEND:VCARD",
            "A".repeat(bytes)
        );
        CARD.replace("END:VCARD", &photo)
    };
    let create = [("If-None-Match", "*"), ("Content-Type", "text/vcard")];
    let card = card_of(900 * 1024);

    assert_eq!(phone.send("PUT", SHOP, &create, &card).status, 201);

    assert_eq!(phone.send("GET", SHOP, &[], "").text, card);
    // The gateway rejects an oversized Content-Length before reading the body.
    // Wait for that response instead of racing the server closing the socket.
    let refused = parity::request(
        &phone.address,
        "PUT",
        "/dav/contacts/household/large.vcf",
        &[
            ("Authorization".into(), phone.auth.clone()),
            ("Content-Type".into(), "text/vcard".into()),
            ("If-None-Match".into(), "*".into()),
            ("Expect".into(), "100-continue".into()),
            (
                "Content-Length".into(),
                (stube_contacts::MAX_CARD_BYTES + 1).to_string(),
            ),
        ],
        None,
    );
    assert_eq!(refused.status, 413);
}

const LIST: &str = "/api/contacts/v1/cards";
const READ: &str = "core:read contacts:read";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_directory_parity() {
    use serde_json::json;
    let f = Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await;
    let phone = Phone::new(&f, f.account).await;
    let card = CARD
        .replace("FN:Shop", "FN:Shop\\,\r\n  Café\r\nNOTE:private")
        .replace("TEL:", "item.TEL;TYPE=WORK:");
    assert_eq!(
        phone
            .send(
                "PUT",
                SHOP,
                &[("If-None-Match", "*"), ("Content-Type", "text/vcard")],
                &card
            )
            .status,
        201
    );
    let second = f.other_member_token(READ, "/api").await;
    let agent = f.token("agent", READ, "/mcp", f.home);
    let page = f.rest(&second, "GET", LIST, None);
    assert_eq!(page.status, 200, "{}", page.text);
    let call = || f.mcp_call(&agent, "contacts_list_cards", &json!({}));
    assert_eq!(call().structured(), &page.body);
    assert_eq!(page.body["items"][0]["name"], "Shop, Café");
    assert_eq!(page.body["items"][0]["phone"], "+12025550100");
    assert!(!page.text.contains("private"));
    let user = f.token("user", READ, "/api", f.home);
    assert_eq!(f.rest(&user, "GET", LIST, None).body, page.body);
    assert_eq!(
        phone
            .send(
                "PUT",
                &format!("{BOOK}z.vcf"),
                &[("If-None-Match", "*"), ("Content-Type", "text/vcard")],
                &CARD.replace("shop", "z")
            )
            .status,
        201
    );
    let first = f.rest(&user, "GET", &format!("{LIST}?limit=1"), None);
    assert_eq!(first.body["items"], page.body["items"]);
    let cursor = first.body["next_cursor"].as_str().unwrap();
    let next = format!("{LIST}?cursor={cursor}");
    let last = f.rest(&user, "GET", &next, None);
    assert_eq!(last.body["items"][0]["href"], "z.vcf");
    assert!(last.body["next_cursor"].is_null());
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let denied = f.rest(&user, "GET", &next, None);
    assert_eq!(denied.status, 403);
    assert_eq!(call().tool_problem()["type"], denied.problem());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_number_parity() {
    use serde_json::json;
    const SCOPES: &str = "core:read core:write contacts:read contacts:write";
    let f = Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let second = f.other_member_token(READ, "/api").await;
    let create = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            LIST,
            Some(json!({"name":"Shop, West","phone":"+1 202 555 0100"})),
            "shop",
        )
    };
    let new = create();
    assert_eq!(new.status, 201, "{}", new.text);
    assert_eq!(create().body, new.body);
    let edit =
        json!({"href":new.body["href"],"revision":new.body["revision"],"phone":"+1 202 555 0101"});
    let mut args = edit.clone();
    args["idempotency_key"] = json!("correct");
    let correct = || f.mcp_call(&agent, "contacts_update_phone", &args);
    let updated = correct();
    assert_eq!(updated.structured()["phone"], edit["phone"]);
    assert_eq!(correct().structured(), updated.structured());
    let path = format!("{LIST}/phone");
    assert_eq!(f.rest(&user, "PUT", &path, Some(edit.clone())).status, 412);
    assert_eq!(
        f.mcp_call(&agent, "contacts_update_phone", &{
            let mut stale = edit.clone();
            stale["idempotency_key"] = json!("stale");
            stale
        })
        .tool_problem()["status"],
        412
    );
    let page = f.rest(&second, "GET", LIST, None);
    assert_eq!(page.body["items"], json!([updated.structured()]));
    let phone = Phone::new(&f, f.account).await;
    let href = format!("{BOOK}{}", new.body["href"].as_str().unwrap());
    let export = phone.send("GET", &href, &[], "");
    assert!(export.text.contains("FN:Shop\\, West\r\n"));
    assert!(export.text.contains("TEL:+1 202 555 0101\r\n"));
    assert!(!export.text.contains("TEL:+1 202 555 0100"));
    let other = f.mcp_call(
        &agent,
        "contacts_create_card",
        &json!({"name":"School","phone":"123"}),
    );
    let change = json!({"href":other.structured()["href"],"revision":other.structured()["revision"],"phone":"456"});
    assert_eq!(
        f.rest(&user, "PUT", &path, Some(change)).body["phone"],
        "456"
    );
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(create().status, 403);
    assert_eq!(correct().tool_problem()["status"], 403);
    assert_eq!(f.rest(&user, "PUT", &path, Some(edit)).status, 403);
    assert_eq!(
        f.mcp_call(
            &agent,
            "contacts_create_card",
            &json!({"name":"Denied","phone":"123"})
        )
        .tool_problem()["status"],
        403
    );
    f.stop().await;
}
