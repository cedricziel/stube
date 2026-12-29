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

/// The steps of **Add paperwork**: a folder in the member's own Home, and the letter in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_photographed_letter_is_found_by_its_word_and_not_by_another_member() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let other = member_token(&f, f.new_member().await);
    let folder = f.rest_with_idempotency(
        &owner,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent": root_of(&f, &owner), "name": "Paperwork"})),
        "paperwork-folder",
    );
    assert_eq!(folder.status, 201, "{}", folder.text);
    let folder = folder.body["id"].as_str().unwrap();
    let id = upload_pdf(&f, &owner, folder, "Letter 2026-12-28.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;

    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;

    assert_eq!(find(&f, &other, "Zaunpfosten"), none());
    assert_eq!(find(&f, &other, "Letter"), none());
    let guess = format!("/api/files/v1/nodes/{id}");
    assert_eq!(f.rest(&other, "GET", &guess, None).status, 404);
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

/// A note keeps every save, so the scan stays readable as an earlier version. Its words
/// belong to the bytes the file holds now, and go with them.
#[tokio::test(flavor = "multi_thread")]
async fn the_words_of_a_kept_version_are_found_by_nobody() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let sharee = f.new_member().await;
    let id = upload_pdf(&f, &owner, &root, "Brief.md");
    store_scan(&f, f.home, id, SENTENCE).await;
    share(&f, f.account, id, sharee, true).await;
    wait_for_hit(&f, &member_token(&f, sharee), "Zaunpfosten", id).await;

    let content = format!("/api/files/v1/files/{id}/content");
    let current = f.rest(&owner, "GET", &content, None);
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
    let mut db = admin(&f).await;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    while find(&f, &owner, "Zaunpfosten") != none() {
        assert!(tokio::time::Instant::now() < deadline, "the old words stay");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    run_scan_job(&f, f.home).await;
    jobs_done(&mut db).await;

    for token in [&owner, &member_token(&f, sharee)] {
        assert_eq!(find(&f, token, "Zaunpfosten"), none());
    }
    let versions = f.rest(
        &owner,
        "GET",
        &format!("/api/files/v1/files/{id}/versions"),
        None,
    );
    assert_eq!(versions.body["items"].as_array().unwrap().len(), 1);
    let held = "SELECT (SELECT count(*) FROM m_files.scan_text), \
                (SELECT count(*) FROM m_files.note_versions), \
                (SELECT count(*) FROM core.blob_refs WHERE owner_module = 'files')";
    let rows: (i64, i64, i64) = sqlx::query_as(held).fetch_one(&mut db).await.unwrap();
    assert_eq!(rows, (0, 1, 2), "the version stays without its words");

    store_scan(&f, f.home, id, SENTENCE).await;
    for path in ["nodes", "trash"] {
        let gone = f.rest(
            &owner,
            "DELETE",
            &format!("/api/files/v1/{path}/{id}"),
            None,
        );
        assert_eq!(gone.status, 204, "{path} {}", gone.text);
    }
    run_scan_job(&f, f.home).await;
    jobs_done(&mut db).await;

    let rows: (i64, i64, i64) = sqlx::query_as(held).fetch_one(&mut db).await.unwrap();
    assert_eq!(
        rows,
        (0, 0, 0),
        "deletion takes the words and every version"
    );
    f.stop().await;
}

/// What REST and `files_list` say about the only file in `folder`, which must agree.
fn scan_status(f: &Fixture, user: &str, agent: &str, folder: &str) -> serde_json::Value {
    let uuid = folder.rsplit(':').next().unwrap();
    let path = format!("/api/files/v1/folders/{uuid}/children");
    let rest = f.rest(user, "GET", &path, None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let mcp = f.mcp_call(agent, "files_list", &json!({"folder": folder}));
    assert_eq!(mcp.structured()["items"], rest.body["items"]);
    assert_eq!(rest.body["items"].as_array().unwrap().len(), 1);
    rest.body["items"][0]["scan_text"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn files_list_scan_status_matches_rest() {
    let f = fixture().await;
    make_admin(&f).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", "core:read files:read", "/mcp", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Brief.pdf");
    assert_eq!(scan_status(&f, &owner, &agent, &root), json!(null));

    store_scan(&f, f.home, id, SENTENCE).await;
    assert_eq!(scan_status(&f, &owner, &agent, &root), "read");

    // At once, whether or not the words are erased yet.
    switch(&f, &owner, false);
    assert_eq!(scan_status(&f, &owner, &agent, &root), "off");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_list_scan_status_denied_matches_rest() {
    let f = fixture().await;
    f.join_other().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Brief.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    let other = f.new_member().await;
    f.approve_account(other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let agent = "core:read files:read";
    let uuid = root.rsplit(':').next().unwrap();
    let children = format!("/api/files/v1/folders/{uuid}/children");
    let file = format!("stube:files:file:{id}");

    for (user, agent) in [
        (
            f.token_for(other, "user", SCOPES, "/api"),
            f.token_for(other, "agent", agent, "/mcp"),
        ),
        (
            f.token("user", SCOPES, "/api", f.other),
            f.token("agent", agent, "/mcp", f.other),
        ),
    ] {
        let rest = f.rest(&user, "GET", &children, None);
        assert_eq!(rest.status, 404, "{}", rest.text);
        let mcp = f.mcp_call(&agent, "files_list", &json!({"folder": root}));
        assert_eq!(mcp.tool_problem()["status"], 404, "{}", mcp.text);
        assert!(!mcp.text.contains("scan_text"), "{}", mcp.text);
        let stat = f.rest(
            &user,
            "POST",
            "/api/files/v1/nodes/stat",
            Some(json!({"ids": [file]})),
        );
        assert_eq!(stat.body, json!({"items": [], "not_found": [file]}));
    }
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

/// Changing the setting needs an admin of the household.
async fn make_admin(f: &Fixture) {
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
}

/// A connection that owns the schema, for what the server's own role may not do.
async fn admin(f: &Fixture) -> sqlx::PgConnection {
    use sqlx::Connection as _;
    sqlx::PgConnection::connect(f.admin_url()).await.unwrap()
}

/// Waits until no scan job, index job or update of the search documents waits or runs.
async fn jobs_done(db: &mut sqlx::PgConnection) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(90);
    loop {
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs \
             WHERE kind IN ('files.index', 'files.scan-text', 'core.search-index') \
             AND state IN ('scheduled', 'pending', 'running')",
        )
        .fetch_one(&mut *db)
        .await
        .unwrap();
        if open == 0 {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "{open} jobs stay");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_index_job_does_not_swallow_the_erasure() {
    let f = fixture().await;
    make_admin(&f).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    let mut db = admin(&f).await;
    // The upload's events are delivered by then, so none asks for the document again later.
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    jobs_done(&mut db).await;
    // The erasing transaction takes three seconds to commit.
    sqlx::raw_sql(
        "CREATE FUNCTION public.slow() RETURNS trigger LANGUAGE plpgsql AS \
         $$BEGIN PERFORM pg_sleep(3); RETURN NULL; END$$; \
         CREATE CONSTRAINT TRIGGER slow AFTER UPDATE ON m_files.scan_text \
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.slow()",
    )
    .execute(&mut db)
    .await
    .unwrap();
    switch(&f, &owner, false);
    // An index job that waits already, and runs while the erasure is not yet committed.
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, \
                                dedup_key, run_at) \
         SELECT $1, household_id, 'default', 'files.index', 'files', \
                jsonb_build_object('id', 'stube:files:file:' || id, 'revision', version), \
                'scheduled', 'node:' || id, now() + interval '1 second' \
         FROM m_files.nodes WHERE id = $2",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .execute(&mut db)
    .await
    .unwrap();
    run_scan_job(&f, f.home).await;

    jobs_done(&mut db).await;

    assert_eq!(find(&f, &owner, "Zaunpfosten"), none());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_index_backlog_does_not_keep_erased_words() {
    let f = fixture().await;
    make_admin(&f).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let id = upload_pdf(&f, &owner, &root, "Gartenrechnung.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    let mut db = admin(&f).await;
    jobs_done(&mut db).await;
    // 199 more scans like it, read but not indexed yet.
    for statement in [
        "INSERT INTO m_files.nodes SELECT (jsonb_populate_record(n, jsonb_build_object( \
           'id', overlay(gen_random_uuid()::text placing '7' from 15 for 1), \
           'blob_hash', '\\x' || lpad(to_hex(g), 64, '0'), \
           'name', 'k' || g || '.pdf', 'name_key', 'k' || g || '.pdf'))).* \
         FROM m_files.nodes n, generate_series(1, 199) g WHERE n.name = 'Gartenrechnung.pdf'",
        "INSERT INTO m_files.content_text (household_id, blob_hash, status, extractor_version) \
         SELECT DISTINCT household_id, blob_hash, 'no-text', 2 FROM m_files.nodes \
         WHERE kind = 'file' ON CONFLICT DO NOTHING",
        "INSERT INTO m_files.scan_text \
           (household_id, blob_hash, status, reader_version, step, text) \
         SELECT DISTINCT household_id, blob_hash, 'read', 1, 1, 'Der Zaunpfosten' \
         FROM m_files.nodes WHERE kind = 'file' ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(statement).execute(&mut db).await.unwrap();
    }
    switch(&f, &owner, false);
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, dedup_key) \
         SELECT overlay(gen_random_uuid()::text placing '7' from 15 for 1)::uuid, household_id, \
                'default', 'files.index', 'files', \
                jsonb_build_object('id', 'stube:files:file:' || id, 'revision', version), \
                'scheduled', 'node:' || id \
         FROM m_files.nodes WHERE kind = 'file' \
         ON CONFLICT DO NOTHING",
    )
    .execute(&mut db)
    .await
    .unwrap();
    run_scan_job(&f, f.home).await;

    jobs_done(&mut db).await;

    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.search_documents WHERE body LIKE '%Zaunpfosten%'",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!(kept, 0, "documents still hold erased words");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_restored_with_its_folder_is_found_again() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let folder = f.rest(
        &owner,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent": root, "name": "Belege"})),
    );
    assert_eq!(folder.status, 201, "{}", folder.text);
    let folder = folder.body["id"].as_str().unwrap().to_owned();
    let id = upload_pdf(&f, &owner, &folder, "Gartenrechnung.pdf");
    store_scan(&f, f.home, id, SENTENCE).await;
    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    let mut db = admin(&f).await;
    let folder = folder.rsplit(':').next().unwrap();

    let trashed = f.rest(
        &owner,
        "DELETE",
        &format!("/api/files/v1/nodes/{folder}"),
        None,
    );
    assert_eq!(trashed.status, 204, "{}", trashed.text);
    run_scan_job(&f, f.home).await;
    jobs_done(&mut db).await;
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.scan_text")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(rows, 0, "the words go with the folder");
    assert_eq!(find(&f, &owner, "Zaunpfosten"), none());

    let restored = f.rest_with_idempotency(
        &owner,
        "POST",
        &format!("/api/files/v1/trash/{folder}/restore"),
        Some(json!({})),
        "restore-belege",
    );
    assert_eq!(restored.status, 200, "{}", restored.text);
    // Read again, from the first step: its document still outranks the removal.
    store_scan(&f, f.home, id, SENTENCE).await;

    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn off_and_on_again_removes_and_restores_the_words() {
    let f = fixture().await;
    make_admin(&f).await;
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
