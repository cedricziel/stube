//! `CardDAV` writes without a condition replace or delete a contact and keep the version before.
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
#[path = "common/contacts_people.rs"]
#[expect(dead_code, reason = "each test uses the people it needs")]
mod people;

use household::{BOOK, CARDS, PHONE_A, Phone, demote, enabled};
use parity::{Fixture, Reply};
use people::{Person, at, last};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use tokio::time::{Duration, Instant, sleep};
use uuid::Uuid;

const VCARD: (&str, &str) = ("Content-Type", "text/vcard");
const SHARES: &str = "/api/v1/shares";
const BEFORE_THUNDERBIRD: &str = include_str!("data/contacts/ada-before-thunderbird.vcf");
const SENT_BY_THUNDERBIRD: &str = include_str!("data/contacts/ada-tb-sent.vcf");

#[derive(Debug, Clone)]
struct CardRow {
    id: Option<Uuid>,
    uid: String,
    etag: Uuid,
    payload: String,
    revision: i64,
}

type CardTuple = (Option<Uuid>, String, Uuid, String, i64);

#[derive(Debug, Clone)]
struct KeptRow {
    card_id: Option<Uuid>,
    href: String,
    uid: String,
    payload: String,
    summary_name: Option<String>,
    revision: i64,
    reason: String,
}

type KeptTuple = (
    Option<Uuid>,
    String,
    String,
    String,
    Option<String>,
    i64,
    String,
);

fn card_from_tuple(row: CardTuple) -> CardRow {
    CardRow {
        id: row.0,
        uid: row.1,
        etag: row.2,
        payload: row.3,
        revision: row.4,
    }
}

fn kept_from_tuple(row: KeptTuple) -> KeptRow {
    KeptRow {
        card_id: row.0,
        href: row.1,
        uid: row.2,
        payload: row.3,
        summary_name: row.4,
        revision: row.5,
        reason: row.6,
    }
}

async fn card_row(f: &Fixture, href: &str, book: Option<Uuid>) -> Option<CardRow> {
    let pool = f.admin_pool().await;
    let row: Option<CardTuple> = sqlx::query_as(
        "SELECT id,uid,etag,payload,revision
         FROM m_contacts.cards
         WHERE href=$1 AND book_id IS NOT DISTINCT FROM $2",
    )
    .bind(href)
    .bind(book)
    .fetch_optional(&pool)
    .await
    .unwrap();
    pool.close().await;
    row.map(card_from_tuple)
}

async fn kept_rows(f: &Fixture) -> Vec<KeptRow> {
    let pool = f.admin_pool().await;
    let rows: Vec<KeptTuple> = sqlx::query_as(
        "SELECT card_id,href,uid,payload,summary->>'name',revision,reason
         FROM m_contacts.kept_cards ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows.into_iter().map(kept_from_tuple).collect()
}

async fn kept_for(f: &Fixture, href: &str) -> Vec<KeptRow> {
    kept_rows(f)
        .await
        .into_iter()
        .filter(|row| row.href == href)
        .collect()
}

async fn kept_count(f: &Fixture) -> i64 {
    let pool = f.admin_pool().await;
    let count = sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards")
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    count
}

async fn cards_in(f: &Fixture, book: Option<Uuid>) -> i64 {
    let pool = f.admin_pool().await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM m_contacts.cards WHERE book_id IS NOT DISTINCT FROM $1",
    )
    .bind(book)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    count
}

fn card_3(uid: &str, name: &str) -> String {
    card_3_with(uid, name, "")
}

fn card_3_with(uid: &str, name: &str, lines: &str) -> String {
    format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{uid}\r\nN:{name};;;;\r\nFN:{name}\r\n{lines}END:VCARD\r\n"
    )
}

fn card_4(uid: &str, name: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:4.0\r\nUID:{uid}\r\nN:{name};;;;\r\nFN:{name}\r\nEND:VCARD\r\n")
}

fn create_dav(phone: &Phone, path: &str, card: &str) -> String {
    let saved = phone.send("PUT", path, &[("If-None-Match", "*"), VCARD], card);
    assert_eq!(saved.status, 201, "{}", saved.text);
    saved.headers["etag"].trim_matches('"').to_owned()
}

fn put_without_condition(phone: &Phone, path: &str, card: &str) -> Reply {
    phone.send("PUT", path, &[VCARD], card)
}

fn delete_without_condition(phone: &Phone, path: &str) -> Reply {
    phone.send("DELETE", path, &[], "")
}

fn quoted(uuid: Uuid) -> String {
    format!("\"{uuid}\"")
}

fn assert_same_answer(one: &Reply, two: &Reply) {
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

async fn wait_for_search_id(f: &Fixture, token: &str, query: &str, global: &str) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        let items = found.body["items"].as_array().unwrap();
        if items.iter().any(|item| item["id"] == global) {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

/// Checks that the phone, REST, MCP and the sync listing show this stored version.
async fn assert_new_version_on_surfaces(
    f: &Fixture,
    who: &Person,
    folder: &str,
    book: &str,
    href: &str,
    row: &CardRow,
    query: &str,
) -> Value {
    let path = format!("{folder}{href}");
    let read = who.phone.send("GET", &path, &[], "");
    assert_eq!(read.status, 200, "{}", read.text);
    assert_eq!(read.text, row.payload);
    let etag = quoted(row.etag);
    assert_eq!(read.headers.get("etag"), Some(&etag), "{:?}", read.headers);

    let rest = who.send(f, "GET", &at(href, book), "", &Value::Null);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let tool = who.tool(f, "get_card", &json!({"book": book, "card": href}));
    assert_eq!(tool.structured(), &rest.body, "{}", tool.text);

    let listing = who.phone.send("PROPFIND", folder, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207, "{}", listing.text);
    let position = listing
        .text
        .find(&format!("<D:href>{path}</D:href>"))
        .unwrap();
    let block = &listing.text[position..];
    let end = block.find("</D:response>").unwrap_or(block.len());
    let xml_etag = etag.replace('"', "&quot;");
    assert!(
        block[..end].contains(&format!("<D:getetag>{xml_etag}</D:getetag>")),
        "{}",
        listing.text
    );

    let global = format!("stube:contacts:card:{}", row.id.unwrap());
    wait_for_search_id(f, &who.rest, query, &global).await;
    rest.body
}

fn assert_semicolon_parts(contact: &Value) {
    assert_eq!(contact["name"], "Ada; Marie Example");
    assert_eq!(contact["last_name"], "Example");
    assert_eq!(contact["first_name"], "Ada; Marie");
    assert_eq!(contact["middle_name"], "");
    assert_eq!(contact["notes"], "Tea; first, second");
    let address = &contact["addresses"][0];
    assert_eq!(address["po_box"], "");
    assert_eq!(address["extended"], "");
    assert_eq!(address["street"], "Street 1; Flat 2");
    assert_eq!(address["city"], "Town");
    assert_eq!(address["region"], "Region");
    assert_eq!(address["postal_code"], "12345");
    assert_eq!(address["country"], "Germany");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thunderbird_changes_a_contact() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}ada.vcf");
    let before = card_row(&f, "ada.vcf", None).await;
    assert!(before.is_none());
    create_dav(&anna.phone, &path, BEFORE_THUNDERBIRD);
    let old = card_row(&f, "ada.vcf", None).await.unwrap();

    let reply = put_without_condition(&anna.phone, &path, SENT_BY_THUNDERBIRD);
    assert_eq!(reply.status, 204, "{}", reply.text);
    assert!(
        !reply.headers.contains_key("etag"),
        "stored text differs from the sent bytes: {:?}",
        reply.headers
    );

    let expected = SENT_BY_THUNDERBIRD.replace(r"\\;", r"\;");
    let stored = anna.phone.send("GET", &path, &[], "").text;
    assert_eq!(stored, expected);
    let photo_before = stube_contacts::Card::parse(BEFORE_THUNDERBIRD)
        .unwrap()
        .photo()
        .unwrap()
        .bytes;
    let photo_after = stube_contacts::Card::parse(&stored)
        .unwrap()
        .photo()
        .unwrap()
        .bytes;
    assert_eq!(photo_after, photo_before);
    assert!(stored.contains("ITEM1.X-ABLABEL:Allotment shed\r\n"));

    let row = card_row(&f, "ada.vcf", None).await.unwrap();
    assert_eq!(row.payload, expected);
    assert!(row.revision > old.revision);
    let kept = kept_for(&f, "ada.vcf").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, BEFORE_THUNDERBIRD);
    assert_eq!(kept[0].revision, old.revision);

    let body =
        assert_new_version_on_surfaces(&f, &anna, BOOK, &shared, "ada.vcf", &row, "countess").await;
    assert_eq!(body["contact"]["name"], "Dr. Ada Marie Example");
    assert!(
        body["contact"]["phones"]
            .as_array()
            .unwrap()
            .iter()
            .any(|phone| phone["value"] == "+49 30 4471004" && phone["label"] == "Allotment shed"),
        "{}",
        body
    );
    assert!(
        body["contact"]["extras"]
            .as_array()
            .unwrap()
            .iter()
            .any(|extra| extra["kind"] == "nickname" && extra["value"] == "Countess"),
        "{}",
        body
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_lines_survive_a_4_0_edit() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}unknown.vcf");
    let original = card_3_with(
        "unknown-4-0",
        "Ada Example",
        concat!(
            "TEL;TYPE=CELL:+49 170 4471001\r\n",
            "ITEM1.TEL:+49 30 4471004\r\n",
            "ITEM1.X-ABLABEL:Allotment shed\r\n",
            "X-SOCIALPROFILE;TYPE=mastodon:https://social.example.test/@ada\r\n",
            "X-PHONETIC-FIRST-NAME:Ay-da\r\n",
            "X-RETEST-SHOE-SIZE;X-UNIT=EU:39\r\n",
            "NOTE:Coffee\\, tea\\; cake\r\n",
        ),
    );
    create_dav(&anna.phone, &path, &original);
    let old = card_row(&f, "unknown.vcf", None).await.unwrap();
    let edit = concat!(
        "BEGIN:VCARD\r\n",
        "VERSION:4.0\r\n",
        "UID:unknown-4-0\r\n",
        "N:Example;Ada;Marie;;\r\n",
        "FN:Ada Changed\r\n",
        "TEL;TYPE=\"cell\";PREF=1:+49 170 4471999\r\n",
        "ITEM1.TEL:+49 30 4471004\r\n",
        "ITEM1.X-ABLABEL:Allotment shed\r\n",
        "EMAIL;TYPE=work:ada@example.test\r\n",
        "X-SOCIALPROFILE;TYPE=mastodon:https://social.example.test/@ada\r\n",
        "X-PHONETIC-FIRST-NAME:Ay-da\r\n",
        "X-RETEST-SHOE-SIZE;X-UNIT=EU:39\r\n",
        "NOTE:Coffee\\, tea\\; cake\r\n",
        "END:VCARD\r\n",
    );

    let reply = put_without_condition(&anna.phone, &path, edit);
    assert_eq!(reply.status, 204, "{}", reply.text);
    assert!(
        !reply.headers.contains_key("etag"),
        "a converted card has no ETag: {:?}",
        reply.headers
    );

    let stored = anna.phone.send("GET", &path, &[], "").text;
    assert!(
        stored.starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\n"),
        "{}",
        stored
    );
    assert!(!stored.contains("VERSION:4.0"), "{}", stored);
    for line in [
        "ITEM1.TEL:+49 30 4471004\r\n",
        "ITEM1.X-ABLABEL:Allotment shed\r\n",
        "X-SOCIALPROFILE;TYPE=mastodon:https://social.example.test/@ada\r\n",
        "X-PHONETIC-FIRST-NAME:Ay-da\r\n",
        "X-RETEST-SHOE-SIZE;X-UNIT=EU:39\r\n",
        "NOTE:Coffee\\, tea\\; cake\r\n",
    ] {
        assert!(stored.contains(line), "missing {line:?} in {stored}");
    }
    assert!(
        stored.contains("FN:Ada Changed\r\n"),
        "the 4.0 name replaces the old one: {stored}"
    );
    assert!(
        stored.contains("TEL;TYPE=cell;TYPE=pref:+49 170 4471999\r\n"),
        "{}",
        stored
    );

    let row = card_row(&f, "unknown.vcf", None).await.unwrap();
    assert_eq!(row.uid, "unknown-4-0");
    assert!(row.revision > old.revision);
    let kept = kept_for(&f, "unknown.vcf").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, original);
    assert_eq!(kept[0].revision, old.revision);

    let body =
        assert_new_version_on_surfaces(&f, &anna, BOOK, &shared, "unknown.vcf", &row, "changed")
            .await;
    assert_eq!(body["contact"]["name"], "Ada Changed");
    assert!(
        body["contact"]["phones"]
            .as_array()
            .unwrap()
            .iter()
            .any(|phone| phone["value"] == "+49 170 4471999"),
        "{}",
        body
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_offline_edit_keeps_the_newer_version() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}offline.vcf");
    let original = card_3_with("offline-card", "Offline Example", "NICKNAME:Old\r\n");
    create_dav(&anna.phone, &path, &original);
    let old = card_row(&f, "offline.vcf", None).await.unwrap();
    let web = anna.send(
        &f,
        "PATCH",
        &at("offline.vcf", &shared),
        &old.etag.to_string(),
        &json!({"job_title": "Changed on web"}),
    );
    assert_eq!(web.status, 200, "{}", web.text);
    let newer = card_row(&f, "offline.vcf", None).await.unwrap();
    assert!(newer.revision > old.revision);
    assert!(newer.payload.contains("TITLE:Changed on web\r\n"));

    let offline = card_3_with("offline-card", "Offline Renamed", "NICKNAME:Offline\r\n");
    let reply = put_without_condition(&anna.phone, &path, &offline);
    assert_eq!(reply.status, 204, "{}", reply.text);
    assert!(
        reply.headers.contains_key("etag"),
        "same bytes get the new ETag: {:?}",
        reply.headers
    );
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, offline);
    let current = card_row(&f, "offline.vcf", None).await.unwrap();
    assert_eq!(current.payload, offline);
    assert!(current.revision > newer.revision);
    let kept = kept_for(&f, "offline.vcf").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, newer.payload);
    assert_eq!(kept[0].revision, newer.revision);
    assert_eq!(kept[0].card_id, newer.id);
    assert_eq!(kept[0].summary_name.as_deref(), Some("Offline Example"));

    assert_new_version_on_surfaces(&f, &anna, BOOK, &shared, "offline.vcf", &current, "renamed")
        .await;
    assert_eq!(
        anna.send(
            &f,
            "GET",
            &format!("{CARDS}?book={shared}"),
            "",
            &Value::Null
        )
        .body["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_edit_twice_keeps_one() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}twice.vcf");
    let original = card_3("twice-card", "Original");
    create_dav(&anna.phone, &path, &original);
    let before = card_row(&f, "twice.vcf", None).await.unwrap();
    let edit = card_3_with(
        "twice-card",
        "Edited",
        "TEL;TYPE=CELL:+1 202 555 0100\r\nNOTE:Twice\\; once\r\n",
    );

    let first = put_without_condition(&anna.phone, &path, &edit);
    assert_eq!(first.status, 204, "{}", first.text);
    assert!(first.headers.contains_key("etag"));
    let after = card_row(&f, "twice.vcf", None).await.unwrap();
    assert_eq!(after.payload, edit);
    assert_eq!(first.headers["etag"], quoted(after.etag));
    assert_eq!(kept_count(&f).await, 1);
    let kept = kept_for(&f, "twice.vcf").await;
    assert_eq!(kept[0].payload, original);
    assert_eq!(kept[0].revision, before.revision);

    let again = put_without_condition(&anna.phone, &path, &edit);
    assert_eq!(again.status, 204, "{}", again.text);
    assert_eq!(again.headers.get("etag"), Some(&quoted(after.etag)));
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, edit);
    let same = card_row(&f, "twice.vcf", None).await.unwrap();
    assert_eq!(same.etag, after.etag);
    assert_eq!(same.revision, after.revision);
    assert_eq!(same.payload, after.payload);
    assert_eq!(kept_count(&f).await, 1);
    assert_new_version_on_surfaces(&f, &anna, BOOK, &shared, "twice.vcf", &after, "edited").await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn semicolon_in_a_note_stays() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}semicolon.vcf");
    let initial = concat!(
        "BEGIN:VCARD\r\n",
        "VERSION:3.0\r\n",
        "UID:semicolon-card\r\n",
        "FN:Ada\\; Marie Example\r\n",
        "N:Example;Ada\\; Marie;;;\r\n",
        "NOTE:Tea\\; first\\, second\r\n",
        "ADR;TYPE=HOME:;;Street 1\\; Flat 2;Town;Region;12345;Germany\r\n",
        "END:VCARD\r\n",
    );
    create_dav(&anna.phone, &path, initial);
    let mut stored = initial.to_owned();
    for edit in 1..=3 {
        let expected = initial.replace(
            "END:VCARD\r\n",
            &format!("NICKNAME:Edit {edit}\r\nEND:VCARD\r\n"),
        );
        let sent = expected.replace(r"\;", r"\\;");
        assert!(sent.contains(r"\\;"), "{sent}");
        let reply = put_without_condition(&anna.phone, &path, &sent);
        assert_eq!(reply.status, 204, "{}", reply.text);
        assert!(
            !reply.headers.contains_key("etag"),
            "the repaired text differs from the sent bytes: {:?}",
            reply.headers
        );
        stored = anna.phone.send("GET", &path, &[], "").text;
        assert_eq!(stored, expected);
        assert!(!stored.contains(r"\\;"), "{}", stored);
        assert!(stored.contains("N:Example;Ada\\; Marie;;;\r\n"));
        assert!(
            stored.contains("ADR;TYPE=HOME:;;Street 1\\; Flat 2;Town;Region;12345;Germany\r\n")
        );
        let rest = anna.send(&f, "GET", &at("semicolon.vcf", &shared), "", &Value::Null);
        assert_eq!(rest.status, 200, "{}", rest.text);
        assert_semicolon_parts(&rest.body["contact"]);
    }
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 3);
    for row in &rows {
        assert_eq!(row.reason, "replaced");
        assert!(!row.payload.contains(r"\\;"), "{}", row.payload);
        assert!(row.payload.contains(r"\;"), "{}", row.payload);
    }
    assert_eq!(
        rows[2].payload,
        stored.replace("NICKNAME:Edit 3\r\n", "NICKNAME:Edit 2\r\n")
    );

    let doubled_path = format!("{BOOK}double.vcf");
    let doubled = concat!(
        "BEGIN:VCARD\r\n",
        "VERSION:3.0\r\n",
        "UID:double-card\r\n",
        "FN:Double Backslash\r\n",
        "N:Backslash;;;;\r\n",
        "NOTE:Keep\\\\; two\r\n",
        "END:VCARD\r\n",
    );
    create_dav(&anna.phone, &doubled_path, doubled);
    let edited = concat!(
        "BEGIN:VCARD\r\n",
        "VERSION:3.0\r\n",
        "UID:double-card\r\n",
        "FN:Double Backslash Changed\r\n",
        "N:Backslash;;;;\r\n",
        "NOTE:Keep\\\\; two\r\n",
        "END:VCARD\r\n",
    );
    let reply = put_without_condition(&anna.phone, &doubled_path, edited);
    assert_eq!(reply.status, 204, "{}", reply.text);
    assert!(reply.headers.contains_key("etag"));
    let left_alone = anna.phone.send("GET", &doubled_path, &[], "").text;
    assert_eq!(left_alone, edited);
    assert!(left_alone.contains(r"\\;"), "{left_alone}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_without_a_condition() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}gone.vcf");
    let card = card_3("gone-card", "Gone Person");
    create_dav(&anna.phone, &path, &card);
    let before = card_row(&f, "gone.vcf", None).await.unwrap();

    let deleted = delete_without_condition(&anna.phone, &path);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(anna.phone.send("GET", &path, &[], "").status, 404);
    assert!(card_row(&f, "gone.vcf", None).await.is_none());
    let kept = kept_for(&f, "gone.vcf").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "deleted");
    assert_eq!(kept[0].payload, before.payload);
    assert_eq!(kept[0].card_id, before.id);
    assert_eq!(kept[0].href, "gone.vcf");
    assert_eq!(kept[0].uid, "gone-card");
    assert!(kept[0].revision > before.revision);
    assert_eq!(kept[0].summary_name.as_deref(), Some("Gone Person"));
    let rest = anna.send(
        &f,
        "GET",
        &format!("{CARDS}?book={shared}"),
        "",
        &Value::Null,
    );
    assert_eq!(rest.body["items"], json!([]));
    let listing = anna
        .phone
        .send("PROPFIND", BOOK, &[("Depth", "1")], "")
        .text;
    assert!(!listing.contains("gone.vcf"), "{listing}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_after_it_was_deleted() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}back.vcf");
    let newest = card_3("back-card", "Newest Name");
    create_dav(&anna.phone, &path, &newest);
    assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);

    // The older copy arrives after the deletion. What was deleted stays in reach.
    let older = card_3("back-card", "Older Name");
    let reply = put_without_condition(&anna.phone, &path, &older);
    assert_eq!(reply.status, 201, "{}", reply.text);
    let rows = listed(&f, &anna, &shared);
    let items = rows.as_array().unwrap();
    assert_eq!(items.len(), 1, "{rows}");
    assert_eq!(items[0]["name"], "Newest Name");
    assert_eq!(items[0]["reason"], "replaced");

    let deletion = items[0]["id"].as_str().unwrap();
    let restored = f.rest_with_headers(
        &anna.rest,
        "POST",
        &format!(
            "/api/contacts/v1/books/{}/deletions/{deletion}/restore",
            last(&shared)
        ),
        &[
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ],
        None,
    );
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, newest);
    let kept = kept_for(&f, "back.vcf").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].payload, older);
    f.stop().await;
}

/// Writes a contact whose note has an escaped semicolon, deletes it and sends it once more as
/// Thunderbird does, with a second backslash. Returns what was deleted and what was sent.
fn deleted_with_semicolon(phone: &Phone, path: &str) -> (String, String) {
    let note = |text: &str| card_3_with("gone-card", "Gone", &format!("NOTE:{text}\r\n"));
    let deleted = note(r"Tea\; milk");
    create_dav(phone, path, &deleted);
    assert_eq!(delete_without_condition(phone, path).status, 204);
    (deleted, note(r"Tea\\; milk"))
}

fn assert_stored_as_sent(phone: &Phone, path: &str, sent: &str) {
    let reply = put_without_condition(phone, path, sent);
    assert_eq!(reply.status, 201, "{}", reply.text);
    assert!(reply.headers.contains_key("etag"), "{:?}", reply.headers);
    assert_eq!(phone.send("GET", path, &[], "").text, sent);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn semicolon_stays_after_a_deletion() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let path = format!("{BOOK}gone.vcf");
    let (deleted, sent) = deleted_with_semicolon(&anna.phone, &path);
    let reply = put_without_condition(&anna.phone, &path, &sent);
    assert_eq!(reply.status, 201, "{}", reply.text);
    assert!(
        !reply.headers.contains_key("etag"),
        "the repaired text differs from the sent bytes: {:?}",
        reply.headers
    );
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, deleted);

    // The last deletion decides, not an older one.
    let real = deleted.replace(r"Tea\;", r"C:\\; and\;");
    let etag = card_row(&f, "gone.vcf", None).await.unwrap().etag;
    let changed = anna
        .phone
        .send("PUT", &path, &[("If-Match", &quoted(etag)), VCARD], &real);
    assert_eq!(changed.status, 204, "{}", changed.text);
    assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);
    assert_stored_as_sent(&anna.phone, &path, &real);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_backslash_stays_in_a_new_contact() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    // Another contact that was deleted says nothing about this one.
    deleted_with_semicolon(&anna.phone, &format!("{BOOK}gone.vcf"));
    let new = card_3_with("new-card", "New", "NOTE:C:\\\\; and \\; more\r\n");
    assert_stored_as_sent(&anna.phone, &format!("{BOOK}new.vcf"), &new);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unseen_deletion_changes_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let club = anna.add(&f, "Club");
    let path = format!("{}gone.vcf", people::folder(&club));
    let (_, sent) = deleted_with_semicolon(&anna.phone, &path);

    // Who cannot write there gets the answer for a contact that never was there.
    let viewer = Person::new(&f, f.new_member().await).await;
    share(&anna, &f, &club, &viewer, "viewer");
    let outsider = Person::new(&f, f.new_member().await).await;
    let never = format!("{}never.vcf", people::folder(&club));
    for (who, status) in [(&viewer, 403), (&outsider, 404)] {
        let gone = put_without_condition(&who.phone, &path, &sent);
        assert_eq!(gone.status, status, "{}", gone.text);
        let other = card_3_with("never-card", "Never", "");
        assert_same_answer(&gone, &put_without_condition(&who.phone, &never, &other));
    }

    // An editor since after the deletion does not learn of it, also not by what is stored.
    let editor = Person::new(&f, f.new_member().await).await;
    share(&anna, &f, &club, &editor, "editor");
    assert_stored_as_sent(&editor.phone, &path, &sent);

    // Another book and another household have their own deletions.
    let shared_path = format!("{BOOK}gone.vcf");
    let (_, sent) = deleted_with_semicolon(&anna.phone, &shared_path);
    let second = anna.add(&f, "Second");
    let second_path = format!("{}gone.vcf", people::folder(&second));
    assert_stored_as_sent(&anna.phone, &second_path, &sent);
    f.join_other().await;
    let away = f.token(
        "user",
        "core:read core:write contacts:read contacts:write",
        "/api",
        f.other,
    );
    let put = bearer_dav(&f, &away, "PUT", &shared_path, &[VCARD], &sent);
    assert_eq!(put.status, 201, "{}", put.text);
    assert!(put.headers.contains_key("etag"), "{:?}", put.headers);
    let read = bearer_dav(&f, &away, "GET", &shared_path, &[], "");
    assert_eq!(read.text, sent);
    f.stop().await;
}

/// What can come back, which REST and the assistant both say.
fn listed(f: &Fixture, who: &Person, book: &str) -> Value {
    let rest = who.send(
        f,
        "GET",
        &format!("/api/contacts/v1/books/{}/deletions", last(book)),
        "",
        &Value::Null,
    );
    assert_eq!(rest.status, 200, "{}", rest.text);
    let tool = who.tool(f, "list_deletions", &json!({"book": book}));
    assert_eq!(
        tool.structured()["items"],
        rest.body["items"],
        "{}",
        tool.text
    );
    rest.body["items"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_again_after_it_was_deleted() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}same.vcf");
    let text = card_3("same-card", "Same");
    create_dav(&anna.phone, &path, &text);
    assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);
    let reply = put_without_condition(&anna.phone, &path, &text);
    assert_eq!(reply.status, 201, "{}", reply.text);
    // Both say the same, so there is nothing to bring back.
    assert_eq!(listed(&f, &anna, &shared), json!([]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_versions_count_towards_the_limit() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let path = format!("{BOOK}often.vcf");
    for round in 0..22 {
        let text = card_3("often-card", &format!("Round {round}"));
        let reply = put_without_condition(&anna.phone, &path, &text);
        assert_eq!(reply.status, 201, "{}", reply.text);
        assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);
    }
    let reply = put_without_condition(&anna.phone, &path, &card_3("often-card", "Last"));
    assert_eq!(reply.status, 201, "{}", reply.text);
    let rows = listed(&f, &anna, &shared);
    let names: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["name"])
        .collect();
    assert_eq!(names.len(), 20, "{names:?}");
    assert_eq!(names[0], "Round 21");
    assert_eq!(names[19], "Round 2");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_of_nothing_is_404() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let path = format!("{BOOK}missing.vcf");
    let missing = delete_without_condition(&anna.phone, &path);
    assert_eq!(missing.status, 404, "{}", missing.text);
    assert_eq!(kept_count(&f).await, 0);

    let existing = format!("{BOOK}exists.vcf");
    create_dav(&anna.phone, &existing, &card_3("exists-card", "Exists"));
    let again = delete_without_condition(&anna.phone, &path);
    assert_eq!(again.status, 404, "{}", again.text);
    assert_eq!(kept_count(&f).await, 0);
    assert!(card_row(&f, "exists.vcf", None).await.is_some());

    assert_eq!(delete_without_condition(&anna.phone, &existing).status, 204);
    assert_eq!(kept_count(&f).await, 1);
    let twice = delete_without_condition(&anna.phone, &existing);
    assert_eq!(twice.status, 404, "{}", twice.text);
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn write_only_caller_learns_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let path = format!("{BOOK}ada.vcf");
    create_dav(&anna.phone, &path, &card_3("write-only", "Ada"));
    let before = card_row(&f, "ada.vcf", None).await.unwrap();
    let writer = Phone::allowed(&f, f.account, &["contacts:write"]).await;
    let missing = format!("{BOOK}nobody.vcf");
    let put_taken = put_without_condition(&writer, &path, &card_3("write-only", "Changed"));
    let put_missing = put_without_condition(&writer, &missing, &card_3("new", "New"));
    assert_same_answer(&put_taken, &put_missing);
    assert_eq!((put_taken.status, put_taken.text.as_str()), (403, ""));
    let delete_taken = delete_without_condition(&writer, &path);
    let delete_missing = delete_without_condition(&writer, &missing);
    assert_same_answer(&delete_taken, &delete_missing);
    assert_eq!((delete_taken.status, delete_taken.text.as_str()), (403, ""));
    let stored = anna.phone.send("GET", &path, &[], "").text;
    assert_eq!(stored, before.payload);
    let after = card_row(&f, "ada.vcf", None).await.unwrap();
    assert_eq!(after.etag, before.etag);
    assert_eq!(after.revision, before.revision);
    assert!(card_row(&f, "nobody.vcf", None).await.is_none());
    assert_eq!(cards_in(&f, None).await, 1);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_at_the_same_time() {
    use std::sync::Barrier;

    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let barrier = Barrier::new(2);
    for round in 1..=4 {
        let href = format!("race-{round}.vcf");
        let path = format!("{BOOK}{href}");
        let uid = format!("race-{round}");
        let base = card_3_with(&uid, "Race Start", "TEL;TYPE=CELL:+1 202 555 0100\r\n");
        create_dav(&anna.phone, &path, &base);
        let before = card_row(&f, &href, None).await.unwrap();
        let conditional_card =
            card_3_with(&uid, "Conditional", "TEL;TYPE=CELL:+1 202 555 0101\r\n");
        let plain_card = card_3_with(&uid, "Offline", "TEL;TYPE=CELL:+1 202 555 0102\r\n");
        let revision = quoted(before.etag);
        let (conditional, plain) = std::thread::scope(|scope| {
            let phone = &anna.phone;
            let barrier = &barrier;
            let path = &path;
            let revision = &revision;
            let conditional_card = &conditional_card;
            let plain_card = &plain_card;
            let conditional = scope.spawn(move || {
                barrier.wait();
                let headers = [("If-Match", revision.as_str()), VCARD];
                phone.send("PUT", path, &headers, conditional_card)
            });
            let plain = scope.spawn(move || {
                barrier.wait();
                let headers = [VCARD];
                phone.send("PUT", path, &headers, plain_card)
            });
            (conditional.join().unwrap(), plain.join().unwrap())
        });
        assert_eq!(plain.status, 204, "{}", plain.text);
        assert!(
            matches!(conditional.status, 204 | 412),
            "{} {}",
            conditional.status,
            conditional.text
        );
        let stored = card_row(&f, &href, None).await.unwrap();
        assert_eq!(stored.payload, plain_card);
        let kept = kept_for(&f, &href).await;
        assert_eq!(kept.len(), 1, "round {round}: {kept:?}");
        assert_eq!(kept[0].reason, "replaced");
        if conditional.status == 204 {
            assert_eq!(kept[0].payload, conditional_card);
            assert!(kept[0].revision > before.revision);
        } else {
            assert_eq!(kept[0].payload, base);
            assert_eq!(kept[0].revision, before.revision);
        }
    }
    f.stop().await;
}

fn share(anna: &Person, f: &Fixture, book: &str, who: &Person, role: &str) {
    let subject = format!("stube:core:account:{}", who.account.uuid());
    let made = anna.send(
        f,
        "POST",
        SHARES,
        "",
        &json!({"object": book, "subject": subject, "role": role}),
    );
    assert!(made.status < 300, "{}", made.text);
}

fn bearer_dav(
    f: &Fixture,
    token: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut all = vec![
        ("Authorization".to_owned(), format!("Bearer {token}")),
        ("Content-Length".to_owned(), body.len().to_string()),
    ];
    all.extend(
        headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    parity::request(&f.addr, method, path, &all, Some(body))
}

type DenialCase<'a> = (&'a str, &'a Phone, &'a str, &'a str, &'a str, Option<u16>);

fn assert_denied_cases(cases: &[DenialCase<'_>]) {
    for (name, phone, path, revision, card, status) in cases {
        let plain_put = put_without_condition(phone, path, card);
        let ordinary_put = phone.send("PUT", path, &[("If-Match", revision), VCARD], card);
        assert_same_answer(&plain_put, &ordinary_put);
        let plain_delete = delete_without_condition(phone, path);
        let ordinary_delete = phone.send("DELETE", path, &[("If-Match", revision)], "");
        assert_same_answer(&plain_delete, &ordinary_delete);
        if let Some(status) = status {
            assert_eq!(plain_put.status, *status, "{name} PUT: {}", plain_put.text);
            assert_eq!(
                plain_delete.status, *status,
                "{name} DELETE: {}",
                plain_delete.text
            );
        } else {
            assert!(
                matches!(plain_put.status, 401 | 403),
                "{name} PUT: {}",
                plain_put.text
            );
            assert!(
                matches!(plain_delete.status, 401 | 403),
                "{name} DELETE: {}",
                plain_delete.text
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn denied_changes() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared_path = format!("{BOOK}guarded.vcf");
    create_dav(&anna.phone, &shared_path, PHONE_A);
    let shared_before = card_row(&f, "guarded.vcf", None).await.unwrap();

    let club = anna.add(&f, "Club");
    let club_folder = people::folder(&club);
    let club_path = format!("{club_folder}club.vcf");
    create_dav(&anna.phone, &club_path, PHONE_A);
    let club_id = Uuid::parse_str(last(&club)).unwrap();
    let club_before = card_row(&f, "club.vcf", Some(club_id)).await.unwrap();

    let viewer = Person::new(&f, f.new_member().await).await;
    share(&anna, &f, &club, &viewer, "viewer");
    let outsider = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    demote(&f, guest.account).await;
    let former = Person::new(&f, f.new_member().await).await;
    f.leave_home(former.account).await;

    let shared_revision = quoted(shared_before.etag);
    let club_revision = quoted(club_before.etag);
    let club_changed = PHONE_A.replace("Ada", "Changed");
    let cases: [DenialCase<'_>; 4] = [
        (
            "viewer",
            &viewer.phone,
            &club_path,
            &club_revision,
            &club_changed,
            Some(403),
        ),
        (
            "no access",
            &outsider.phone,
            &club_path,
            &club_revision,
            &club_changed,
            Some(404),
        ),
        (
            "guest",
            &guest.phone,
            &shared_path,
            &shared_revision,
            PHONE_A,
            Some(403),
        ),
        (
            "former member",
            &former.phone,
            &shared_path,
            &shared_revision,
            PHONE_A,
            None,
        ),
    ];
    assert_denied_cases(&cases);

    // Another household sees its own otherwise unused address, as for a conditional write.
    f.join_other().await;
    let away = f.token(
        "user",
        "core:read core:write contacts:read contacts:write",
        "/api",
        f.other,
    );
    let away_club = format!("{club_folder}club.vcf");
    let plain_away = bearer_dav(&f, &away, "PUT", &away_club, &[VCARD], &club_changed);
    let ordinary_away = bearer_dav(
        &f,
        &away,
        "PUT",
        &away_club,
        &[("If-Match", club_revision.as_str()), VCARD],
        &club_changed,
    );
    assert_eq!(plain_away.status, 404, "{}", plain_away.text);
    assert_same_answer(&plain_away, &ordinary_away);
    let plain_away_delete = bearer_dav(&f, &away, "DELETE", &away_club, &[], "");
    assert_eq!(plain_away_delete.status, 404, "{}", plain_away_delete.text);
    let shared_after = card_row(&f, "guarded.vcf", None).await.unwrap();
    assert_eq!(shared_after.payload, shared_before.payload);
    assert_eq!(shared_after.etag, shared_before.etag);
    assert_eq!(shared_after.revision, shared_before.revision);
    let club_after = card_row(&f, "club.vcf", Some(club_id)).await.unwrap();
    assert_eq!(club_after.payload, club_before.payload);
    assert_eq!(club_after.etag, club_before.etag);
    assert_eq!(club_after.revision, club_before.revision);
    assert_eq!(kept_count(&f).await, 0);
    assert_eq!(cards_in(&f, None).await, 1);
    assert_eq!(cards_in(&f, Some(club_id)).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_uid_is_refused() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let one = format!("{BOOK}one.vcf");
    let two = format!("{BOOK}two.vcf");
    let first = card_3("uid-one", "First");
    let second = card_3("uid-two", "Second");
    create_dav(&anna.phone, &one, &first);
    create_dav(&anna.phone, &two, &second);
    let before_one = card_row(&f, "one.vcf", None).await.unwrap();
    let before_two = card_row(&f, "two.vcf", None).await.unwrap();

    let elsewhere = put_without_condition(&anna.phone, &one, &card_3("uid-two", "Taken"));
    assert_eq!(elsewhere.status, 403, "{}", elsewhere.text);
    assert!(
        elsewhere.text.contains("no-uid-conflict"),
        "{}",
        elsewhere.text
    );
    assert!(
        elsewhere.text.contains(&format!("<D:href>{two}</D:href>")),
        "{}",
        elsewhere.text
    );
    let new_uid = put_without_condition(&anna.phone, &one, &card_3("uid-new", "New UID"));
    assert_eq!(new_uid.status, 403, "{}", new_uid.text);
    assert!(new_uid.text.contains("no-uid-conflict"), "{}", new_uid.text);

    assert_eq!(
        card_row(&f, "one.vcf", None).await.unwrap().etag,
        before_one.etag
    );
    assert_eq!(
        card_row(&f, "two.vcf", None).await.unwrap().etag,
        before_two.etag
    );
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

const STALE_TAG: &str = "\"019f0000-0000-7000-8000-000000000001\"";

fn seed_conditional(
    phone: &Phone,
    sequence: &mut usize,
    prefix: &str,
) -> (String, String, String, String) {
    *sequence += 1;
    let uid = format!("{prefix}-{sequence}");
    let path = format!("{BOOK}{prefix}-{sequence}.vcf");
    let base = card_3(&uid, "Base");
    let made = phone.send("PUT", &path, &[("If-None-Match", "*"), VCARD], &base);
    assert_eq!(made.status, 201, "{}", made.text);
    let tag = made.headers["etag"].clone();
    (uid, path, tag, base)
}

async fn conditional_deletions_stay_as_before(f: &Fixture, phone: &Phone) {
    let mut sequence = 0;
    let (uid, path, tag, base) = seed_conditional(phone, &mut sequence, "deletion");
    let href = path.strip_prefix(BOOK).unwrap();
    let deleted = phone.send("DELETE", &path, &[("If-Match", tag.as_str())], "");
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    let kept = kept_for(f, href).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].payload, base);
    assert_eq!(kept[0].uid, uid);
    assert_eq!(kept[0].reason, "deleted");

    for (header, value, expected) in [
        ("If-Match", STALE_TAG, 412),
        ("If-Match", "*", 428),
        ("If-None-Match", "*", 428),
        ("If-Match", "not an etag", 428),
    ] {
        let (_uid, path, _tag, base) = seed_conditional(phone, &mut sequence, "deletion");
        let href = path.strip_prefix(BOOK).unwrap();
        let reply = phone.send("DELETE", &path, &[(header, value)], "");
        assert_eq!(reply.status, expected, "{header}: {value}: {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        assert!(kept_for(f, href).await.is_empty());
    }
    let (_uid, path, tag, base) = seed_conditional(phone, &mut sequence, "deletion");
    let reply = phone.send(
        "DELETE",
        &path,
        &[("If-Match", tag.as_str()), ("If-Match", tag.as_str())],
        "",
    );
    assert_eq!(reply.status, 428, "{}", reply.text);
    assert_eq!(phone.send("GET", &path, &[], "").text, base);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn conditions_answer_as_before() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let stale = STALE_TAG;
    let mut sequence = 0;
    let mut seeded = || seed_conditional(&phone, &mut sequence, "conditional");

    for version in ["3.0", "4.0"] {
        let body_of = |uid: &str| match version {
            "3.0" => card_3(uid, "Edited"),
            _ => card_4(uid, "Edited"),
        };
        // Current.
        let (uid, path, tag, base) = seeded();
        let body = body_of(&uid);
        let reply = phone.send("PUT", &path, &[("If-Match", tag.as_str()), VCARD], &body);
        if version == "3.0" {
            assert_eq!(reply.status, 204, "{}", reply.text);
            assert!(reply.headers.contains_key("etag"));
            assert_eq!(phone.send("GET", &path, &[], "").text, body);
        } else {
            assert_eq!(reply.status, 403, "{}", reply.text);
            assert!(reply.text.contains("<C:supported-address-data/>"));
            assert!(!reply.headers.contains_key("etag"));
            assert_eq!(phone.send("GET", &path, &[], "").text, base);
        }
        // Old.
        let (uid, path, _tag, base) = seeded();
        let reply = phone.send("PUT", &path, &[("If-Match", stale), VCARD], &body_of(&uid));
        assert_eq!(reply.status, 412, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        // Wildcards.
        let (uid, path, _tag, base) = seeded();
        let reply = phone.send("PUT", &path, &[("If-Match", "*"), VCARD], &body_of(&uid));
        assert_eq!(reply.status, 428, "{version} {}", reply.text);
        assert_eq!(reply.text, "");
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        let (uid, path, _tag, base) = seeded();
        let reply = phone.send(
            "PUT",
            &path,
            &[("If-None-Match", "*"), VCARD],
            &body_of(&uid),
        );
        assert_eq!(reply.status, 412, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        // Repeated.
        let (uid, path, tag, base) = seeded();
        let headers = [
            ("If-Match", tag.as_str()),
            ("If-Match", tag.as_str()),
            VCARD,
        ];
        let reply = phone.send("PUT", &path, &headers, &body_of(&uid));
        assert_eq!(reply.status, 428, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
        // Unreadable.
        let (uid, path, _tag, base) = seeded();
        let reply = phone.send(
            "PUT",
            &path,
            &[("If-Match", "not an etag"), VCARD],
            &body_of(&uid),
        );
        assert_eq!(reply.status, 428, "{version} {}", reply.text);
        assert_eq!(phone.send("GET", &path, &[], "").text, base);
    }

    // Deletions with a condition stay as before, and are kept.
    conditional_deletions_stay_as_before(&f, &phone).await;
    f.stop().await;
}

/// A long line is folded, and the fold can come between the backslashes and the semicolon.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn semicolon_at_a_fold_stays() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let shared = anna.book(&f, "shared");
    let note = |name: &str, text: &str| {
        card_3_with(
            "folded",
            "Folded",
            &format!("NICKNAME:{name}\r\nNOTE:{text}\r\n"),
        )
    };
    for (round, (stored, sent)) in [
        ("Tea\\\r\n ; milk", "Tea\\\\\r\n ; milk"),
        ("Tea\\; milk", "Tea\\\r\n \\; milk"),
        ("Tea\\; milk", "Tea\\\r\n \\\r\n ; milk"),
    ]
    .into_iter()
    .enumerate()
    {
        let href = format!("folded-{round}.vcf");
        let path = format!("{BOOK}{href}");
        create_dav(&anna.phone, &path, &note("Before", stored));
        let reply = put_without_condition(&anna.phone, &path, &note("After", sent));
        assert_eq!(reply.status, 204, "{}", reply.text);
        let read = anna.send(&f, "GET", &at(&href, &shared), "", &Value::Null);
        assert_eq!(read.body["contact"]["notes"], "Tea; milk", "round {round}");
        assert_eq!(delete_without_condition(&anna.phone, &path).status, 204);
    }

    // A real backslash before a semicolon is left alone at a fold, too.
    let path = format!("{BOOK}real.vcf");
    let real = note("Before", "C:\\\r\n \\; and \\; more");
    create_dav(&anna.phone, &path, &real);
    let edit = note("After", "C:\\\\; and \\; more");
    assert_eq!(put_without_condition(&anna.phone, &path, &edit).status, 204);
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, edit);
    f.stop().await;
}
