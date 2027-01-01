//! Two independent app passwords against a real gateway and household database.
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

use household::{Phone, enabled, set_role};
use parity::{Fixture, Reply};
use serde_json::json;
use stube_sdk::db::sqlx;

const BOOK: &str = "/dav/contacts/household/";
const SHOP: &str = "/dav/contacts/household/shop.vcf";
const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:shop\r\nN:Shop;;;;\r\nFN:Shop\r\nTEL:+12025550100\r\nEND:VCARD\r\n";
const VCARD: (&str, &str) = ("Content-Type", "text/vcard");
const THUNDERBIRD_CARD: &str = concat!(
    "BEGIN:VCARD\r\n",
    "VERSION:4.0\r\n",
    "N:Fromthunderbird;Milo;;;\r\n",
    "FN:Milo Fromthunderbird\r\n",
    "EMAIL;PREF=1:milo@example.test\r\n",
    "UID:78240b7e-aa41-4977-9263-0d18af96ac54\r\n",
    "END:VCARD\r\n",
);

fn card_3(uid: &str, name: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{uid}\r\nN:{name};;;;\r\nFN:{name}\r\nEND:VCARD\r\n")
}

fn card_4(uid: &str, name: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:4.0\r\nUID:{uid}\r\nN:{name};;;;\r\nFN:{name}\r\nEND:VCARD\r\n")
}

fn same_answer(one: &Reply, two: &Reply) {
    assert_eq!(one.status, two.status, "{} / {}", one.text, two.text);
    assert_eq!(one.text, two.text);
    let names = |reply: &Reply| reply.headers.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(one), names(two), "status {}", one.status);
    let volatile = ["date", "x-request-id", "ratelimit", "ratelimit-policy"];
    for (name, value) in &one.headers {
        if !volatile.contains(&name.as_str()) {
            assert_eq!(two.headers.get(name), Some(value), "{name}");
        }
    }
}

async fn card_count(f: &Fixture) -> i64 {
    let pool = f.admin_pool().await;
    let count = sqlx::query_scalar("SELECT count(*) FROM m_contacts.cards")
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    count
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
    // By name, so the later "Shop" comes before "Shop, Café".
    assert_eq!(first.body["items"][0]["href"], "z.vcf");
    let cursor = first.body["next_cursor"].as_str().unwrap();
    let next = format!("{LIST}?cursor={cursor}");
    let last = f.rest(&user, "GET", &next, None);
    assert_eq!(last.body["items"], page.body["items"]);
    assert!(last.body["next_cursor"].is_null());
    household::demote(&f, f.account).await;
    let denied = f.rest(&user, "GET", &next, None);
    assert_eq!(denied.status, 403);
    assert_eq!(call().tool_problem()["type"], denied.problem());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_number_parity() {
    const SCOPES: &str = "core:read core:write contacts:read contacts:write";
    let f = Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let second = f.other_member_token(READ, "/api").await;
    let [shared, _] = household::books(&f, &(user.clone(), agent.clone()));
    let create = || {
        f.rest_with_idempotency(
            &user,
            "POST",
            LIST,
            Some(json!({"book":shared,"name":"Shop, West","phone":"+1 202 555 0100"})),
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
        &json!({"book":shared,"name":"School","phone":"123"}),
    );
    let change = json!({"href":other.structured()["href"],"revision":other.structured()["revision"],"phone":"456"});
    assert_eq!(
        f.rest(&user, "PUT", &path, Some(change)).body["phone"],
        "456"
    );
    household::demote(&f, f.account).await;
    assert_eq!(create().status, 403);
    assert_eq!(correct().tool_problem()["status"], 403);
    assert_eq!(f.rest(&user, "PUT", &path, Some(edit)).status, 403);
    assert_eq!(
        f.mcp_call(
            &agent,
            "contacts_create_card",
            &json!({"book":shared,"name":"Denied","phone":"123"})
        )
        .tool_problem()["status"],
        403
    );
    f.stop().await;
}

fn create_both(phone: &Phone, path: &str, body: &str) -> (Reply, Reply) {
    let plain = phone.send("PUT", path, &[VCARD], body);
    let conditioned = phone.send("PUT", path, &[("If-None-Match", "*"), VCARD], body);
    same_answer(&plain, &conditioned);
    (plain, conditioned)
}

fn card_of(version: &str, uid: &str, name: &str) -> String {
    match version {
        "3.0" => card_3(uid, name),
        _ => card_4(uid, name),
    }
}

fn seeded(phone: &Phone, n: usize) -> (String, String, String, String) {
    let uid = format!("conditional-{n}");
    let path = format!("{BOOK}{uid}.vcf");
    let base = card_3(&uid, "Base");
    let made = phone.send("PUT", &path, &[("If-None-Match", "*"), VCARD], &base);
    assert_eq!(made.status, 201, "{}", made.text);
    let tag = made.headers["etag"].clone();
    (uid, path, tag, base)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thunderbird_adds_a_contact() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let path = format!("{BOOK}milo.vcf");
    let saved = phone.send("PUT", &path, &[VCARD], THUNDERBIRD_CARD);
    assert_eq!(saved.status, 201, "{}", saved.text);

    let stored = phone.send("GET", &path, &[], "");
    assert_eq!(stored.status, 200);
    assert!(
        stored.text.starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\n"),
        "{}",
        stored.text
    );
    assert!(!stored.text.contains("VERSION:4.0"), "{}", stored.text);
    assert!(
        stored
            .text
            .contains("\r\nUID:78240b7e-aa41-4977-9263-0d18af96ac54\r\n"),
        "{}",
        stored.text
    );

    let user = f.token("user", READ, "/api", f.home);
    let agent = f.token("agent", READ, "/mcp", f.home);
    let page = f.rest(&user, "GET", LIST, None);
    assert_eq!(page.status, 200, "{}", page.text);
    let items = page.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", page.text);
    assert_eq!(items[0]["name"], "Milo Fromthunderbird");
    assert_eq!(items[0]["emails"], json!(["milo@example.test"]));
    let called = f.mcp_call(&agent, "contacts_list_cards", &json!({}));
    assert_eq!(called.structured(), &page.body, "{}", called.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_converted_card_has_no_etag() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let path = format!("{BOOK}converted.vcf");
    let saved = phone.send("PUT", &path, &[VCARD], THUNDERBIRD_CARD);
    assert_eq!(saved.status, 201, "{}", saved.text);
    assert!(!saved.headers.contains_key("etag"), "{:?}", saved.headers);
    let stored = phone.send("GET", &path, &[], "");
    assert_eq!(stored.status, 200);
    assert!(stored.headers.contains_key("etag"), "{:?}", stored.headers);

    let exact = format!("{BOOK}exact.vcf");
    let card = card_3("exact-uid", "Exact");
    let made = phone.send("PUT", &exact, &[VCARD], &card);
    assert_eq!(made.status, 201, "{}", made.text);
    let tag = made
        .headers
        .get("etag")
        .expect("exact bytes keep their ETag");
    let got = phone.send("GET", &exact, &[], "");
    assert_eq!(got.text, card);
    assert_eq!(got.headers.get("etag"), Some(tag));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_existing_card_changes_without_a_condition() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let path = format!("{BOOK}exists.vcf");
    let card = card_3("exists-uid", "Exists");
    let created = phone.send("PUT", &path, &[("If-None-Match", "*"), VCARD], &card);
    assert_eq!(created.status, 201, "{}", created.text);

    let changed = card_3("exists-uid", "Changed");
    let put = phone.send("PUT", &path, &[VCARD], &changed);
    assert_eq!(put.status, 204, "{}", put.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, changed);
    let delete = phone.send("DELETE", &path, &[], "");
    assert_eq!(delete.status, 204, "{}", delete.text);
    assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_uid_elsewhere_stays_refused() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let path = format!("{BOOK}one.vcf");
    let card = card_3("same-uid", "First");
    let made = phone.send("PUT", &path, &[("If-None-Match", "*"), VCARD], &card);
    assert_eq!(made.status, 201, "{}", made.text);

    for (name, body) in [
        ("two.vcf", card_3("same-uid", "Second")),
        ("three.vcf", card_4("same-uid", "Third")),
    ] {
        let target = format!("{BOOK}{name}");
        let refused = phone.send("PUT", &target, &[VCARD], &body);
        assert_eq!(refused.status, 403, "{}", refused.text);
        assert!(refused.text.contains("no-uid-conflict"), "{}", refused.text);
        assert!(
            refused.text.contains(&format!("<D:href>{path}</D:href>")),
            "{}",
            refused.text
        );
        assert_eq!(phone.send("GET", &target, &[], "").status, 404);
    }
    assert_eq!(phone.card("one.vcf"), card);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn conditional_writes_answer_as_before() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let stale = "\"019f0000-0000-7000-8000-000000000001\"";
    let mut seq = 0;

    for version in ["3.0", "4.0"] {
        let mut next = || {
            seq += 1;
            seeded(&phone, seq)
        };
        // Current.
        let (uid, path, tag, base) = next();
        let body = card_of(version, &uid, "Edited");
        let reply = phone.send("PUT", &path, &[("If-Match", tag.as_str()), VCARD], &body);
        if version == "3.0" {
            assert_eq!(reply.status, 204, "{}", reply.text);
            let new_tag = reply.headers.get("etag").expect("204 has an ETag");
            assert_ne!(new_tag, &tag);
            assert_eq!(phone.send("GET", &path, &[], "").text, body);
        } else {
            assert_eq!(reply.status, 403, "{}", reply.text);
            assert!(
                reply.text.contains("<C:supported-address-data/>"),
                "{}",
                reply.text
            );
            assert!(!reply.headers.contains_key("etag"));
            assert_eq!(phone.send("GET", &path, &[], "").text, base);
        }
        // Old.
        let (uid, path, _tag, base) = next();
        let body = card_of(version, &uid, "Edited");
        let reply = phone.send("PUT", &path, &[("If-Match", stale), VCARD], &body);
        assert_eq!(reply.status, 412, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        // Wildcards.
        let (uid, path, _tag, base) = next();
        let body = card_of(version, &uid, "Edited");
        let reply = phone.send("PUT", &path, &[("If-Match", "*"), VCARD], &body);
        assert_eq!(reply.status, 428, "{version} {}", reply.text);
        assert_eq!(reply.text, "");
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        let (uid, path, _tag, base) = next();
        let body = card_of(version, &uid, "Edited");
        let reply = phone.send("PUT", &path, &[("If-None-Match", "*"), VCARD], &body);
        assert_eq!(reply.status, 412, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        // Repeated.
        let (uid, path, tag, base) = next();
        let body = card_of(version, &uid, "Edited");
        let headers = [
            ("If-Match", tag.as_str()),
            ("If-Match", tag.as_str()),
            VCARD,
        ];
        let reply = phone.send("PUT", &path, &headers, &body);
        assert_eq!(reply.status, 428, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        // Unreadable.
        let (uid, path, _tag, base) = next();
        let body = card_of(version, &uid, "Edited");
        let reply = phone.send("PUT", &path, &[("If-Match", "not an etag"), VCARD], &body);
        assert_eq!(reply.status, 428, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn creating_without_a_condition_is_denied_like_with_one() {
    const SCOPES: &str = "core:read core:write contacts:read contacts:write";
    let f = enabled().await;
    let before = card_count(&f).await;

    let guest = f.new_member().await;
    let phone = Phone::new(&f, guest).await;
    set_role(&f, guest, "guest").await;
    let path = format!("{BOOK}guest.vcf");
    let (plain, _) = create_both(&phone, &path, &card_3("guest-uid", "Guest"));
    assert_eq!(plain.status, 403, "{}", plain.text);

    let former = f.new_member().await;
    let phone = Phone::new(&f, former).await;
    f.leave_home(former).await;
    let path = format!("{BOOK}former.vcf");
    let (plain, _) = create_both(&phone, &path, &card_3("former-uid", "Former"));
    assert!(matches!(plain.status, 401 | 403), "{}", plain.status);

    let no_read = Phone::allowed(&f, f.account, &["contacts:write"]).await;
    let path = format!("{BOOK}no-read.vcf");
    let (plain, _) = create_both(&no_read, &path, &card_3("no-read-uid", "No read"));
    assert_eq!(plain.status, 403);

    let no_write = Phone::allowed(&f, f.account, &["contacts:read"]).await;
    let path = format!("{BOOK}no-write.vcf");
    let (plain, _) = create_both(&no_write, &path, &card_3("no-write-uid", "No write"));
    assert_eq!(plain.status, 403);

    let owner = f.token("user", SCOPES, "/api", f.home);
    let made = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/contacts/v1/books",
        Some(json!({"name": "Read only"})),
        "make-book",
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let book = made.body["id"].as_str().unwrap().to_owned();
    let viewer = f.new_member().await;
    f.approve_account(viewer).await;
    let shared = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": book,
            "subject": format!("stube:core:account:{}", viewer.uuid()),
            "role": "viewer",
        })),
        "share-viewer",
    );
    assert!(shared.status < 300, "{}", shared.text);
    let viewer_phone = Phone::new(&f, viewer).await;
    let local = book.rsplit(':').next().unwrap();
    let path = format!("/dav/contacts/{local}/viewer.vcf");
    let (plain, _) = create_both(&viewer_phone, &path, &card_3("viewer-uid", "Viewer"));
    assert_eq!(plain.status, 403, "{}", plain.text);

    f.join_other().await;
    let away = f.token("user", SCOPES, "/api", f.other);
    let body = card_3("away-uid", "Away");
    let path = format!("/dav/contacts/{local}/away.vcf");
    let send = |headers: &[(&str, &str)]| {
        let mut all = vec![
            ("Authorization".to_owned(), format!("Bearer {away}")),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        );
        parity::request(&f.addr, "PUT", &path, &all, Some(&body))
    };
    let plain = send(&[VCARD]);
    let conditioned = send(&[("If-None-Match", "*"), VCARD]);
    same_answer(&plain, &conditioned);
    assert_eq!(plain.status, 404, "{}", plain.text);

    assert_eq!(card_count(&f).await, before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_creations_at_once_keep_one() {
    use std::sync::{Arc, Barrier};
    let f = enabled().await;
    let phone = Arc::new(Phone::new(&f, f.account).await);
    let path = format!("{BOOK}race.vcf");
    let first = card_3("race-one", "First");
    let second = card_3("race-two", "Second");
    let barrier = Arc::new(Barrier::new(2));
    let send = |card: String| {
        let phone = Arc::clone(&phone);
        let barrier = Arc::clone(&barrier);
        let path = path.clone();
        async move {
            tokio::task::spawn_blocking(move || {
                barrier.wait();
                phone.send("PUT", &path, &[VCARD], &card)
            })
            .await
            .unwrap()
        }
    };
    let (one, two) = tokio::join!(send(first.clone()), send(second.clone()));
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 403], "{} / {}", one.text, two.text);
    let refused = if one.status == 403 { &one } else { &two };
    assert!(refused.text.contains("no-uid-conflict"), "{}", refused.text);
    let stored = if one.status == 201 { first } else { second };
    assert_eq!(phone.card("race.vcf"), stored);
    assert_eq!(card_count(&f).await, 1);
    f.stop().await;
}
