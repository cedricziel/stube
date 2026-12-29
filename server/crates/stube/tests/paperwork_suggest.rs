//! Guesses of sender, date and amount on the whole server (household-paperwork group 4): the
//! same over REST and for an assistant, only for people who may save them, and never from
//! what somebody else wrote down.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/files_search.rs"]
#[expect(
    dead_code,
    reason = "shared with the searches, which these tests do not make"
)]
mod files_search;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/log.rs"]
mod log;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use files_search::{SCOPES, files_tx, fixture, member_token, root_of, share, upload_pdf};
use log::Log;
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_files::{content_text, scan_text};
use stube_sdk::db::sqlx;
use uuid::Uuid;

const BILL: &str = "Stadtwerke Süd GmbH\nHafenstraße 1\nRechnungsdatum 03.11.2026\n\
                    Nettobetrag 70,76 €\nMwSt. 13,44 €\nGesamtbetrag 84,20 €\n";

/// Its sender has no legal form, so only someone who knows the name can tell.
const PAINTER: &str = "Malermeister Horst Beispiel\nFarbgasse 2\nEndbetrag 980,00 Euro\n";

fn guessed() -> Value {
    json!({"supplier": "Stadtwerke Süd GmbH", "document_date": "2026-11-03",
           "amount_minor": 8420, "currency": "EUR"})
}

fn path(id: Uuid) -> String {
    format!("/api/files/v1/nodes/{id}/paperwork")
}

fn gid(id: Uuid) -> String {
    format!("stube:files:file:{id}")
}

fn read(f: &Fixture, token: &str, id: Uuid) -> Reply {
    f.rest(token, "GET", &path(id), None)
}

fn suggested(f: &Fixture, token: &str, id: Uuid) -> Value {
    let reply = read(f, token, id);
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["suggested"].clone()
}

fn save(f: &Fixture, token: &str, id: Uuid, values: &Value) -> Value {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("If-Match", read(f, token, id).headers["etag"].clone()),
    ];
    let saved = f.rest_with_headers(token, "PUT", &path(id), &headers, Some(&values.to_string()));
    assert_eq!(saved.status, 200, "{}", saved.text);
    saved.body
}

/// Stores `text` for file `id` as the job does that reads PDFs, or the one that reads scans.
/// All PDFs of these tests have the same content, and so the same words.
async fn store(f: &Fixture, id: Uuid, text: &str, scan: bool) {
    let mut tx = files_tx(f, f.home).await;
    let hash: Vec<u8> = sqlx::query_scalar(
        "SELECT blob_hash FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    let (status, words) = if scan {
        (content_text::Status::NoText, "")
    } else {
        (content_text::Status::Text, text)
    };
    content_text::store(&mut tx, &hash, status, words)
        .await
        .unwrap();
    if scan {
        let version = scan_text::READER_VERSION;
        scan_text::store(&mut tx, &hash, scan_text::Status::Read, text, version)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// The owner's token and a PDF of theirs that says `text`.
async fn letter(f: &Fixture, text: &str) -> (String, Uuid) {
    let owner = f.token("user", SCOPES, "/api", f.home);
    let id = upload_pdf(f, &owner, &root_of(f, &owner), "Scan.pdf");
    store(f, id, text, false).await;
    (owner, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn suggestions_rest_mcp_parity() {
    let f = fixture().await;
    let (owner, id) = letter(&f, BILL).await;
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let same = || {
        let by_rest = read(&f, &owner, id).body;
        let by_tool = f.mcp_call(&agent, "files_get_paperwork", &json!({"id": gid(id)}));
        assert_eq!(by_tool.structured(), &by_rest);
        by_rest
    };
    let first = same();
    assert_eq!(first["suggested"], guessed());
    assert_eq!(first["paperwork"], Value::Null, "nothing is saved");

    // Marked as paperwork without a value, as **Add paperwork** may leave it.
    assert_eq!(save(&f, &owner, id, &json!({}))["suggested"], Value::Null);
    assert_eq!(same()["suggested"], guessed());

    // One value is enough: the person looked, and left the others empty.
    let sender = json!({"supplier": "Stadtwerke"});
    assert_eq!(save(&f, &owner, id, &sender)["suggested"], Value::Null);
    assert_eq!(same()["suggested"], Value::Null);

    // No list ever makes guesses.
    save(&f, &owner, id, &json!({}));
    let folder = root_of(&f, &owner);
    let folder = folder.rsplit(':').next().unwrap();
    let ids = json!({"ids": [gid(id)]});
    for listed in [
        f.rest(&owner, "POST", "/api/files/v1/nodes/stat", Some(ids)),
        f.rest(
            &owner,
            "GET",
            &format!("/api/files/v1/folders/{folder}/children"),
            None,
        ),
        f.rest(&owner, "GET", &format!("/api/files/v1/nodes/{id}"), None),
    ] {
        assert_eq!(listed.status, 200, "{}", listed.text);
        assert!(!listed.text.contains("suggested") && !listed.text.contains("8420"));
    }

    store(&f, id, "Nur ein paar Zeilen", false).await;
    assert_eq!(same()["suggested"], Value::Null);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_supplier_that_only_someone_else_has_is_not_suggested() {
    let f = fixture().await;
    let (owner, id) = letter(&f, PAINTER).await;
    let member = f.new_member().await;
    let other = f.token_for(member, "user", SCOPES, "/api");
    let theirs = upload_pdf(&f, &other, &root_of(&f, &other), "Theirs.pdf");
    let name = json!("Malermeister Horst Beispiel");
    save(&f, &other, theirs, &json!({"supplier": name}));
    let sender = || suggested(&f, &owner, id)["supplier"].clone();

    assert_eq!(suggested(&f, &other, theirs), Value::Null, "saved already");
    assert_eq!(sender(), Value::Null, "private");
    assert_eq!(suggested(&f, &owner, id)["amount_minor"], 98_000);
    share(&f, member, theirs, f.account, true).await;
    assert_eq!(sender(), name, "shared");
    share(&f, member, theirs, f.account, false).await;
    assert_eq!(sender(), Value::Null, "no longer shared");

    share(&f, member, theirs, f.account, true).await;
    let trashed = f.rest(
        &other,
        "DELETE",
        &format!("/api/files/v1/nodes/{theirs}"),
        None,
    );
    assert!(trashed.status < 300, "{}", trashed.text);
    assert_eq!(sender(), Value::Null, "in the trash");

    // The owner's own letter tells them, until it is removed.
    let own = upload_pdf(&f, &owner, &root_of(&f, &owner), "Own.pdf");
    save(&f, &owner, own, &json!({"supplier": name}));
    assert_eq!(sender(), name, "their own");
    let removed = f.rest(&owner, "DELETE", &path(own), None);
    assert_eq!(removed.status, 204, "{}", removed.text);
    assert_eq!(sender(), Value::Null, "removed from paperwork");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_who_left_gives_no_sender_and_gets_none() {
    let f = fixture().await;
    let (owner, id) = letter(&f, PAINTER).await;
    let member = f.new_member().await;
    let other = f.token_for(member, "user", SCOPES, "/api");
    let theirs = upload_pdf(&f, &other, &root_of(&f, &other), "Theirs.pdf");
    save(
        &f,
        &other,
        theirs,
        &json!({"supplier": "Malermeister Horst Beispiel"}),
    );

    f.leave_home(member).await;

    assert_eq!(suggested(&f, &owner, id)["supplier"], Value::Null);
    let refused = read(&f, &other, theirs);
    assert!((400..500).contains(&refused.status), "{}", refused.text);
    assert!(!refused.text.contains("Malermeister"), "{}", refused.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_view_nothing_is_suggested() {
    let f = fixture().await;
    f.join_other().await;
    let (owner, id) = letter(&f, BILL).await;
    let quiet = |reply: &Reply| {
        for hint in ["Stadtwerke", "2026-11-03", "8420"] {
            assert!(!reply.text.contains(hint), "{hint}: {}", reply.text);
        }
    };
    let (sharee, third) = (f.new_member().await, f.new_member().await);
    let outsider = f.token("user", SCOPES, "/api", f.other);
    for token in [f.token_for(third, "user", SCOPES, "/api"), outsider] {
        let refused = read(&f, &token, id);
        let problem = "urn:stube:problem:not-found";
        assert_eq!((refused.status, refused.problem()), (404, problem));
        quiet(&refused);
    }
    f.approve_account(third).await;
    let agent = f.token_for(third, "agent", SCOPES, "/mcp");
    let refused = f.mcp_call(&agent, "files_get_paperwork", &json!({"id": gid(id)}));
    assert_eq!(refused.tool_problem()["status"], 404);
    quiet(&refused);

    // Someone who may only look can save nothing, so there is nothing to suggest.
    share(&f, f.account, id, sharee, true).await;
    let viewer = read(&f, &member_token(&f, sharee), id);
    assert_eq!(viewer.body["can_edit"], false, "{}", viewer.text);
    assert_eq!(viewer.body["suggested"], Value::Null);
    quiet(&viewer);

    let body = json!({"object": gid(id), "role": "viewer"});
    let made = f.rest(&owner, "POST", "/api/v1/share-links", Some(body));
    let body = json!({"token": made.body["token"]});
    let link = f.rest_anonymous("POST", "/api/v1/share-links/redeem", Some(body));
    let refused = read(&f, link.body["access_token"].as_str().unwrap(), id);
    assert_eq!(refused.status, 403, "{}", refused.text);
    quiet(&refused);
    assert_eq!(suggested(&f, &owner, id), guessed());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_suggestion_while_reading_is_off() {
    let f = fixture().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let id = upload_pdf(&f, &owner, &root_of(&f, &owner), "Scan.pdf");
    assert_eq!(suggested(&f, &owner, id), Value::Null, "not read yet");
    store(&f, id, BILL, true).await;
    assert_eq!(suggested(&f, &owner, id), guessed());

    // Only an owner or admin may turn it off.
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
    let settings = "/api/v1/settings/files/household";
    let off = f.rest(
        &owner,
        "PATCH",
        settings,
        Some(json!({"read_scans": false})),
    );
    assert_eq!(off.status, 200, "{}", off.text);
    // As if the job had not come to this scan yet.
    store(&f, id, BILL, true).await;
    assert_eq!(suggested(&f, &owner, id), Value::Null);

    // The switch is about scans. A PDF with text is read as before.
    store(&f, id, BILL, false).await;
    assert_eq!(suggested(&f, &owner, id), guessed());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_holds_no_suggestion() {
    let log = Log::start();
    let f = fixture().await;
    let text = "Xylophonbau Quark GmbH\nRechnungsdatum 19.05.1987\nGesamtbetrag 77.123,45 €\n";
    let (owner, id) = letter(&f, text).await;
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let known = upload_pdf(&f, &owner, &root_of(&f, &owner), "Known.pdf");
    save(&f, &owner, known, &json!({"supplier": "Xylophonbau Quark"}));

    let want = json!({"supplier": "Xylophonbau Quark", "document_date": "1987-05-19",
                      "amount_minor": 7_712_345, "currency": "EUR"});
    assert_eq!(suggested(&f, &owner, id), want);
    let tool = f.mcp_call(&agent, "files_get_paperwork", &json!({"id": gid(id)}));
    assert_eq!(tool.structured()["suggested"], want);
    f.stop().await;

    log.holds_none_of(&[
        "xylophonbau",
        "1987-05-19",
        "19.05.1987",
        "7712345",
        "77.123,45",
    ]);
}
