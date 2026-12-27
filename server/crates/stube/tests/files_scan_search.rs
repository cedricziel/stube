//! Finding a scanned PDF by its printed words, through the real server (files-search-scans):
//! only people who may view the file find them. The job that reads scans needs the Linux
//! sandbox and runs in the Files tests; here the words are stored as that job stores them,
//! and the search, the sharing and the households are real.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/files_search.rs"]
mod files_search;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use files_search::{
    SCOPES, SENTENCE, files_tx, find, fixture, index_again, member_token, none, root_of, share,
    upload_blob, upload_pdf, wait_for_hit, wait_for_name_document,
};
use parity::Fixture;
use serde_json::json;
use stube_files::{content_text, scan_text};
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx;
use uuid::Uuid;

/// Stores `text` as the words read from the pages of file `id`, a PDF without a text layer,
/// and asks for its document to be built again, as the two readers do.
async fn store_scan(f: &Fixture, home: HouseholdId, id: Uuid, text: &str) {
    let mut tx = files_tx(f, home).await;
    let (hash, version): (Vec<u8>, i64) = sqlx::query_as(
        "SELECT blob_hash, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    content_text::store(&mut tx, &hash, content_text::Status::NoText, "")
        .await
        .unwrap();
    scan_text::store(
        &mut tx,
        &hash,
        scan_text::Status::Read,
        text,
        scan_text::READER_VERSION,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    index_again(f, home, id, version).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_and_a_sharee_find_it_and_a_third_member_does_not() {
    let f = fixture().await;
    f.join_other().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let (sharee, third, guest) = (
        f.new_member().await,
        f.new_member().await,
        f.new_member().await,
    );
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = 'guest' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(f.home)
    .bind(guest)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    wait_for_name_document(&f, &owner, "Gartenrechnung.pdf", id).await;
    assert_eq!(find(&f, &owner, "Zaunpfosten"), none(), "not read yet");

    store_scan(&f, f.home, id, SENTENCE).await;
    share(&f, f.account, id, sharee, true).await;

    for token in [owner.clone(), member_token(&f, sharee)] {
        let hit = wait_for_hit(&f, &token, "Zaunpfosten", id).await;
        assert!(
            hit["snippet"].as_str().unwrap().contains("Zaunpfosten"),
            "{hit}"
        );
    }
    let outsider = f.token("user", SCOPES, "/api", f.other);
    for token in [member_token(&f, third), member_token(&f, guest), outsider] {
        let reply = f.rest(
            &token,
            "GET",
            "/api/v1/search?type=files/file&mode=lexical&query=Zaunpfosten",
            None,
        );
        assert_eq!(reply.status, 200, "{}", reply.text);
        assert_eq!(reply.body["items"], json!([]));
        assert!(
            !reply.text.contains("Gartenrechnung") && !reply.text.contains("ersetzt"),
            "{}",
            reply.text
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_and_mcp_find_the_same_scan() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    let rest = wait_for_hit(&f, &owner, "Zaunpfosten", id).await;

    let agent = f.token("agent", "core:read files:read", "/mcp", f.home);
    let mcp = f.mcp_call(&agent, "core_search", &json!({"query": "Zaunpfosten"}));

    assert_eq!(mcp.status, 200, "{}", mcp.text);
    let items = mcp.structured()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1, "{}", mcp.text);
    for field in ["id", "title", "snippet"] {
        assert_eq!(items[0][field], rest[field], "{field}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_the_share_hides_the_file_and_its_sentence_at_once() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let sharee = f.new_member().await;
    let id = upload_pdf(&f, &owner, &root, "Steuer.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    share(&f, f.account, id, sharee, true).await;
    wait_for_hit(&f, &member_token(&f, sharee), "Zaunpfosten", id).await;

    share(&f, f.account, id, sharee, false).await;

    // No reindex in between: the core checks `view` when the query runs.
    assert_eq!(find(&f, &member_token(&f, sharee), "Zaunpfosten"), none());
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_version_replaces_the_words() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Brief.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;

    let content = format!("/api/files/v1/files/{id}/content");
    let current = f.rest(&owner, "GET", &content, None);
    assert_eq!(current.status, 200, "{}", current.text);
    let blob = upload_blob(&f, &owner, "%PDF-1.4\n% another letter\n");
    let replaced = f.rest_with_headers(
        &owner,
        "PUT",
        &content,
        &[
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", current.headers["etag"].clone()),
        ],
        Some(&json!({"blob": blob}).to_string()),
    );
    assert_eq!(replaced.status, 200, "{}", replaced.text);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    while find(&f, &owner, "Zaunpfosten") != none() {
        assert!(tokio::time::Instant::now() < deadline, "the old words stay");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    store_scan(&f, f.home, id, "Die Dachrinne wurde gereinigt.").await;
    wait_for_hit(&f, &owner, "Dachrinne", id).await;
    assert_eq!(find(&f, &owner, "Zaunpfosten"), none());
    f.stop().await;
}

/// Sets the household's `read_scans` through the settings route.
fn switch(f: &Fixture, token: &str, on: bool) {
    let reply = f.rest(
        token,
        "PATCH",
        "/api/v1/settings/files/household",
        Some(json!({"read_scans": on})),
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
}

/// Has the scan job run now instead of at its next minute. Without the sandbox it reads
/// nothing here, but it erases.
async fn run_scan_job(f: &Fixture, home: HouseholdId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($1, $2, 'files-scan', 'files.scan-text', 'files', '{}'::jsonb, 'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(home)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'files-scan')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn off_and_on_again_removes_and_restores_the_words() {
    let f = fixture().await;
    // Changing the setting needs an admin of the household.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = 'admin' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(f.home)
    .bind(f.account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;

    switch(&f, &owner, false);
    run_scan_job(&f, f.home).await;

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    while find(&f, &owner, "Zaunpfosten") != none() {
        assert!(tokio::time::Instant::now() < deadline, "the words stay");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    wait_for_name_document(&f, &owner, "Gartenrechnung.pdf", id).await;

    switch(&f, &owner, true);
    let mut tx = files_tx(&f, f.home).await;
    let pending = scan_text::pending(&mut tx, 10, scan_text::READER_VERSION)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(pending.len(), 1, "it counts as never read");
    // Reading needs the sandbox: the words are stored as the job stores them.
    store_scan(&f, f.home, id, SENTENCE).await;
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_households_copy_is_not_found() {
    let f = fixture().await;
    f.join_other().await;
    let mine = f.token("user", SCOPES, "/api", f.home);
    let theirs = f.token("user", SCOPES, "/api", f.other);
    let (my_root, their_root) = (root_of(&f, &mine), root_of(&f, &theirs));
    let id = upload_pdf(&f, &mine, &my_root, "Gleich.pdf");
    let copy = upload_pdf(&f, &theirs, &their_root, "Gleich.pdf");
    wait_for_name_document(&f, &mine, "Gleich.pdf", id).await;
    wait_for_name_document(&f, &theirs, "Gleich.pdf", copy).await;

    store_scan(&f, f.home, id, SENTENCE).await;

    wait_for_hit(&f, &mine, "Zaunpfosten", id).await;
    assert_eq!(find(&f, &theirs, "Zaunpfosten"), none());
    f.stop().await;
}
