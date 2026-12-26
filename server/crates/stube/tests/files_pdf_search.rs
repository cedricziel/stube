//! Finding a PDF by the words in it, through the real server (files-search-pdf-text): the words
//! come from the stored text of the file, and only people who may view the file find them.
//! The job that reads PDFs needs the Linux sandbox and runs in the Files tests; here the text
//! is stored as that job stores it, and the search, the sharing and the households are real.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::sync::Arc;

use parity::Fixture;
use serde_json::json;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_files::content_text::{self, Status};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, CORE_ID, HouseholdId, Principal};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write";
const SENTENCE: &str = "Der Zaunpfosten im Garten wurde ersetzt.";

async fn fixture() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await
}

fn engine() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| (CORE_ID, def))
            .chain(files.iter().map(|def| ("files", def))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}

fn actor(account: AccountId, household: HouseholdId) -> Principal {
    let scopes: Scopes = ["core:read", "files:read"].into_iter().collect();
    Principal::mint(PrincipalKind::User, Jti::new("seed"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

fn root_of(f: &Fixture, token: &str) -> String {
    let spaces = f.rest(token, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    spaces.body["items"][0]["root"].as_str().unwrap().to_owned()
}

/// A PDF file in `parent`; what is in it does not matter, its words are stored by hand.
fn upload_pdf(f: &Fixture, token: &str, parent: &str, name: &str) -> Uuid {
    let content = "%PDF-1.4\n% fixture, the words are stored separately\n";
    let upload = f.rest_with_headers(
        token,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "application/pdf".to_owned()),
        ],
        Some(content),
    );
    assert_eq!(upload.status, 201, "{}", upload.text);
    let file = f.rest_with_idempotency(
        token,
        "POST",
        "/api/files/v1/files",
        Some(json!({"parent": parent, "name": name, "blob": upload.body["blake3"]})),
        &format!("pdf-{}", Uuid::now_v7()),
    );
    assert_eq!(file.status, 201, "{}", file.text);
    Uuid::parse_str(
        file.body["id"]
            .as_str()
            .unwrap()
            .rsplit(':')
            .next()
            .unwrap(),
    )
    .unwrap()
}

async fn files_tx(f: &Fixture, home: HouseholdId) -> stube_sdk::HouseholdTx {
    ModuleTxSource::new(f.db().clone(), "files")
        .unwrap()
        .begin(&TxScope::for_job(home, "files.pdf-search-test"))
        .await
        .unwrap()
}

/// Stores `text` as the words of file `id`, and asks for its document to be built again, as
/// the PDF job does after it has read a file.
async fn store_words(f: &Fixture, home: HouseholdId, id: Uuid, text: &str) {
    let mut tx = files_tx(f, home).await;
    let (hash, version): (Vec<u8>, i64) = sqlx::query_as(
        "SELECT blob_hash, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    content_text::store(&mut tx, &hash, Status::Text, text)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, dedup_key) \
         VALUES ($1, $2, 'default', 'files.index', 'files', $3::jsonb, 'pending', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(home)
    .bind(json!({"id": format!("stube:files:file:{id}"), "revision": version}).to_string())
    .bind(format!("node:{id}:words"))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// No hits.
fn none() -> Vec<serde_json::Value> {
    Vec::new()
}

fn find(f: &Fixture, token: &str, query: &str) -> Vec<serde_json::Value> {
    let reply = f.rest(
        token,
        "GET",
        &format!("/api/v1/search?type=files/file&mode=lexical&query={query}"),
        None,
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["items"].as_array().unwrap().clone()
}

async fn wait_for_hit(f: &Fixture, token: &str, query: &str, id: Uuid) -> serde_json::Value {
    let want = format!("stube:files:file:{id}");
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(hit) = find(f, token, query)
            .into_iter()
            .find(|item| item["id"] == want)
        {
            return hit;
        }
        assert!(tokio::time::Instant::now() < deadline, "no hit for {query}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

async fn wait_for_name_document(f: &Fixture, token: &str, name: &str, id: Uuid) {
    wait_for_hit(f, token, &name.replace(".pdf", ""), id).await;
}

async fn share(f: &Fixture, owner: AccountId, file: Uuid, with: AccountId, on: bool) {
    let mut tx = files_tx(f, f.home).await;
    let key = TupleKey::new(
        ObjectRef::new("files/file", file),
        "viewer",
        SubjectRef::new("core/account", with.uuid()),
    );
    let (add, remove) = if on {
        (vec![TupleWrite::permanent(key)], vec![])
    } else {
        (vec![], vec![key])
    };
    engine()
        .write(&mut tx, &actor(owner, f.home), &add, &remove)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn member_token(f: &Fixture, account: AccountId) -> String {
    f.token_for(account, "user", "core:read files:read", "/api")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_and_a_sharee_find_it_and_a_third_member_does_not() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let (sharee, third) = (f.new_member().await, f.new_member().await);
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    wait_for_name_document(&f, &owner, "Gartenrechnung.pdf", id).await;
    assert_eq!(
        find(&f, &owner, "Zaunpfosten"),
        none(),
        "the words are not there before they are read"
    );

    store_words(&f, f.home, id, SENTENCE).await;
    share(&f, f.account, id, sharee, true).await;

    let hit = wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    assert!(
        hit["snippet"].as_str().unwrap().contains("Zaunpfosten"),
        "{hit}"
    );
    let seen = wait_for_hit(&f, &member_token(&f, sharee), "Zaunpfosten", id).await;
    assert!(seen["snippet"].as_str().unwrap().contains("Zaunpfosten"));
    assert_eq!(find(&f, &member_token(&f, third), "Zaunpfosten"), none());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_the_share_hides_the_file_and_its_sentence_at_once() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let sharee = f.new_member().await;
    let id = upload_pdf(&f, &owner, &root, "Steuer.pdf");
    store_words(
        &f,
        f.home,
        id,
        "Die Nachzahlung Einkommensteuer betraegt 120 Euro.",
    )
    .await;
    share(&f, f.account, id, sharee, true).await;
    wait_for_hit(&f, &member_token(&f, sharee), "Nachzahlung", id).await;

    share(&f, f.account, id, sharee, false).await;

    // No reindex in between: the core checks `view` when the query runs.
    assert_eq!(find(&f, &member_token(&f, sharee), "Nachzahlung"), none());
    assert_eq!(find(&f, &member_token(&f, sharee), "Steuer"), none());
    wait_for_hit(&f, &owner, "Nachzahlung", id).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_households_copy_of_the_same_file_is_not_found() {
    let f = fixture().await;
    f.join_other().await;
    let mine = f.token("user", SCOPES, "/api", f.home);
    let theirs = f.token("user", SCOPES, "/api", f.other);
    let (my_root, their_root) = (root_of(&f, &mine), root_of(&f, &theirs));
    let id = upload_pdf(&f, &mine, &my_root, "Gleich.pdf");
    let copy = upload_pdf(&f, &theirs, &their_root, "Gleich.pdf");
    wait_for_name_document(&f, &mine, "Gleich.pdf", id).await;
    wait_for_name_document(&f, &theirs, "Gleich.pdf", copy).await;

    store_words(&f, f.home, id, SENTENCE).await;

    wait_for_hit(&f, &mine, "Zaunpfosten", id).await;
    // The other household holds the same bytes and has read nothing yet: no words, no hit,
    // and nothing of this household's text.
    assert_eq!(find(&f, &theirs, "Zaunpfosten"), none());
    f.stop().await;
}
