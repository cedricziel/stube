//! Listing and restoring deleted contacts, over REST and through an assistant.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "only the birthday test reads the calendar")]
mod calendar;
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

use household::{BOOK, BOOKS, CARDS, PHONE_A, PHONE_B, Phone, enabled};
use parity::{Fixture, Reply};
use people::{Person, key, last, shape, text, two};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use tokio::time::{Duration, Instant, sleep};
use uuid::Uuid;

const SHARES: &str = "/api/v1/shares";
const SCOPES: &str = "core:read core:write contacts:read contacts:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const FULL: &str = "urn:stube:problem:insufficient-storage";
const PRIVATE: &str = "/dav/contacts/private/";
const APRIL: [(&str, &str); 3] = [
    ("from", "2027-04-01"),
    ("to", "2027-05-01"),
    ("time_zone", "Europe/Berlin"),
];

#[derive(Debug)]
struct KeptRow {
    id: Uuid,
    book_id: Option<Uuid>,
    card_id: Option<Uuid>,
    href: String,
    uid: String,
    payload: String,
    summary_name: Option<String>,
    reason: String,
    kept_at: time::OffsetDateTime,
}

#[derive(Debug)]
struct CardRow {
    id: Option<Uuid>,
    href: String,
    uid: String,
    etag: Uuid,
    payload: String,
    revision: i64,
}

type KeptTuple = (
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    String,
    String,
    String,
    Option<String>,
    String,
    time::OffsetDateTime,
);

type CardTuple = (Option<Uuid>, String, String, Uuid, String, i64);

fn kept_row(row: KeptTuple) -> KeptRow {
    KeptRow {
        id: row.0,
        book_id: row.1,
        card_id: row.2,
        href: row.3,
        uid: row.4,
        payload: row.5,
        summary_name: row.6,
        reason: row.7,
        kept_at: row.8,
    }
}

fn card_from_tuple(row: CardTuple) -> CardRow {
    CardRow {
        id: row.0,
        href: row.1,
        uid: row.2,
        etag: row.3,
        payload: row.4,
        revision: row.5,
    }
}

fn deletions_path(book: &str) -> String {
    format!("{BOOKS}/{}/deletions", last(book))
}

fn restore_path(book: &str, deletion: &str) -> String {
    format!("{BOOKS}/{}/deletions/{deletion}/restore", last(book))
}

fn deletion_args(book: &str, deletion: &str) -> Value {
    json!({"book": book, "deletion": deletion, "idempotency_key": key()})
}

fn delete_card(f: &Fixture, who: &Person, book: &str, href: &str, revision: &str) -> Reply {
    let path = format!("{CARDS}/{href}?book={book}");
    who.send(f, "DELETE", &path, revision, &Value::Null)
}

fn list_rest(f: &Fixture, who: &Person, book: &str, query: &str) -> Reply {
    let path = format!("{}{query}", deletions_path(book));
    who.send(f, "GET", &path, "", &Value::Null)
}

fn list_tool(
    f: &Fixture,
    who: &Person,
    book: &str,
    limit: Option<u32>,
    cursor: Option<&str>,
) -> Reply {
    let mut args = json!({"book": book});
    if let Some(limit) = limit {
        args["limit"] = json!(limit);
    }
    if let Some(cursor) = cursor {
        args["cursor"] = json!(cursor);
    }
    who.tool(f, "list_deletions", &args)
}

fn restore_rest(f: &Fixture, who: &Person, book: &str, deletion: &str) -> Reply {
    who.send(f, "POST", &restore_path(book, deletion), "", &Value::Null)
}

fn restore_rest_key(f: &Fixture, who: &Person, book: &str, deletion: &str, once: &str) -> Reply {
    who.repeat(
        f,
        "POST",
        &restore_path(book, deletion),
        "",
        &Value::Null,
        once,
    )
}

fn restore_tool(f: &Fixture, who: &Person, book: &str, deletion: &str) -> Reply {
    who.tool(f, "restore_card", &deletion_args(book, deletion))
}

fn restore_tool_key(f: &Fixture, who: &Person, book: &str, deletion: &str, once: &str) -> Reply {
    let args = json!({"book": book, "deletion": deletion, "idempotency_key": once});
    f.mcp_agreed(&who.agent, "contacts_restore_card", &args)
}

fn save_dav(phone: &Phone, folder: &str, name: &str, card: &str) -> String {
    let headers = [("If-None-Match", "*"), ("Content-Type", "text/vcard")];
    let saved = phone.send("PUT", &format!("{folder}{name}"), &headers, card);
    assert_eq!(saved.status, 201, "{}", saved.text);
    saved.headers["etag"].trim_matches('"').to_owned()
}

fn ctag(phone: &Phone, path: &str) -> String {
    const ASK: &str = r#"<D:propfind xmlns:D="DAV:"><D:prop><S:getctag xmlns:S="http://calendarserver.org/ns/"/></D:prop></D:propfind>"#;
    let found = phone.send("PROPFIND", path, &[("Depth", "0")], ASK);
    assert_eq!(found.status, 207, "{}", found.text);
    let tag = found.text.split("getctag").nth(1).unwrap();
    tag.split('<').next().unwrap_or_default().trim().to_owned()
}

async fn kept_rows(f: &Fixture) -> Vec<KeptRow> {
    let pool = f.admin_pool().await;
    let rows: Vec<KeptTuple> = sqlx::query_as(
        "SELECT id,book_id,card_id,href,uid,payload,summary->>'name',
                reason,kept_at
         FROM m_contacts.kept_cards ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows.into_iter().map(kept_row).collect()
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

async fn card_row(f: &Fixture, href: &str, book: Option<Uuid>) -> Option<CardRow> {
    let pool = f.admin_pool().await;
    let row: Option<CardTuple> = sqlx::query_as(
        "SELECT id,href,uid,etag,payload,revision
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

async fn card_row_by_uid(f: &Fixture, uid: &str, book: Option<Uuid>) -> Option<CardRow> {
    let pool = f.admin_pool().await;
    let row: Option<CardTuple> = sqlx::query_as(
        "SELECT id,href,uid,etag,payload,revision
         FROM m_contacts.cards
         WHERE uid=$1 AND book_id IS NOT DISTINCT FROM $2",
    )
    .bind(uid)
    .bind(book)
    .fetch_optional(&pool)
    .await
    .unwrap();
    pool.close().await;
    row.map(card_from_tuple)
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

async fn wait_for_search(f: &Fixture, token: &str, query: &str, present: bool) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        if found.text.to_lowercase().contains(query) == present {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

/// Creates one contact, deletes it through REST and returns its href and deletion id.
fn deleted_contact(f: &Fixture, who: &Person, book: &str, name: &str) -> (String, String, String) {
    let (href, revision) = who.create(f, book, name);
    let deleted = delete_card(f, who, book, &href, &revision);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let listed = list_rest(f, who, book, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    let row = listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .cloned();
    assert!(row.is_some(), "{}", listed.text);
    let row = row.unwrap();
    (href, row["id"].as_str().unwrap().to_owned(), revision)
}

fn give(book: &str, subject: &str, role: &str) -> Value {
    json!({"object": book, "subject": subject, "role": role})
}

fn let_in(f: &Fixture, owner: &Person, book: &str, who: &Person, role: &str) -> String {
    let subject = format!("stube:core:account:{}", who.account.uuid());
    let made = owner.send(f, "POST", SHARES, "", &give(book, &subject, role));
    assert!(made.status < 300, "{}", made.text);
    format!("{SHARES}/{}", text(&made.body["id"]))
}

fn end_share(f: &Fixture, owner: &Person, share: &str) {
    let ended = owner.send(f, "DELETE", share, "", &Value::Null);
    assert_eq!(ended.status, 204, "{}", ended.text);
}

fn card_with(uid: &str, name: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{uid}\r\nN:{name};;;;\r\nFN:{name}\r\nEND:VCARD\r\n")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deletions_parity() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let (first, _, _) = deleted_contact(&f, &anna, &shared, "Parity One");
    let (_, _, _) = deleted_contact(&f, &anna, &shared, "Parity Two");
    // A row whose summary was never stored takes its name from the payload.
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_contacts.kept_cards SET summary=NULL WHERE href=$1")
        .bind(&first)
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let rest_page = list_rest(&f, &anna, &shared, "?limit=1");
    assert_eq!(rest_page.status, 200, "{}", rest_page.text);
    let tool_page = list_tool(&f, &anna, &shared, Some(1), None);
    assert_eq!(tool_page.status, 200, "{}", tool_page.text);
    assert_eq!(tool_page.structured()["items"], rest_page.body["items"]);
    assert_eq!(rest_page.body["items"][0]["name"], "Parity Two");
    assert_eq!(rest_page.body["items"][0]["reason"], "deleted");
    assert!(rest_page.body["items"][0]["kept_at"].is_string());
    assert!(rest_page.body["items"][0]["restorable_until"].is_string());

    let rest_cursor = rest_page.body["next_cursor"].as_str().unwrap().to_owned();
    let tool_cursor = tool_page.structured()["next_cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let rest_second = list_rest(
        &f,
        &anna,
        &shared,
        &format!("?limit=1&cursor={rest_cursor}"),
    );
    let tool_second = list_tool(&f, &anna, &shared, Some(1), Some(&tool_cursor));
    assert_eq!(tool_second.structured()["items"], rest_second.body["items"]);
    assert_eq!(rest_second.body["items"][0]["name"], "Parity One");
    assert_eq!(rest_second.body["next_cursor"], Value::Null);
    assert_eq!(tool_second.structured()["next_cursor"], Value::Null);
    let both = list_rest(&f, &anna, &shared, "");
    let both_tool = list_tool(&f, &anna, &shared, None, None);
    assert_eq!(both_tool.structured(), &both.body);
    let names: Vec<_> = both.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Parity Two", "Parity One"]);
    f.stop().await;
}

fn viewer_cannot_list_or_restore(f: &Fixture, who: &Person, book: &str, deletion: &str) {
    let listed = list_rest(f, who, book, "");
    assert_eq!((listed.status, listed.problem()), (403, FORBIDDEN));
    let listed = list_tool(f, who, book, None, None);
    assert_eq!(listed.tool_problem()["type"], FORBIDDEN, "{}", listed.text);
    let restored = restore_rest(f, who, book, deletion);
    assert_eq!((restored.status, restored.problem()), (403, FORBIDDEN));
    let restored = restore_tool(f, who, book, deletion);
    assert_eq!(
        restored.tool_problem()["type"],
        FORBIDDEN,
        "{}",
        restored.text
    );
}

fn unknown_book_answers_alike(
    f: &Fixture,
    who: &Person,
    (book, deletion): (&str, &str),
    (unknown_book, unknown_deletion): (&str, &str),
) {
    let listed = list_rest(f, who, book, "");
    assert_eq!((listed.status, listed.problem()), (404, NOT_FOUND));
    let listed_tool = list_tool(f, who, book, None, None);
    assert_eq!(listed_tool.tool_problem()["type"], NOT_FOUND);
    let restored = restore_rest(f, who, book, deletion);
    assert_eq!((restored.status, restored.problem()), (404, NOT_FOUND));
    let restored_tool = restore_tool(f, who, book, deletion);
    assert_eq!(restored_tool.tool_problem()["type"], NOT_FOUND);
    assert_eq!(
        shape(&listed_tool, deletion),
        shape(
            &list_tool(f, who, unknown_book, None, None),
            unknown_deletion
        )
    );
    assert_eq!(
        shape(&restored_tool, deletion),
        shape(
            &restore_tool(f, who, unknown_book, unknown_deletion),
            unknown_deletion
        )
    );
}

async fn other_household_finds_nothing(f: &Fixture, club: &str, deletion: &str) {
    f.join_other().await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let away = (
        f.token("user", SCOPES, "/api", f.other),
        f.token("agent", SCOPES, "/mcp", f.other),
    );
    let listed = f.rest(&away.0, "GET", &deletions_path(club), None);
    assert_eq!((listed.status, listed.problem()), (404, NOT_FOUND));
    let listed = f.mcp_call(&away.1, "contacts_list_deletions", &json!({"book": club}));
    assert_eq!(listed.tool_problem()["type"], NOT_FOUND);
    let restored = f.rest_with_headers(
        &away.0,
        "POST",
        &restore_path(club, deletion),
        &[
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", key())),
        ],
        None,
    );
    assert_eq!((restored.status, restored.problem()), (404, NOT_FOUND));
    let restored_tool = f.mcp_agreed(
        &away.1,
        "contacts_restore_card",
        &deletion_args(club, deletion),
    );
    assert_eq!(restored_tool.tool_problem()["type"], NOT_FOUND);
}

async fn scoped_person(f: &Fixture, anna: &Person, scopes: &str) -> Person {
    Person {
        account: anna.account,
        rest: f.token_for(anna.account, "user", scopes, "/api"),
        agent: f.token_for(anna.account, "agent", scopes, "/mcp"),
        phone: Phone::new(f, anna.account).await,
    }
}

async fn guest_and_scoped_tokens_are_denied(
    f: &Fixture,
    anna: &Person,
    book: &str,
    deletion: &str,
) {
    let guest = Person::new(f, f.new_member().await).await;
    household::demote(f, guest.account).await;
    assert_eq!(list_rest(f, &guest, book, "").status, 403);
    assert_eq!(restore_rest(f, &guest, book, deletion).status, 403);

    let none = scoped_person(f, anna, "core:read").await;
    assert_eq!(list_rest(f, &none, book, "").status, 403);
    assert_eq!(list_tool(f, &none, book, None, None).status, 403);
    assert_eq!(restore_rest(f, &none, book, deletion).status, 403);
    assert_eq!(restore_tool(f, &none, book, deletion).status, 403);

    let writer = scoped_person(f, anna, "core:read contacts:write").await;
    assert_eq!(list_rest(f, &writer, book, "").status, 403);
    assert_eq!(restore_rest(f, &writer, book, deletion).status, 403);
    let restored = restore_tool(f, &writer, book, deletion);
    assert_eq!(
        restored.tool_problem()["type"],
        FORBIDDEN,
        "{}",
        restored.text
    );

    let reader = scoped_person(f, anna, "core:read contacts:read").await;
    let listed = list_rest(f, &reader, book, "");
    assert_eq!((listed.status, listed.problem()), (403, FORBIDDEN));
    assert_eq!(restore_rest(f, &reader, book, deletion).status, 403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deletions_are_denied() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let (href, revision) = anna.create(&f, &club, "Clinic Example");
    assert_eq!(delete_card(&f, &anna, &club, &href, &revision).status, 204);
    let deletion = list_rest(&f, &anna, &club, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let unknown_book = format!("stube:contacts:added:{}", key());
    let unknown_deletion = Uuid::now_v7().to_string();

    let viewer = Person::new(&f, f.new_member().await).await;
    let share = let_in(&f, &anna, &club, &viewer, "viewer");
    viewer_cannot_list_or_restore(&f, &viewer, &club, &deletion);
    end_share(&f, &anna, &share);

    let outsider = Person::new(&f, f.new_member().await).await;
    unknown_book_answers_alike(
        &f,
        &outsider,
        (&club, &deletion),
        (&unknown_book, &unknown_deletion),
    );

    let anna_private = anna.book(&f, "private");
    let (mine, mine_revision) = anna.create(&f, &anna_private, "Secret");
    assert_eq!(
        delete_card(&f, &anna, &anna_private, &mine, &mine_revision).status,
        204
    );
    let private_deletion = list_rest(&f, &anna, &anna_private, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    unknown_book_answers_alike(
        &f,
        &ben,
        (&anna_private, &private_deletion),
        (&unknown_book, &unknown_deletion),
    );

    other_household_finds_nothing(&f, &club, &deletion).await;
    guest_and_scoped_tokens_are_denied(&f, &anna, &club, &deletion).await;
    assert_eq!(kept_count(&f).await, 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_in_the_list_means_nobody() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, "Club");
    let (_, deletion, _) = deleted_contact(&f, &anna, &club, "Solo");
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_contacts.kept_cards SET seen_by='{}'::uuid[] WHERE id=$1")
        .bind(Uuid::parse_str(&deletion).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"], json!([]));
    let tool = list_tool(&f, &anna, &club, None, None);
    assert_eq!(tool.structured()["items"], json!([]));
    let restored = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!((restored.status, restored.problem()), (404, NOT_FOUND));
    let tool = restore_tool(&f, &anna, &club, &deletion);
    assert_eq!(tool.tool_problem()["type"], NOT_FOUND);
    assert_eq!(
        cards_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        0
    );
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_before_the_share_stays_unknown() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let (_, early, _) = deleted_contact(&f, &anna, &club, "Before Sharing");
    let share = let_in(&f, &anna, &club, &ben, "editor");

    assert_eq!(list_rest(&f, &ben, &club, "").body["items"], json!([]));
    assert_eq!(
        list_tool(&f, &ben, &club, None, None).structured()["items"],
        json!([])
    );
    let refused = restore_rest(&f, &ben, &club, &early);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    assert_eq!(
        restore_tool(&f, &ben, &club, &early).tool_problem()["type"],
        NOT_FOUND
    );

    // What is deleted from now on is seen by both; Anna still sees what she deleted before.
    let (_, later, _) = deleted_contact(&f, &ben, &club, "After Sharing");
    let ben_listed = list_rest(&f, &ben, &club, "");
    assert_eq!(
        ben_listed.body["items"].as_array().unwrap().len(),
        1,
        "{}",
        ben_listed.text
    );
    assert_eq!(ben_listed.body["items"][0]["id"], later);
    assert_ne!(ben_listed.body["items"][0]["id"], early);
    let anna_listed = list_rest(&f, &anna, &club, "");
    let anna_ids: Vec<_> = anna_listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(anna_ids.len(), 2);
    assert!(anna_ids.contains(&early.as_str()));
    assert!(anna_ids.contains(&later.as_str()));
    end_share(&f, &anna, &share);
    assert_eq!(list_rest(&f, &ben, &club, "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_that_moves_did_not_delete() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let uid = "moving-uid";
    let card = PHONE_B.replace("UID:phone-b", &format!("UID:{uid}"));
    let tag = save_dav(&phone, BOOK, "moving.vcf", &card);
    let deleted = phone.send(
        "DELETE",
        &format!("{BOOK}moving.vcf"),
        &[("If-Match", &format!("\"{tag}\""))],
        "",
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let moved = card.replace("Bo Sample", "Bo Moved");
    save_dav(&phone, PRIVATE, "moved.vcf", &moved);

    // Anna sees it in her private book, so it is not shown as deleted.
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    assert_eq!(list_rest(&f, &anna, &shared, "").body["items"], json!([]));
    assert_eq!(
        list_tool(&f, &anna, &shared, None, None).structured()["items"],
        json!([])
    );
    // Ben cannot see Anna's private book, so for him the contact is still deleted.
    let seen = list_rest(&f, &ben, &shared, "");
    assert_eq!(seen.status, 200, "{}", seen.text);
    assert_eq!(seen.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(seen.body["items"][0]["name"], "Bo Sample");
    f.stop().await;
}

async fn assert_device_surfaces(
    f: &Fixture,
    who: &Person,
    phone: &Phone,
    shared: &str,
    before: &CardRow,
    ctag_after_delete: &str,
    restored: &Reply,
) {
    let after = card_row(f, "ada.vcf", None).await.unwrap();
    assert_eq!(after.payload, before.payload);
    assert_eq!(after.id, before.id);
    assert_eq!(after.uid, before.uid);
    assert_ne!(after.etag, before.etag);
    assert!(after.revision > before.revision);
    assert_eq!(
        phone.send("GET", &format!("{BOOK}ada.vcf"), &[], "").text,
        PHONE_A
    );
    let listing = phone.send("PROPFIND", BOOK, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207, "{}", listing.text);
    assert!(listing.text.contains("ada.vcf"), "{}", listing.text);
    assert_ne!(ctag(phone, BOOK), ctag_after_delete);
    let photo = f.rest(
        &who.rest,
        "GET",
        &format!("/api/contacts/v1/cards/ada.vcf/photo?book={shared}"),
        None,
    );
    assert_eq!(photo.status, 200);
    let mcp = f.mcp_call(
        &who.agent,
        "contacts_get_card",
        &json!({"book": shared, "card": "ada.vcf"}),
    );
    assert_eq!(mcp.structured(), &restored.body, "{}", mcp.text);
}

async fn assert_list_search_and_birthday(f: &Fixture, who: &Person, shared: &str, global: &str) {
    let listed = who.send(
        f,
        "GET",
        &format!("{CARDS}?book={shared}"),
        "",
        &Value::Null,
    );
    assert_eq!(listed.body["items"][0]["name"], "Dr. Ada Mary Example Jr.");
    let found = wait_for_search(f, &who.rest, "ada", true).await;
    assert_eq!(found.body["items"][0]["id"], global);
    let calendar = calendar::occurrences(f, &(who.rest.clone(), who.agent.clone()), &APRIL);
    assert!(calendar.text.contains("Ada"), "{}", calendar.text);
    let pool = f.admin_pool().await;
    let birthday: String =
        sqlx::query_scalar("SELECT birthday FROM m_contacts.cards WHERE book_id IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    pool.close().await;
    assert_eq!(birthday, "--04-12");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_contact_is_on_every_surface() {
    let f = Fixture::with_modules(vec![
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_calendar::Calendar::default()),
    ])
    .await;
    calendar::enable(&f, f.home).await;
    let full = "core:read core:write contacts:read contacts:write calendar:read calendar:write";
    let who = Person {
        account: f.account,
        rest: f.token("user", full, "/api", f.home),
        agent: f.token("agent", full, "/mcp", f.home),
        phone: Phone::new(&f, f.account).await,
    };
    let phone = Phone::new(&f, f.account).await;
    let shared = text(&who.books(&f, false)[0]["id"]).to_owned();

    let tag = save_dav(&phone, BOOK, "ada.vcf", PHONE_A);
    let before = card_row(&f, "ada.vcf", None).await.unwrap();
    let found = card_row_by_uid(&f, &before.uid, None).await.unwrap();
    let global = format!("stube:contacts:card:{}", found.id.unwrap());
    let photo_before = f.rest(
        &who.rest,
        "GET",
        &format!("/api/contacts/v1/cards/ada.vcf/photo?book={shared}"),
        None,
    );
    assert_eq!(photo_before.status, 200);
    wait_for_search(&f, &who.rest, "ada", true).await;
    let calendar_before = calendar::occurrences(&f, &(who.rest.clone(), who.agent.clone()), &APRIL);
    assert!(
        calendar_before.text.contains("Ada"),
        "{}",
        calendar_before.text
    );
    let ctag_before = ctag(&phone, BOOK);

    let deleted = f.rest_with_headers(
        &who.rest,
        "DELETE",
        &format!("{CARDS}/ada.vcf?book={shared}"),
        &[
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", key())),
            ("If-Match", format!("\"{tag}\"")),
        ],
        None,
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let ctag_after_delete = ctag(&phone, BOOK);
    assert_ne!(ctag_before, ctag_after_delete);
    let deletion = list_rest(&f, &who, &shared, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let restored = restore_rest(&f, &who, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["href"], "ada.vcf");
    assert_eq!(restored.body["book"], shared);
    assert_eq!(restored.body["contact"]["name"], "Dr. Ada Mary Example Jr.");
    assert_eq!(restored.body["contact"]["has_photo"], true);
    let revision = restored.body["revision"].as_str().unwrap();
    assert_eq!(restored.headers["etag"], format!("\"{revision}\""));
    assert_eq!(list_rest(&f, &who, &shared, "").body["items"], json!([]));
    assert_device_surfaces(
        &f,
        &who,
        &phone,
        &shared,
        &before,
        &ctag_after_delete,
        &restored,
    )
    .await;
    let photo_after = f.rest(
        &who.rest,
        "GET",
        &format!("/api/contacts/v1/cards/ada.vcf/photo?book={shared}"),
        None,
    );
    assert_eq!(photo_after.bytes, photo_before.bytes);
    assert_list_search_and_birthday(&f, &who, &shared, &global).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_keeps_the_current_version() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let uid = "two-versions";
    let first = card_with(uid, "Old Version");
    let tag = save_dav(&phone, BOOK, "old.vcf", &first);
    let old = card_row(&f, "old.vcf", None).await.unwrap();
    let deleted = phone.send(
        "DELETE",
        &format!("{BOOK}old.vcf"),
        &[("If-Match", &format!("\"{tag}\""))],
        "",
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let deletion = list_rest(&f, &anna, &shared, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = card_with(uid, "New Version");
    save_dav(&phone, BOOK, "new.vcf", &second);
    let current = card_row(&f, "new.vcf", None).await.unwrap();

    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["contact"]["name"], "Old Version");
    assert_eq!(restored.body["href"], "new.vcf");
    assert_ne!(restored.body["revision"], old.etag.to_string());
    let live = card_row(&f, "new.vcf", None).await.unwrap();
    assert_eq!(live.payload, first);
    assert_eq!(live.id, current.id);
    assert!(live.revision > current.revision);
    let kept = kept_rows(&f).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].reason, "replaced");
    assert_eq!(kept[0].payload, second);
    assert_eq!(kept[0].card_id, current.id);
    assert_eq!(kept[0].href, "new.vcf");
    assert_eq!(kept[0].uid, uid);
    assert_eq!(kept[0].book_id, None);
    assert_eq!(kept[0].summary_name.as_deref(), Some("New Version"));
    let listed = list_rest(&f, &anna, &shared, "");
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed.body["items"][0]["reason"], "replaced");
    assert_eq!(listed.body["items"][0]["name"], "New Version");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_the_same_writes_nothing() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let uid = "same-again";
    let card = card_with(uid, "Same Person");
    let tag = save_dav(&phone, BOOK, "first.vcf", &card);
    let first = card_row(&f, "first.vcf", None).await.unwrap();
    assert_eq!(
        phone
            .send(
                "DELETE",
                &format!("{BOOK}first.vcf"),
                &[("If-Match", &format!("\"{tag}\""))],
                ""
            )
            .status,
        204
    );
    let deletion = list_rest(&f, &anna, &shared, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // The same card comes back, folded and with other line ends.
    let again = card
        .replace("\r\n", "\n")
        .replace("FN:Same Person", "FN:Same\r\n  Person");
    save_dav(&phone, BOOK, "again.vcf", &again);
    let current = card_row(&f, "again.vcf", None).await.unwrap();
    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(restored.body["href"], current.href);
    assert_eq!(restored.body["revision"], current.etag.to_string());
    let after = card_row(&f, "again.vcf", None).await.unwrap();
    assert_eq!(after.etag, current.etag);
    assert_eq!(after.revision, current.revision);
    assert_eq!(after.payload, current.payload);
    assert_eq!(kept_count(&f).await, 0);
    let _ = first;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_into_a_full_book() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let (_, deletion, tag) = deleted_contact(&f, &anna, &shared, "Will Return");
    let _ = tag;
    let pool = f.admin_pool().await;
    // Fill the book with one more contact than a restore has room for.
    sqlx::query(
        "INSERT INTO m_contacts.cards (household_id,href,uid,etag,payload,summary,book_id,id,birthday,revision)
         SELECT $1,n||'.vcf',n::text,gen_random_uuid(),
                replace($2,'UID:phone-b','UID:fill-'||n),
                jsonb_build_object('name','Fill '||n,'sort_name','Fill '||n,
                                    'phones','[]'::jsonb,'emails','[]'::jsonb,
                                    'company',null,'has_photo',false,'is_group',false),
                NULL,gen_random_uuid(),'',core.next_version(0)
         FROM generate_series(1,10000) AS n",
    )
    .bind(f.home)
    .bind(PHONE_B)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    assert_eq!(cards_in(&f, None).await, 10_000);
    let refused = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(
        (refused.status, refused.problem()),
        (507, FULL),
        "{}",
        refused.text
    );
    let refused = restore_tool(&f, &anna, &shared, &deletion);
    assert_eq!(refused.tool_problem()["type"], FULL, "{}", refused.text);
    assert_eq!(cards_in(&f, None).await, 10_000);
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_when_the_address_is_taken() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = Phone::new(&f, anna.account).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let uid = "address-taken";
    let card = card_with(uid, "Old Address");
    let tag = save_dav(&phone, BOOK, "taken.vcf", &card);
    let old = card_row(&f, "taken.vcf", None).await.unwrap();
    assert_eq!(
        phone
            .send(
                "DELETE",
                &format!("{BOOK}taken.vcf"),
                &[("If-Match", &format!("\"{tag}\""))],
                ""
            )
            .status,
        204
    );
    let deletion = list_rest(&f, &anna, &shared, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Another card takes the old address and the old card ID.
    let other = card_with("other-uid", "Other Person");
    save_dav(&phone, BOOK, "taken.vcf", &other);
    let pool = f.admin_pool().await;
    sqlx::query("UPDATE m_contacts.cards SET id=$1 WHERE href='taken.vcf' AND book_id IS NULL")
        .bind(old.id.unwrap())
        .execute(&pool)
        .await
        .unwrap();
    // The restored row has no card ID either.
    sqlx::query("UPDATE m_contacts.kept_cards SET card_id=NULL WHERE id=$1")
        .bind(Uuid::parse_str(&deletion).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let href = restored.body["href"].as_str().unwrap();
    assert_ne!(href, "taken.vcf");
    assert!(
        std::path::Path::new(href)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vcf"))
    );
    assert!(Uuid::parse_str(href.trim_end_matches(".vcf")).is_ok());
    let live = card_row(&f, href, None).await.unwrap();
    assert_eq!(live.payload, card);
    assert_ne!(live.id, old.id);
    let other_still = card_row(&f, "taken.vcf", None).await.unwrap();
    assert_eq!(other_still.payload, other);
    assert_eq!(other_still.id, old.id);
    assert_eq!(
        phone.send("GET", &format!("{BOOK}taken.vcf"), &[], "").text,
        other
    );
    assert_eq!(
        phone.send("GET", &format!("{BOOK}{href}"), &[], "").text,
        card
    );
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_restore() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let (href, revision) = anna.create(&f, &club, "Twice");
    assert_eq!(delete_card(&f, &anna, &club, &href, &revision).status, 204);
    let deletion = list_rest(&f, &anna, &club, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let once = key();
    let first = restore_rest_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(first.status, 200, "{}", first.text);
    let again = restore_rest_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(again.status, 200);
    assert!(again.idempotency_replayed());
    assert_eq!(again.body, first.body);
    assert_eq!(
        cards_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        1
    );

    // Through the assistant as well.
    let (href, revision) = anna.create(&f, &club, "Twice Tool");
    assert_eq!(delete_card(&f, &anna, &club, &href, &revision).status, 204);
    let listed = list_rest(&f, &anna, &club, "");
    let row = listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Twice Tool")
        .unwrap();
    let deletion = row["id"].as_str().unwrap().to_owned();
    let once = key();
    let first = restore_tool_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(
        first.tool_problem()["status"],
        Value::Null,
        "{}",
        first.text
    );
    let again = restore_tool_key(&f, &anna, &club, &deletion, &once);
    assert_eq!(again.structured(), first.structured(), "{}", again.text);
    assert_eq!(
        cards_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        2
    );

    // Without a key the row is gone.
    let gone = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!((gone.status, gone.problem()), (404, NOT_FOUND));

    // Who lost the book gets 404 instead of the earlier answer.
    let share = let_in(&f, &anna, &club, &ben, "editor");
    let (href, revision) = anna.create(&f, &club, "Shared Once");
    assert_eq!(delete_card(&f, &anna, &club, &href, &revision).status, 204);
    let deletion = list_rest(&f, &anna, &club, "").body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Shared Once")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let once = key();
    let first = restore_rest_key(&f, &ben, &club, &deletion, &once);
    assert_eq!(first.status, 200, "{}", first.text);
    end_share(&f, &anna, &share);
    let again = restore_rest_key(&f, &ben, &club, &deletion, &once);
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));

    let share = let_in(&f, &anna, &club, &ben, "editor");
    let (href, revision) = anna.create(&f, &club, "Tool Lost");
    assert_eq!(delete_card(&f, &anna, &club, &href, &revision).status, 204);
    let deletion = list_rest(&f, &anna, &club, "").body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Tool Lost")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let once = key();
    let first = restore_tool_key(&f, &ben, &club, &deletion, &once);
    assert_eq!(
        first.tool_problem()["status"],
        Value::Null,
        "{}",
        first.text
    );
    end_share(&f, &anna, &share);
    let again = restore_tool_key(&f, &ben, &club, &deletion, &once);
    assert_eq!(again.tool_problem()["type"], NOT_FOUND, "{}", again.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_restores_at_once_restore_once() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let (_, deletion, _) = deleted_contact(&f, &anna, &shared, "Once");
    let (first, second) = tokio::join!(
        async { restore_rest(&f, &anna, &shared, &deletion) },
        async { restore_rest(&f, &anna, &shared, &deletion) },
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 404], "{} / {}", first.text, second.text);
    assert_eq!(cards_in(&f, None).await, 1);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn too_late_to_restore() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let (_, deletion, _) = deleted_contact(&f, &anna, &shared, "Ancient");
    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_contacts.kept_cards
         SET kept_at=now()-interval '30 days'-interval '1 minute' WHERE id=$1",
    )
    .bind(Uuid::parse_str(&deletion).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    // Before the daily job has run.
    assert_eq!(list_rest(&f, &anna, &shared, "").body["items"], json!([]));
    assert_eq!(
        list_tool(&f, &anna, &shared, None, None).structured()["items"],
        json!([])
    );
    let refused = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    let refused = restore_tool(&f, &anna, &shared, &deletion);
    assert_eq!(refused.tool_problem()["type"], NOT_FOUND);
    assert_eq!(cards_in(&f, None).await, 0);
    assert_eq!(kept_count(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn earlier_versions_of_one_contact_are_limited() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let uid = "many-versions";
    let pool = f.admin_pool().await;
    // Twenty older replaced versions of one contact, one each of two others.
    sqlx::query(
        "INSERT INTO m_contacts.kept_cards
           (household_id,id,book_id,card_id,href,uid,payload,summary,revision,reason,kept_at)
         SELECT $1,('00000000-0000-7000-8000-'||lpad(n::text,12,'0'))::uuid,
                NULL,NULL,'old-'||n||'.vcf',$2,'BEGIN:VCARD',NULL,1,'replaced',
                now() - make_interval(secs => 100000 - n)
         FROM generate_series(1,20) AS n",
    )
    .bind(f.home)
    .bind(uid)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_contacts.kept_cards
           (household_id,id,book_id,card_id,href,uid,payload,summary,revision,reason,kept_at)
         VALUES ($1,'00000000-0000-7000-8000-000000000101',NULL,NULL,'other.vcf',
                 'other-uid','BEGIN:VCARD',NULL,1,'replaced',now()-interval '10 seconds'),
                ($1,'00000000-0000-7000-8000-000000000102',NULL,NULL,'else.vcf',
                 'else-uid','BEGIN:VCARD',NULL,1,'replaced',now()-interval '10 seconds')",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let phone = Phone::new(&f, anna.account).await;
    let tag = save_dav(&phone, BOOK, "current.vcf", &card_with(uid, "Current"));
    assert_eq!(
        phone
            .send(
                "DELETE",
                &format!("{BOOK}current.vcf"),
                &[("If-Match", &format!("\"{tag}\""))],
                ""
            )
            .status,
        204
    );
    let deletion = list_rest(&f, &anna, &shared, "").body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Current")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let version = card_with(uid, "Kept Version");
    save_dav(&phone, BOOK, "kept.vcf", &version);
    let restored = restore_rest(&f, &anna, &shared, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);

    let rows = kept_rows(&f).await;
    let for_uid: Vec<_> = rows.iter().filter(|row| row.uid == uid).collect();
    assert_eq!(for_uid.len(), 20);
    let oldest_gone = rows
        .iter()
        .all(|row| row.id.to_string() != "00000000-0000-7000-8000-000000000001");
    assert!(oldest_gone);
    // The newest replaced row is the version that was current.
    assert!(for_uid.iter().any(|row| row.payload == version));
    let others: Vec<_> = rows
        .iter()
        .filter(|row| row.uid == "other-uid" || row.uid == "else-uid")
        .collect();
    assert_eq!(others.len(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restoring_always_asks() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let writer = Person {
        account: anna.account,
        rest: f.token_for(anna.account, "user", "core:read contacts:write", "/api"),
        agent: f.token_for(anna.account, "agent", "core:read contacts:write", "/mcp"),
        phone: Phone::new(&f, anna.account).await,
    };
    let [shared, _] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let (_, deletion, _) = deleted_contact(&f, &anna, &shared, "Quiet Club");
    let args = deletion_args(&shared, &deletion);
    // The standing approval allows unattended writes, yet this tool still asks.
    let refused = f.mcp_call(&anna.agent, "contacts_restore_card", &args);
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(refused.text.contains(required), "{}", refused.text);
    assert_eq!(cards_in(&f, None).await, 0);

    let ask = json!({"elicitation": {}});
    let asked = f.mcp_call_as(&anna.agent, "contacts_restore_card", &args, &ask);
    let message = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap_or(&asked.text)
        .to_owned();
    assert!(message.contains("Quiet Club"), "{message}");
    assert!(
        message.contains("Household, seen by all but guests"),
        "{message}"
    );

    // No answer changes nothing.
    let declined = f.mcp_answered(
        &anna.agent,
        "contacts_restore_card",
        &args,
        &json!({"action": "decline"}),
    );
    assert!(
        declined.text.contains("confirmation-declined"),
        "{}",
        declined.text
    );
    assert_eq!(cards_in(&f, None).await, 0);
    assert_eq!(kept_count(&f).await, 1);

    // A writer without contacts:read sees no name in the question.
    let writer_asked = f.mcp_call_as(&writer.agent, "contacts_restore_card", &args, &ask);
    let writer_message =
        writer_asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap_or(&writer_asked.text);
    assert!(!writer_message.contains("Quiet Club"), "{writer_message}");

    // Restoring an earlier version over a current one says that it is replaced and kept.
    let phone = Phone::new(&f, anna.account).await;
    let uid = "replaced-question";
    let first = card_with(uid, "Earlier Contact");
    let tag = save_dav(&phone, BOOK, "earlier.vcf", &first);
    assert_eq!(
        phone
            .send(
                "DELETE",
                &format!("{BOOK}earlier.vcf"),
                &[("If-Match", &format!("\"{tag}\""))],
                ""
            )
            .status,
        204
    );
    let earlier = list_rest(&f, &anna, &shared, "").body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Earlier Contact")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = card_with(uid, "Current Contact");
    save_dav(&phone, BOOK, "current.vcf", &second);
    let args = deletion_args(&shared, &earlier);
    let asked = f.mcp_call_as(&anna.agent, "contacts_restore_card", &args, &ask);
    let message = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap_or(&asked.text)
        .to_owned();
    assert!(message.contains("Earlier Contact"), "{message}");
    assert!(
        message.contains("Current Contact") || message.contains("current version"),
        "{message}"
    );
    assert!(message.contains("kept"), "{message}");
    let absent = f.mcp_call(&anna.agent, "contacts_restore_card", &args);
    assert!(absent.text.contains(required), "{}", absent.text);
    assert_eq!(cards_in(&f, None).await, 1);
    assert_eq!(kept_count(&f).await, 2);
    let yes = f.mcp_agreed(&anna.agent, "contacts_restore_card", &args);
    assert_eq!(yes.tool_problem()["status"], Value::Null, "{}", yes.text);
    assert_eq!(
        card_row(&f, "current.vcf", None).await.unwrap().payload,
        first
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_version_stays_apart_from_a_moved_contact() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let phone = Phone::new(&f, anna.account).await;
    let [shared, private] = {
        let books = anna.books(&f, false);
        [
            text(&books[0]["id"]).to_owned(),
            text(&books[1]["id"]).to_owned(),
        ]
    };
    let uid = "apart-uid";
    // Make a replaced row for the contact: restore an older deleted version over a newer one.
    let older = card_with(uid, "Older Version");
    let older_tag = save_dav(&phone, BOOK, "older.vcf", &older);
    assert_eq!(
        phone
            .send(
                "DELETE",
                &format!("{BOOK}older.vcf"),
                &[("If-Match", &format!("\"{older_tag}\""))],
                ""
            )
            .status,
        204
    );
    let deleted = list_rest(&f, &anna, &shared, "").body["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let newer = card_with(uid, "Newer Version");
    save_dav(&phone, BOOK, "newer.vcf", &newer);
    let restored = restore_rest(&f, &anna, &shared, &deleted);
    assert_eq!(restored.status, 200, "{}", restored.text);
    let replaced = kept_rows(&f)
        .await
        .into_iter()
        .find(|row| row.reason == "replaced")
        .unwrap();
    assert_eq!(replaced.payload, newer);
    let live_href = "newer.vcf";
    let live = card_row(&f, live_href, None).await.unwrap();

    // Move the live contact to Anna's Private and change it there afterwards.
    let moved = anna.send(
        &f,
        "POST",
        &format!("{CARDS}/{live_href}/move?book={shared}"),
        &live.etag.to_string(),
        &json!({"to": private}),
    );
    assert_eq!(moved.status, 200, "{}", moved.text);
    let private_href = moved.body["href"].as_str().unwrap().to_owned();
    let changed = anna.send(
        &f,
        "PATCH",
        &format!("{CARDS}/{private_href}?book={private}"),
        moved.body["revision"].as_str().unwrap(),
        &json!({"name": "Later Private", "notes": "PrivateSecret"}),
    );
    assert_eq!(changed.status, 200, "{}", changed.text);
    let _ = &phone;

    // Ben sees only the replaced row from Household, nothing of the private contact.
    let listed = list_rest(&f, &ben, &shared, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", listed.text);
    assert_eq!(items[0]["reason"], "replaced");
    assert_eq!(items[0]["name"], "Newer Version");
    let tool = list_tool(&f, &ben, &shared, None, None);
    assert_eq!(tool.structured(), &listed.body);
    for secret in ["Later Private", "PrivateSecret", "Older Version"] {
        assert!(!listed.text.contains(secret), "{}", listed.text);
    }

    // Restoring in Household makes a contact there and leaves the private one as it was.
    let before_private = card_row(
        &f,
        &private_href,
        Some(Uuid::parse_str(last(&private)).unwrap()),
    )
    .await
    .unwrap();
    let deletion = items[0]["id"].as_str().unwrap();
    let restored_old = restore_rest(&f, &ben, &shared, deletion);
    assert_eq!(restored_old.status, 200, "{}", restored_old.text);
    assert_eq!(restored_old.body["contact"]["name"], "Newer Version");
    let public = card_row_by_uid(&f, uid, None).await.unwrap();
    assert_eq!(public.payload, newer);
    let after_private = card_row(
        &f,
        &private_href,
        Some(Uuid::parse_str(last(&private)).unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(after_private.payload, before_private.payload);
    assert_eq!(after_private.etag, before_private.etag);
    assert_eq!(after_private.revision, before_private.revision);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_book_hides_its_kept_contacts() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, "Club");
    let (href, revision) = anna.create(&f, &club, "Kept In Book");
    assert_eq!(delete_card(&f, &anna, &club, &href, &revision).status, 204);
    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    let original = listed.body["items"][0].clone();
    let deletion = original["id"].as_str().unwrap().to_owned();
    let kept_before = kept_rows(&f).await;

    let gone = anna.send(
        &f,
        "DELETE",
        &format!("{BOOKS}/{}", last(&club)),
        "",
        &Value::Null,
    );
    assert_eq!(gone.status, 204, "{}", gone.text);

    for (rest, tool) in [
        (
            list_rest(&f, &anna, &club, ""),
            list_tool(&f, &anna, &club, None, None),
        ),
        (
            restore_rest(&f, &anna, &club, &deletion),
            restore_tool(&f, &anna, &club, &deletion),
        ),
    ] {
        assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND));
        assert_eq!(tool.tool_problem()["type"], NOT_FOUND);
    }
    assert_eq!(
        cards_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        0
    );
    let kept_after = kept_rows(&f).await;
    assert_eq!(kept_after.len(), 1);
    assert_eq!(kept_after[0].id, kept_before[0].id);
    assert_eq!(kept_after[0].payload, kept_before[0].payload);
    assert_eq!(kept_after[0].kept_at, kept_before[0].kept_at);

    let back = anna.send(
        &f,
        "POST",
        &format!("{BOOKS}/{}/restore", last(&club)),
        "",
        &Value::Null,
    );
    assert_eq!(back.status, 200, "{}", back.text);
    let listed = list_rest(&f, &anna, &club, "");
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    let row = &listed.body["items"][0];
    assert_eq!(row["id"], original["id"]);
    assert_eq!(row["reason"], original["reason"]);
    assert_eq!(row["restorable_until"], original["restorable_until"]);
    assert_eq!(row["name"], "Kept In Book");
    let tool = list_tool(&f, &anna, &club, None, None);
    assert_eq!(tool.structured(), &listed.body);
    let restored = restore_rest(&f, &anna, &club, &deletion);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(
        cards_in(&f, Some(Uuid::parse_str(last(&club)).unwrap())).await,
        1
    );
    f.stop().await;
}
