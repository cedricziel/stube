//! Deleted contacts are kept for 30 days, and only where they should be.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "shared calendar test helpers")]
mod calendar;
#[path = "common/contacts.rs"]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/log.rs"]
mod log;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use household::{BOOK, BOOKS, CARDS, PHONE_A, PHONE_B, Phone, books, callers, demote, enabled};
use log::Log;
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read as _, time::Duration};
use stube_db::ModuleTxSource;
use stube_sdk::{
    AccountId, GlobalId,
    db::sqlx,
    scope::{TxScope, TxSource as _},
};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

const SHARES: &str = "/api/v1/shares";
const SCOPES: &str = "core:read core:write contacts:read contacts:write";
const FULL_SCOPES: &str =
    "core:read core:write contacts:read contacts:write calendar:read calendar:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";

type StoredCard = (Option<Uuid>, i64, String, String, Option<String>);

type KeptRow = (
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    String,
    String,
    String,
    Option<String>,
    i64,
    String,
    Option<Vec<Uuid>>,
    time::OffsetDateTime,
);

fn rest(
    f: &Fixture,
    token: &str,
    method: &str,
    path: &str,
    revision: Option<&str>,
    body: &Value,
) -> Reply {
    let mut headers = vec![
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    if let Some(revision) = revision {
        headers.push(("If-Match", format!("\"{revision}\"")));
    }
    let body = (!body.is_null()).then(|| body.to_string());
    f.rest_with_headers(token, method, path, &headers, body.as_deref())
}

fn tokens(f: &Fixture, account: AccountId) -> (String, String) {
    let make = |kind, path| f.token_for(account, kind, SCOPES, path);
    (make("user", "/api"), make("agent", "/mcp"))
}

fn delete_rest(f: &Fixture, token: &str, book: Option<&str>, href: &str, revision: &str) -> Reply {
    let path = match book {
        Some(book) => format!("{CARDS}/{href}?book={book}"),
        None => format!("{CARDS}/{href}"),
    };
    rest(f, token, "DELETE", &path, Some(revision), &Value::Null)
}

fn delete_mcp(f: &Fixture, token: &str, book: Option<&str>, href: &str, revision: &str) -> Reply {
    let mut args = json!({
        "card": href,
        "revision": revision,
        "idempotency_key": Uuid::now_v7().to_string(),
    });
    if let Some(book) = book {
        args["book"] = json!(book);
    }
    f.mcp_call(token, "contacts_delete_card", &args)
}

fn create_rest(f: &Fixture, token: &str, body: &Value) -> Reply {
    rest(f, token, "POST", CARDS, None, body)
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

async fn stored_card(f: &Fixture, href: &str) -> StoredCard {
    let pool = f.admin_pool().await;
    let row = sqlx::query_as(
        "SELECT id,revision,uid,payload,summary->>'name' FROM m_contacts.cards
         WHERE href=$1 AND book_id IS NULL",
    )
    .bind(href)
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    row
}

async fn kept_rows(f: &Fixture) -> Vec<KeptRow> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT id,book_id,card_id,href,uid,payload,summary->>'name',revision,reason,seen_by,
                kept_at
         FROM m_contacts.kept_cards ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows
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

async fn kept_hrefs(f: &Fixture, household: stube_sdk::HouseholdId) -> Vec<String> {
    let mut tx = ModuleTxSource::new(f.db().clone(), "contacts")
        .unwrap()
        .begin(&TxScope::for_job(household, "contacts.test"))
        .await
        .unwrap();
    let rows: Vec<String> = sqlx::query_scalar("SELECT href FROM kept_cards ORDER BY href")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn trigger(f: &Fixture, name: &str) -> u64 {
    let mut tx = f.db().instance_tx().await.unwrap();
    let due = sqlx::query("UPDATE core.job_schedules SET next_run_at=now() WHERE name=$1")
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    due.rows_affected()
}

async fn publish(f: &Fixture, type_: &str, account: AccountId) {
    let subject = GlobalId::from_parts("core", "account", account.uuid()).unwrap();
    let data = json!({"account": subject.to_string()}).to_string();
    let mut tx = f.db().instance_tx().await.unwrap();
    let event = stube_sdk::events::NewEvent::new(format!("dev.stube.core.{type_}"), subject, data);
    stube_jobs::events::publish_instance(&mut tx, f.home, event)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn reaches(f: &Fixture, query: &'static str, wanted: i64) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let pool = f.admin_pool().await;
        let found: i64 = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
        pool.close().await;
        if found == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{query}: {found} instead of {wanted}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

async fn export_files(f: &Fixture, token: &str, scope: &str) -> BTreeMap<String, String> {
    let started = f.rest(
        token,
        "POST",
        "/api/v1/exports",
        Some(json!({"scope": scope})),
    );
    assert_eq!(started.status, 202, "{}", started.text);
    let export = started.body["id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = f.rest(token, "GET", &format!("/api/v1/exports/{export}"), None);
        assert_ne!(status.body["status"], "failed", "{}", status.text);
        if let Some(download) = status.body["download"].as_str() {
            let bytes = f.rest(token, "GET", download, None).bytes;
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut files = BTreeMap::new();
            for index in 0..archive.len() {
                let mut file = archive.by_index(index).unwrap();
                let name = file.name().unwrap().to_string();
                let mut text = Vec::new();
                file.read_to_end(&mut text).unwrap();
                files.insert(name, String::from_utf8_lossy(&text).into_owned());
            }
            return files;
        }
        assert!(
            Instant::now() < deadline,
            "the export never completed: {}",
            status.text
        );
        sleep(Duration::from_millis(50)).await;
    }
}

fn assert_kept_row(row: &KeptRow, stored: &StoredCard, href: &str, payload: &str, name: &str) {
    assert_eq!(row.1, None);
    assert_eq!(row.2, stored.0);
    assert_eq!(row.3, href);
    assert_eq!(row.4, stored.2);
    assert_eq!(row.5, payload);
    assert_eq!(row.6.as_deref(), Some(name));
    assert!(row.7 > stored.1);
    assert_eq!(row.8, "deleted");
    assert_eq!(row.9, None);
    assert!(
        (time::OffsetDateTime::now_utc() - row.10)
            .whole_seconds()
            .abs()
            < 60
    );
}

async fn kept_for(f: &Fixture, href: &str) -> KeptRow {
    let rows = kept_rows(f).await;
    rows.into_iter().rev().find(|row| row.3 == href).unwrap()
}

async fn refuse_deletions(
    f: &Fixture,
    who: &(String, String),
    phone: &Phone,
    private: &str,
    shared: &str,
) {
    let stale_card = PHONE_B.replace("UID:phone-b", "UID:stale-card");
    let stale_tag = phone.save("stale.vcf", &stale_card);
    let wrong = Uuid::now_v7().to_string();
    let refused = delete_rest(f, &who.0, None, "stale.vcf", &wrong);
    assert_eq!(refused.status, 412, "{}", refused.text);
    let tool = delete_mcp(f, &who.1, None, "stale.vcf", &wrong);
    assert_eq!(tool.tool_problem()["status"], 412, "{}", tool.text);
    let refused = phone.send(
        "DELETE",
        &format!("{BOOK}stale.vcf"),
        &[("If-Match", &format!("\"{wrong}\""))],
        "",
    );
    assert_eq!(refused.status, 412, "{}", refused.text);
    assert_eq!(kept_count(f).await, 4);

    let hidden = create_rest(f, &who.0, &json!({"book": private, "first_name": "Hidden"}));
    assert_eq!(hidden.status, 201, "{}", hidden.text);
    let hidden_href = hidden.body["href"].as_str().unwrap();
    let hidden_revision = hidden.body["revision"].as_str().unwrap();
    let other = f.new_member().await;
    f.approve_account(other).await;
    let (other_rest, other_agent) = tokens(f, other);
    let refused = delete_rest(f, &other_rest, Some(private), hidden_href, hidden_revision);
    assert_eq!(
        (refused.status, refused.problem()),
        (404, NOT_FOUND),
        "{}",
        refused.text
    );
    let refused = delete_mcp(f, &other_agent, Some(private), hidden_href, hidden_revision);
    assert_eq!(
        refused.tool_problem()["type"],
        NOT_FOUND,
        "{}",
        refused.text
    );
    assert_eq!(kept_count(f).await, 4);

    demote(f, f.account).await;
    let refused = delete_rest(f, &who.0, Some(shared), "stale.vcf", &stale_tag);
    assert_eq!(refused.status, 403, "{}", refused.text);
    let refused = phone.send(
        "DELETE",
        &format!("{BOOK}stale.vcf"),
        &[("If-Match", &format!("\"{stale_tag}\""))],
        "",
    );
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(kept_count(f).await, 4);
}

fn delete_in_book(f: &Fixture, token: &str, book: &str, name: &str) -> String {
    let made = create_rest(f, token, &json!({"book": book, "first_name": name}));
    assert_eq!(made.status, 201, "{}", made.text);
    let href = made.body["href"].as_str().unwrap().to_owned();
    let deleted = delete_rest(
        f,
        token,
        Some(book),
        &href,
        made.body["revision"].as_str().unwrap(),
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    href
}

async fn seen_by_equals(f: &Fixture, href: &str, wanted: Option<Vec<Uuid>>) {
    let pool = f.admin_pool().await;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let seen: Option<Vec<Uuid>> =
            sqlx::query_scalar("SELECT seen_by FROM m_contacts.kept_cards WHERE href=$1")
                .bind(href)
                .fetch_one(&pool)
                .await
                .unwrap();
        if seen == wanted {
            pool.close().await;
            return;
        }
        assert!(Instant::now() < deadline, "{seen:?}");
        sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_for_search(f: &Fixture, token: &str, query: &str, present: bool) -> Reply {
    let path = format!("/api/v1/search?mode=lexical&query={query}");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = f.rest(token, "GET", &path, None);
        let found_present = found.text.to_lowercase().contains(query);
        if found_present == present {
            return found;
        }
        assert!(Instant::now() < deadline, "{}", found.text);
        sleep(Duration::from_millis(50)).await;
    }
}

async fn assert_gone_from_views(
    f: &Fixture,
    who: &(String, String),
    phone: &Phone,
    shared: &str,
    href: &str,
    global: &str,
    secrets: &[&str],
) {
    for reply in [
        wait_for_search(f, &who.0, "zebralight", false).await,
        f.rest(&who.0, "GET", &format!("{CARDS}?q=Zebralight"), None),
        f.rest(
            &who.0,
            "GET",
            &format!("{CARDS}?book={shared}&q=Zebralight"),
            None,
        ),
        f.rest(&who.0, "GET", &format!("{CARDS}/{global}"), None),
        f.rest(
            &who.0,
            "GET",
            &format!("{CARDS}/{href}?book={shared}"),
            None,
        ),
        f.mcp_call(
            &who.1,
            "contacts_get_card",
            &json!({"card": global, "book": shared}),
        ),
    ] {
        for secret in secrets {
            assert!(!reply.text.contains(secret), "{}", reply.text);
        }
    }
    assert_eq!(
        f.rest(
            &who.0,
            "GET",
            "/api/v1/search?mode=lexical&query=zebralight",
            None,
        )
        .body["items"],
        json!([])
    );

    let folder = BOOK;
    let listing = phone.send("PROPFIND", folder, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207, "{}", listing.text);
    assert!(!listing.text.contains(href), "{}", listing.text);
    let multiget = format!(
        r#"<C:addressbook-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav"><D:prop><D:getetag/><C:address-data/></D:prop><D:href>{folder}{href}</D:href></C:addressbook-multiget>"#
    );
    let many = phone.send("REPORT", folder, &[("Depth", "1")], &multiget);
    assert_eq!(many.status, 207, "{}", many.text);
    let card_dav = phone.send("GET", &format!("{folder}{href}"), &[], "");
    assert_eq!(card_dav.status, 404);
    for text in [&listing.text, &many.text, &card_dav.text] {
        for secret in secrets {
            assert!(!text.contains(secret), "{}", text);
        }
    }

    let resolved = f.rest(
        &who.0,
        "POST",
        "/api/v1/objects/resolve",
        Some(json!({"ids": [global]})),
    );
    assert_eq!(resolved.status, 200, "{}", resolved.text);
    assert_eq!(resolved.body["items"], json!([]));
    assert_eq!(resolved.body["not_found"], json!([global]));
    for secret in secrets {
        assert!(!resolved.text.contains(secret), "{}", resolved.text);
    }
}

async fn assert_no_table_traces(f: &Fixture, patterns: &[&str]) {
    let pool = f.admin_pool().await;
    for table in [
        "core.events",
        "core.activities",
        "core.jobs",
        "core.change_log",
        "core.notifications",
        "core.search_documents",
        "core.search_pending",
    ] {
        let query = format!("SELECT count(*) FROM {table} AS t WHERE t::text ILIKE ANY($1)");
        let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(patterns)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(found, 0, "{table} repeats the kept contact");
    }
    pool.close().await;
}

async fn assert_exports_hide(f: &Fixture, token: &str, secrets: &[&str]) {
    let mut files = export_files(f, token, "account").await;
    files.extend(export_files(f, token, "household").await);
    assert!(files.keys().any(|path| path.starts_with("contacts/")));
    for text in files.values() {
        for secret in secrets {
            assert!(!text.contains(secret), "{secret} in export");
        }
    }
}

async fn book_is_removed_for_good(f: &Fixture, anna: &(String, String), pool: &sqlx::PgPool) {
    let made = rest(f, &anna.0, "POST", BOOKS, None, &json!({"name": "Club"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let club = made.body["id"].as_str().unwrap().to_owned();
    let club_id = Uuid::parse_str(last(&club)).unwrap();
    delete_in_book(f, &anna.0, &club, "Book gone");
    let gone = rest(
        f,
        &anna.0,
        "DELETE",
        &format!("{BOOKS}/{}", last(&club)),
        None,
        &Value::Null,
    );
    assert_eq!(gone.status, 204, "{}", gone.text);
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE book_id=$1")
            .bind(club_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    sqlx::query("UPDATE m_contacts.books SET deleted_at=now()-interval '31 days' WHERE id=$1")
        .bind(club_id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(trigger(f, "contacts.added").await, 1);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let books: i64 = sqlx::query_scalar("SELECT count(*) FROM m_contacts.books WHERE id=$1")
            .bind(club_id)
            .fetch_one(pool)
            .await
            .unwrap();
        let kept: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE book_id=$1")
                .bind(club_id)
                .fetch_one(pool)
                .await
                .unwrap();
        if books == 0 && kept == 0 {
            return;
        }
        assert!(Instant::now() < deadline, "book {books}, kept {kept}");
        sleep(Duration::from_millis(50)).await;
    }
}

async fn account_deletion_removes_private(
    f: &Fixture,
    anna: &(String, String),
    anna_account: AccountId,
    private: &str,
    pool: &sqlx::PgPool,
) {
    delete_in_book(f, &anna.0, private, "Private gone");
    let private_id = Uuid::parse_str(last(private)).unwrap();
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE book_id=$1")
            .bind(private_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    f.leave_home(anna_account).await;
    publish(f, "account.deleted", anna_account).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let kept: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE book_id=$1")
                .bind(private_id)
                .fetch_one(pool)
                .await
                .unwrap();
        let books: i64 = sqlx::query_scalar("SELECT count(*) FROM m_contacts.books WHERE id=$1")
            .bind(private_id)
            .fetch_one(pool)
            .await
            .unwrap();
        if kept == 0 && books == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "private kept {kept}, books {books}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

async fn household_purge_removes_kept(f: &Fixture, shared: &str, pool: &sqlx::PgPool) {
    let owner = callers(f);
    delete_in_book(f, &owner.0, shared, "Household gone");
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE book_id IS NULL")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    let mut tx = ModuleTxSource::new(f.db().clone(), "contacts")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "contacts.test"))
        .await
        .unwrap();
    stube::module_purge::purge_data(&mut tx, "contacts", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_way_to_delete_is_kept() {
    let f = enabled().await;
    let who = callers(&f);
    let phone = Phone::new(&f, f.account).await;
    let (rest_token, agent_token) = (&who.0, &who.1);

    let rest_card = PHONE_B.replace("UID:phone-b", "UID:rest-card");
    let rest_tag = phone.save("rest.vcf", &rest_card);
    let stored = stored_card(&f, "rest.vcf").await;
    assert_eq!(
        delete_rest(&f, rest_token, None, "rest.vcf", &rest_tag).status,
        204
    );
    assert_eq!(kept_rows(&f).await.len(), 1);
    assert_kept_row(
        &kept_for(&f, "rest.vcf").await,
        &stored,
        "rest.vcf",
        &rest_card,
        "Bo Sample",
    );

    let mcp_card = PHONE_B.replace("UID:phone-b", "UID:mcp-card");
    let mcp_tag = phone.save("mcp.vcf", &mcp_card);
    let stored = stored_card(&f, "mcp.vcf").await;
    let tool = delete_mcp(&f, agent_token, None, "mcp.vcf", &mcp_tag);
    assert_eq!(
        tool.structured(),
        &json!({"deleted": true}),
        "{}",
        tool.text
    );
    assert_eq!(kept_rows(&f).await.len(), 2);
    assert_kept_row(
        &kept_for(&f, "mcp.vcf").await,
        &stored,
        "mcp.vcf",
        &mcp_card,
        "Bo Sample",
    );

    let dav_card = PHONE_B
        .replace("UID:phone-b", "UID:dav-card")
        .replace("Bo Sample", "Dav Sample");
    let dav_tag = phone.save("dav.vcf", &dav_card);
    let stored = stored_card(&f, "dav.vcf").await;
    let deleted = phone.send(
        "DELETE",
        &format!("{BOOK}dav.vcf"),
        &[("If-Match", &format!("\"{dav_tag}\""))],
        "",
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(kept_rows(&f).await.len(), 3);
    assert_kept_row(
        &kept_for(&f, "dav.vcf").await,
        &stored,
        "dav.vcf",
        &dav_card,
        "Dav Sample",
    );

    let photo_tag = phone.save("photo.vcf", PHONE_A);
    let stored = stored_card(&f, "photo.vcf").await;
    assert_eq!(
        delete_rest(&f, rest_token, None, "photo.vcf", &photo_tag).status,
        204
    );
    assert_eq!(kept_rows(&f).await.len(), 4);
    let row = kept_for(&f, "photo.vcf").await;
    assert_kept_row(
        &row,
        &stored,
        "photo.vcf",
        PHONE_A,
        "Dr. Ada Mary Example Jr.",
    );
    assert!(row.5.contains("PHOTO;ENCODING=b"));
    let pool = f.admin_pool().await;
    let has_photo: String = sqlx::query_scalar(
        "SELECT summary->>'has_photo' FROM m_contacts.kept_cards WHERE href='photo.vcf'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(has_photo, "true");
    pool.close().await;

    let [shared, private] = books(&f, &who);
    refuse_deletions(&f, &who, &phone, &private, &shared).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_is_not_a_deletion() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);

    let made = create_rest(&f, &who.0, &json!({"book": shared, "first_name": "Mover"}));
    assert_eq!(made.status, 201, "{}", made.text);
    let href = made.body["href"].as_str().unwrap();
    let revision = made.body["revision"].as_str().unwrap();
    let moved = rest(
        &f,
        &who.0,
        "POST",
        &format!("{CARDS}/{href}/move?book={shared}"),
        Some(revision),
        &json!({"to": private}),
    );
    assert_eq!(moved.status, 200, "{}", moved.text);
    assert_eq!(kept_count(&f).await, 0);

    let made = create_rest(
        &f,
        &who.0,
        &json!({"book": private, "first_name": "Assistant"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let href = made.body["href"].as_str().unwrap();
    let revision = made.body["revision"].as_str().unwrap();
    let tool = f.mcp_agreed(
        &who.1,
        "contacts_move_card",
        &json!({
            "book": private,
            "card": href,
            "revision": revision,
            "to": shared,
            "idempotency_key": Uuid::now_v7().to_string(),
        }),
    );
    assert_eq!(tool.tool_problem()["status"], Value::Null, "{}", tool.text);
    assert_eq!(tool.structured()["book"], shared, "{}", tool.text);
    assert_eq!(kept_count(&f).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_saw_it_is_stored() {
    let f = enabled().await;
    let owner = f.new_member().await;
    f.approve_account(owner).await;
    let viewer = f.new_member().await;
    let owner_tokens = tokens(&f, owner);
    let [shared, private] = books(&f, &owner_tokens);

    delete_in_book(&f, &owner_tokens.0, &shared, "Shared gone");
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, None);
    assert_eq!(rows[0].9, None);

    delete_in_book(&f, &owner_tokens.0, &private, "Private gone");
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].1, Some(Uuid::parse_str(last(&private)).unwrap()));
    assert_eq!(rows[1].9, None);

    let made = rest(
        &f,
        &owner_tokens.0,
        "POST",
        BOOKS,
        None,
        &json!({"name": "Solo"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let solo = made.body["id"].as_str().unwrap().to_owned();
    delete_in_book(&f, &owner_tokens.0, &solo, "Only me");
    let rows = kept_rows(&f).await;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].9, Some(vec![owner.uuid()]));

    let made = rest(
        &f,
        &owner_tokens.0,
        "POST",
        BOOKS,
        None,
        &json!({"name": "Club"}),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let club = made.body["id"].as_str().unwrap().to_owned();
    let subject = format!("stube:core:account:{}", viewer.uuid());
    let shared_out = rest(
        &f,
        &owner_tokens.0,
        "POST",
        SHARES,
        None,
        &json!({"object": club, "subject": subject, "role": "editor"}),
    );
    assert!(shared_out.status < 300, "{}", shared_out.text);
    let share_id = shared_out.body["id"].as_str().unwrap().to_owned();

    let href = delete_in_book(&f, &owner_tokens.0, &club, "Seen together");
    let mut seen = kept_for(&f, &href).await.9.unwrap();
    seen.sort_unstable();
    let mut wanted = vec![owner.uuid(), viewer.uuid()];
    wanted.sort_unstable();
    assert_eq!(seen, wanted);

    let ended = rest(
        &f,
        &owner_tokens.0,
        "DELETE",
        &format!("{SHARES}/{share_id}"),
        None,
        &Value::Null,
    );
    assert_eq!(ended.status, 204, "{}", ended.text);
    seen_by_equals(&f, &href, Some(vec![owner.uuid()])).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limits_drop_the_oldest() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_contacts.kept_cards
           (household_id,id,book_id,href,uid,payload,revision,reason,kept_at)
         SELECT $1,('00000000-0000-7000-8000-'||lpad(n::text,12,'0'))::uuid,
                NULL,'old-'||n||'.vcf','old-'||n,'BEGIN:VCARD',1,'deleted',
                now() - make_interval(secs => 100000 - n)
         FROM generate_series(10,10009) AS n",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    let private_id = Uuid::parse_str(last(&private)).unwrap();
    sqlx::query(
        "INSERT INTO m_contacts.kept_cards
           (household_id,id,book_id,href,uid,payload,revision,reason,kept_at)
         VALUES ($1,'00000000-0000-7000-8000-000000000001',$2,'other.vcf','other',
                 'BEGIN:VCARD',1,'deleted',now() - interval '100000 seconds')",
    )
    .bind(f.home)
    .bind(private_id)
    .execute(&pool)
    .await
    .unwrap();

    let made = create_rest(&f, &who.0, &json!({"book": shared, "first_name": "Newest"}));
    assert_eq!(made.status, 201, "{}", made.text);
    // Somebody's access changes at this moment: a row that stays is locked, and still counts.
    let holding = f.admin_pool().await;
    let mut held = holding.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM m_contacts.kept_cards WHERE href='old-5000.vcf' FOR UPDATE")
        .execute(&mut *held)
        .await
        .unwrap();
    let deleted = delete_rest(
        &f,
        &who.0,
        Some(&shared),
        made.body["href"].as_str().unwrap(),
        made.body["revision"].as_str().unwrap(),
    );
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    held.rollback().await.unwrap();
    holding.close().await;

    let shared_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_contacts.kept_cards
         WHERE household_id=$1 AND book_id IS NULL",
    )
    .bind(f.home)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(shared_count, 10_000);
    let oldest: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_contacts.kept_cards
         WHERE id='00000000-0000-7000-8000-000000000010'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(oldest, 0);
    let newest: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE href='old-10009.vcf'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(newest, 1);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE href=$1")
        .bind(made.body["href"].as_str().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);
    let other: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE book_id=$1")
            .bind(private_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other, 1);
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kept_contacts_are_nowhere_else() {
    const NAME: &str = "Zebralight";
    const EMAIL: &str = "zebralight@example.test";
    const NOTE: &str = "Quillfeather";
    let log = Log::start();
    let f = Fixture::with_modules(vec![
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_calendar::Calendar::default()),
    ])
    .await;
    calendar::enable(&f, f.home).await;
    let who = (
        f.token("user", FULL_SCOPES, "/api", f.home),
        f.token("agent", FULL_SCOPES, "/mcp", f.home),
    );
    let [shared, _] = books(&f, &who);
    f.own_home().await;
    let phone = Phone::new(&f, f.account).await;

    let made = create_rest(
        &f,
        &who.0,
        &json!({
            "book": shared,
            "first_name": NAME,
            "emails": [{"value": EMAIL}],
            "notes": NOTE,
            "birthday": "1987-03-23",
        }),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let href = made.body["href"].as_str().unwrap().to_owned();
    let revision = made.body["revision"].as_str().unwrap().to_owned();
    let pool = f.admin_pool().await;
    let card_id: Uuid =
        sqlx::query_scalar("SELECT id FROM m_contacts.cards WHERE href=$1 AND book_id IS NULL")
            .bind(&href)
            .fetch_one(&pool)
            .await
            .unwrap();
    let global = format!("stube:contacts:card:{card_id}");

    wait_for_search(&f, &who.0, "zebralight", true).await;
    let before = calendar::occurrences(&f, &who, &calendar::MARCH);
    assert!(before.text.contains(NAME), "{}", before.text);

    let deleted = delete_rest(&f, &who.0, Some(&shared), &href, &revision);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let secrets = [NAME, EMAIL, NOTE];
    assert_gone_from_views(&f, &who, &phone, &shared, &href, &global, &secrets).await;

    let after = calendar::occurrences(&f, &who, &calendar::MARCH);
    assert!(!after.text.contains(NAME), "{}", after.text);
    pool.close().await;
    let export_secrets = [NAME, EMAIL, NOTE, href.as_str(), &card_id.to_string()];
    assert_exports_hide(&f, &who.0, &export_secrets).await;
    assert_no_table_traces(&f, &["%zebralight%", "%quillfeather%", "%zebralight@%"]).await;
    f.stop().await;
    log.holds_none_of(&["zebralight", "quillfeather"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kept_contacts_end_after_30_days() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let mut hrefs = Vec::new();
    for name in ["Old", "Young"] {
        let made = create_rest(&f, &who.0, &json!({"book": shared, "first_name": name}));
        assert_eq!(made.status, 201, "{}", made.text);
        let href = made.body["href"].as_str().unwrap().to_owned();
        let deleted = delete_rest(
            &f,
            &who.0,
            Some(&shared),
            &href,
            made.body["revision"].as_str().unwrap(),
        );
        assert_eq!(deleted.status, 204, "{}", deleted.text);
        hrefs.push(href);
    }
    assert_eq!(kept_count(&f).await, 2);
    let pool = f.admin_pool().await;
    let (old, young) = (&hrefs[0], &hrefs[1]);
    sqlx::query(
        "UPDATE m_contacts.kept_cards SET kept_at=now()-interval '30 days'-interval '1 minute'
         WHERE href=$1",
    )
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE m_contacts.kept_cards SET kept_at=now()-interval '30 days'+interval '1 minute'
         WHERE href=$1",
    )
    .bind(young)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(trigger(&f, "contacts.purge-deleted").await, 1);
    reaches(&f, "SELECT count(*) FROM m_contacts.kept_cards", 1).await;
    let left: String = sqlx::query_scalar("SELECT href FROM m_contacts.kept_cards")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(&left, young);
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn purge_passes_over_locked_rows() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let mut hrefs = Vec::new();
    for name in ["Locked", "Free"] {
        let made = create_rest(&f, &who.0, &json!({"book": shared, "first_name": name}));
        assert_eq!(made.status, 201, "{}", made.text);
        let href = made.body["href"].as_str().unwrap().to_owned();
        let deleted = delete_rest(
            &f,
            &who.0,
            Some(&shared),
            &href,
            made.body["revision"].as_str().unwrap(),
        );
        assert_eq!(deleted.status, 204, "{}", deleted.text);
        hrefs.push(href);
    }
    assert_eq!(kept_count(&f).await, 2);
    let pool = f.admin_pool().await;
    let locked_href = hrefs[0].clone();
    let free_href = hrefs[1].clone();
    sqlx::query("UPDATE m_contacts.kept_cards SET kept_at=now()-interval '31 days'")
        .execute(&pool)
        .await
        .unwrap();
    let mut holder = pool.begin().await.unwrap();
    let held: String =
        sqlx::query_scalar("SELECT href FROM m_contacts.kept_cards WHERE href=$1 FOR UPDATE")
            .bind(&locked_href)
            .fetch_one(&mut *holder)
            .await
            .unwrap();
    assert_eq!(held, locked_href);
    assert_eq!(trigger(&f, "contacts.purge-deleted").await, 1);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let free: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE href=$1")
                .bind(&free_href)
                .fetch_one(&pool)
                .await
                .unwrap();
        let done: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs
             WHERE household_id=$1 AND kind='contacts.purge-deleted' AND state='succeeded'",
        )
        .bind(f.home)
        .fetch_one(&pool)
        .await
        .unwrap();
        if free == 0 && done == 1 {
            break;
        }
        assert!(Instant::now() < deadline, "free rows {free}, jobs {done}");
        sleep(Duration::from_millis(50)).await;
    }
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE href=$1")
        .bind(&locked_href)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1, "the locked row stays");
    holder.rollback().await.unwrap();
    sleep(Duration::from_millis(1100)).await;
    assert_eq!(trigger(&f, "contacts.purge-deleted").await, 1);
    reaches(&f, "SELECT count(*) FROM m_contacts.kept_cards", 0).await;
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kept_contacts_go_with_book_account_and_household() {
    let f = enabled().await;
    let anna_account = f.new_member().await;
    f.approve_account(anna_account).await;
    let anna = tokens(&f, anna_account);
    let [shared, private] = books(&f, &anna);
    let pool = f.admin_pool().await;

    book_is_removed_for_good(&f, &anna, &pool).await;
    account_deletion_removes_private(&f, &anna, anna_account, &private, &pool).await;
    household_purge_removes_kept(&f, &shared, &pool).await;
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_households_kept_rows_are_invisible_and_untouched() {
    let f = enabled().await;
    f.join_other().await;
    let home = callers(&f);
    let other = f.web_token_in(f.other, f.account, SCOPES);
    let home_book = {
        let listed = f.rest(&home.0, "GET", BOOKS, None);
        let items = listed.body["items"].as_array().unwrap();
        let shared = items.iter().find(|item| item["kind"] == "shared").unwrap();
        shared["id"].as_str().unwrap().to_owned()
    };
    let other_book = {
        let listed = f.rest(&other, "GET", BOOKS, None);
        let items = listed.body["items"].as_array().unwrap();
        let shared = items.iter().find(|item| item["kind"] == "shared").unwrap();
        shared["id"].as_str().unwrap().to_owned()
    };
    for (token, book, name) in [
        (&home.0, &home_book, "Home gone"),
        (&other, &other_book, "Other gone"),
    ] {
        let made = create_rest(&f, token, &json!({"book": book, "first_name": name}));
        assert_eq!(made.status, 201, "{}", made.text);
        let deleted = delete_rest(
            &f,
            token,
            Some(book),
            made.body["href"].as_str().unwrap(),
            made.body["revision"].as_str().unwrap(),
        );
        assert_eq!(deleted.status, 204, "{}", deleted.text);
    }
    assert_eq!(kept_count(&f).await, 2);
    assert_eq!(kept_hrefs(&f, f.home).await.len(), 1);
    assert_eq!(kept_hrefs(&f, f.other).await.len(), 1);
    assert_ne!(kept_hrefs(&f, f.home).await, kept_hrefs(&f, f.other).await);

    let pool = f.admin_pool().await;
    sqlx::query(
        "UPDATE m_contacts.kept_cards SET kept_at=now()-interval '31 days'
         WHERE household_id=$1",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(trigger(&f, "contacts.purge-deleted").await, 1);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let home: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE household_id=$1")
                .bind(f.home)
                .fetch_one(&pool)
                .await
                .unwrap();
        if home == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "home kept {home}");
        sleep(Duration::from_millis(50)).await;
    }
    let other: i64 =
        sqlx::query_scalar("SELECT count(*) FROM m_contacts.kept_cards WHERE household_id=$1")
            .bind(f.other)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other, 1);
    pool.close().await;
    f.stop().await;
}
