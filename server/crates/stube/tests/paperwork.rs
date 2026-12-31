//! Supplier, date and amount of a file on the whole server (household-paperwork group 2):
//! the same over REST and for an assistant, found by search, and shown only to people who
//! may view the file.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/files_search.rs"]
mod files_search;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/log.rs"]
mod log;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::fmt::Write as _;
use std::time::Duration;

use files_search::{
    SCOPES, SENTENCE, files_tx, find, fixture, index_again, member_token, none, root_of, share,
    upload_pdf, wait_for_hit, wait_for_name_document,
};
use log::Log;
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_files::content_text;
use stube_sdk::db::sqlx;
use uuid::Uuid;

const READ: &str = "core:read files:read";

fn bill() -> Value {
    json!({"supplier": "Stadtwerke", "document_date": "2026-11-03",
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

fn put(f: &Fixture, token: &str, id: Uuid, etag: &str, values: &Value) -> Reply {
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("If-Match", etag.to_owned()),
    ];
    f.rest_with_headers(token, "PUT", &path(id), &headers, Some(&values.to_string()))
}

/// Saves `values` as the owner over what is there.
fn save(f: &Fixture, owner: &str, id: Uuid, values: &Value) -> Value {
    let etag = read(f, owner, id).headers["etag"].clone();
    let saved = put(f, owner, id, &etag, values);
    assert_eq!(saved.status, 200, "{}", saved.text);
    saved.body
}

/// A folder of the owner with one bill in it, and the owner's token.
fn bill_in_a_folder(f: &Fixture) -> (String, String, Uuid) {
    let owner = f.token("user", SCOPES, "/api", f.home);
    let body = json!({"parent": root_of(f, &owner), "name": "Bills"});
    let folder = f.rest(&owner, "POST", "/api/files/v1/folders", Some(body));
    assert_eq!(folder.status, 201, "{}", folder.text);
    let folder = folder.body["id"].as_str().unwrap().to_owned();
    let id = upload_pdf(f, &owner, &folder, "Scan.pdf");
    (owner, folder, id)
}

fn children(f: &Fixture, token: &str, folder: &str) -> Reply {
    let id = folder.rsplit(':').next().unwrap();
    f.rest(
        token,
        "GET",
        &format!("/api/files/v1/folders/{id}/children"),
        None,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn another_member_gets_not_found() {
    let f = fixture().await;
    f.join_other().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let saved = save(&f, &owner, id, &bill());
    let etag = saved["etag"].as_str().unwrap();
    let other = f.new_member().await;
    f.approve_account(other).await;
    f.approve_client_in(f.account, parity::CLIENT, f.other)
        .await;
    let agents = [
        f.token_for(other, "agent", SCOPES, "/mcp"),
        f.token("agent", SCOPES, "/mcp", f.other),
    ];
    let users = [
        f.token_for(other, "user", SCOPES, "/api"),
        f.token("user", SCOPES, "/api", f.other),
    ];
    let unknown = Uuid::now_v7();
    for user in &users {
        let answer = |id: Uuid| {
            [
                read(&f, user, id),
                put(&f, user, id, etag, &bill()),
                f.rest(user, "DELETE", &path(id), None),
            ]
            .map(|reply| {
                (
                    reply.status,
                    reply.problem().to_owned(),
                    reply.body["title"].clone(),
                )
            })
        };
        let hidden = answer(id);
        assert_eq!(hidden, answer(unknown), "as for an unknown file");
        for (status, problem, _) in hidden {
            assert_eq!(
                (status, problem.as_str()),
                (404, "urn:stube:problem:not-found")
            );
        }
        let ids = json!({"ids": [gid(id)]});
        let listed = f.rest(user, "POST", "/api/files/v1/nodes/stat", Some(ids));
        assert_eq!(listed.body["items"], json!([]));
        assert!(!listed.text.contains("Stadtwerke"), "{}", listed.text);
    }
    for agent in &agents {
        for (tool, args) in calls(id, etag) {
            let reply = f.mcp_call(agent, tool, &args);
            assert_eq!(reply.tool_problem()["status"], 404, "{tool}");
            assert!(!reply.text.contains("Stadtwerke"), "{}", reply.text);
        }
    }
    assert_eq!(read(&f, &owner, id).body, saved);
    f.stop().await;
}

/// The three tools, asked about file `id`. A tool that asks first needs a key.
fn calls(id: Uuid, etag: &str) -> [(&'static str, Value); 3] {
    [
        ("files_get_paperwork", json!({"id": gid(id)})),
        (
            "files_set_paperwork",
            json!({"id": gid(id), "if_match": etag, "supplier": "Someone else",
                   "idempotency_key": "save"}),
        ),
        (
            "files_remove_paperwork",
            json!({"id": gid(id), "idempotency_key": "remove"}),
        ),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_reads_and_cannot_change() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let saved = save(&f, &owner, id, &bill());
    let etag = saved["etag"].as_str().unwrap();
    let viewer = f.new_member().await;
    f.approve_account(viewer).await;
    share(&f, f.account, id, viewer, true).await;
    let user = f.token_for(viewer, "user", SCOPES, "/api");
    let agent = f.token_for(viewer, "agent", SCOPES, "/mcp");

    let seen = read(&f, &user, id);
    assert_eq!(seen.body["paperwork"], bill());
    assert_eq!(seen.body["can_edit"], false);
    let [get, set, remove] = calls(id, etag);
    assert_eq!(f.mcp_call(&agent, get.0, &get.1).structured(), &seen.body);

    for refused in [
        put(&f, &user, id, etag, &json!({"supplier": "Someone else"})),
        f.rest(&user, "DELETE", &path(id), None),
    ] {
        assert_eq!(refused.status, 403, "{}", refused.text);
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    for (tool, args) in [set, remove] {
        let refused = f.mcp_call(&agent, tool, &args);
        assert_eq!(refused.tool_problem()["status"], 403, "{}", refused.text);
    }
    assert_eq!(read(&f, &owner, id).body, saved);
    f.stop().await;
}

/// A guest of the household can read the document, so the values are no secret to them.
/// Without the share a guest gets nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_with_the_file_is_a_viewer() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let guest = f.new_member().await;
    sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
        .bind(guest.uuid())
        .execute(&f.admin_pool().await)
        .await
        .unwrap();
    let saved = save(&f, &owner, id, &bill());
    let etag = saved["etag"].as_str().unwrap();
    wait_for_hit(&f, &owner, "Stadtwerke", id).await;
    let token = f.token_for(guest, "user", SCOPES, "/api");
    let gets_nothing = || {
        assert_eq!(read(&f, &token, id).status, 404);
        for word in ["Stadtwerke", "84,20", "2026-11-03"] {
            assert_eq!(find(&f, &token, word), none(), "{word}");
        }
    };
    gets_nothing();

    share(&f, f.account, id, guest, true).await;
    let seen = read(&f, &token, id);
    assert_eq!(seen.body["paperwork"], bill(), "{}", seen.text);
    assert_eq!(seen.body["can_edit"], false);
    for word in ["Stadtwerke", "84,20", "2026-11-03"] {
        assert_eq!(find(&f, &token, word).len(), 1, "{word}");
    }
    for refused in [
        put(&f, &token, id, etag, &json!({"supplier": "Someone else"})),
        f.rest(&token, "DELETE", &path(id), None),
    ] {
        assert_eq!(refused.status, 403, "{}", refused.text);
    }

    share(&f, f.account, id, guest, false).await;
    gets_nothing();
    assert_eq!(read(&f, &owner, id).body, saved);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_link_gets_no_values() {
    let f = fixture().await;
    let (owner, folder, id) = bill_in_a_folder(&f);
    save(&f, &owner, id, &bill());
    assert!(children(&f, &owner, &folder).text.contains("Stadtwerke"));
    for object in [folder.clone(), gid(id)] {
        let made = f.rest(
            &owner,
            "POST",
            "/api/v1/share-links",
            Some(json!({"object": object, "role": "viewer"})),
        );
        assert_eq!(made.status, 201, "{}", made.text);
        let redeemed = f.rest_anonymous(
            "POST",
            "/api/v1/share-links/redeem",
            Some(json!({"token": made.body["token"]})),
        );
        let link = redeemed.body["access_token"].as_str().unwrap();

        let refused = read(&f, link, id);
        assert_eq!(refused.status, 403, "{}", refused.text);
        let node = f.rest(link, "GET", &format!("/api/files/v1/nodes/{id}"), None);
        assert_eq!(node.status, 200, "{}", node.text);
        let mut answers = vec![refused, node];
        let ids = json!({"ids": [gid(id)]});
        answers.push(f.rest(link, "POST", "/api/files/v1/nodes/stat", Some(ids)));
        answers.push(f.rest(link, "GET", "/api/v1/search?query=Stadtwerke", None));
        answers.push(f.rest(link, "GET", "/api/files/v1/search?q=Stadtwerke", None));
        let listed = children(&f, link, &folder);
        if object == folder {
            assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
        }
        answers.push(listed);
        for answer in answers {
            for hint in ["Stadtwerke", "2026-11-03", "8420", "paperwork\""] {
                assert!(!answer.text.contains(hint), "{hint}: {}", answer.text);
            }
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paperwork_rest_mcp_parity() {
    let f = fixture().await;
    let (owner, folder, id) = bill_in_a_folder(&f);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let call = |tool: &str, args: &Value| f.mcp_call(&agent, tool, args);
    let get = || call("files_get_paperwork", &json!({"id": gid(id)}));
    let empty = read(&f, &owner, id).body;
    assert_eq!(get().structured(), &empty);
    assert_eq!(empty["paperwork"], Value::Null);
    assert_eq!(empty["can_edit"], true);

    let by_rest = save(&f, &owner, id, &bill());
    assert_eq!(get().structured(), &by_rest);

    let mut args = json!({"id": gid(id), "if_match": by_rest["etag"], "supplier": "Waterworks",
        "document_date": "2026-12-01", "amount_minor": -100, "currency": "EUR",
        "idempotency_key": "one"});
    let by_tool = call("files_set_paperwork", &args).structured().clone();
    assert_eq!(by_tool["paperwork"]["amount_minor"], -100);
    assert_eq!(read(&f, &owner, id).body, by_tool);
    // A retry gets the first answer; the same version once more is stale.
    assert_eq!(call("files_set_paperwork", &args).structured(), &by_tool);
    assert_eq!(read(&f, &owner, id).body, by_tool);
    args["idempotency_key"] = json!("two");
    let stale = call("files_set_paperwork", &args);
    assert_eq!(stale.tool_problem()["status"], 412, "{}", stale.text);
    let stale = put(&f, &owner, id, by_rest["etag"].as_str().unwrap(), &bill());
    assert_eq!(stale.status, 412, "{}", stale.text);
    assert_eq!(read(&f, &owner, id).body, by_tool);

    // Both name the field that is wrong, and neither repeats what was sent.
    let wrong = json!({"supplier": "Waterworks", "amount_minor": 77123});
    let etag = by_tool["etag"].as_str().unwrap();
    let mut args = wrong.clone();
    args["id"] = json!(gid(id));
    args["if_match"] = json!(etag);
    args["idempotency_key"] = json!("three");
    let refused = put(&f, &owner, id, etag, &wrong);
    let tool = call("files_set_paperwork", &args);
    assert_eq!(refused.status, 400, "{}", refused.text);
    assert_eq!(tool.tool_problem()["errors"], refused.body["errors"]);
    for reply in [&refused, &tool] {
        assert!(!reply.text.contains("Waterworks") && !reply.text.contains("77123"));
    }

    let ids = json!({"ids": [gid(id)]});
    let stat = f.rest(&owner, "POST", "/api/files/v1/nodes/stat", Some(ids));
    let listed = children(&f, &owner, &folder);
    let tool = call("files_list", &json!({"folder": folder}));
    for items in [
        &stat.body["items"],
        &listed.body["items"],
        &tool.structured()["items"],
    ] {
        assert_eq!(items[0]["paperwork"], by_tool["paperwork"], "{items}");
    }

    let removed = call(
        "files_remove_paperwork",
        &json!({"id": gid(id), "idempotency_key": "four"}),
    );
    assert!(removed.tool_problem().is_null(), "{}", removed.text);
    let after = read(&f, &owner, id).body;
    assert_eq!(after["paperwork"], Value::Null);
    assert_eq!(get().structured(), &after);
    let listed = children(&f, &owner, &folder);
    assert_eq!(listed.body["items"][0].get("paperwork"), None);
    f.stop().await;
}

/// A person typed the values, and no version keeps them.
#[tokio::test(flavor = "multi_thread")]
async fn an_assistant_asks_before_it_changes_the_values() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let mut saved = save(&f, &owner, id, &bill());
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let forms = json!({"elicitation": {"form": {}}});
    let [get, set, remove] = calls(id, saved["etag"].as_str().unwrap());
    assert_eq!(f.mcp_call(&agent, get.0, &get.1).structured(), &saved);

    for (tool, args) in [&set, &remove] {
        let refused = f.mcp_call(&agent, tool, args);
        assert_eq!(
            refused.tool_problem()["type"],
            "urn:stube:problem:mcp:confirmation-required",
            "{tool}"
        );
        let asked = f.mcp_call_as(&agent, tool, args, &forms);
        let result = &asked.body["result"];
        assert_eq!(result["resultType"], "input_required", "{}", asked.text);
        let answer = |action: &str, agreed: bool| {
            let params = json!({"arguments": args, "requestState": result["requestState"],
                "inputResponses": {"confirm": {"action": action, "content": {"confirm": agreed}}}});
            f.mcp_call_params(&agent, tool, params, &forms)
        };
        assert_eq!(
            answer("decline", false).tool_problem()["type"],
            "urn:stube:problem:mcp:confirmation-declined",
            "{tool}"
        );
        assert_eq!(read(&f, &owner, id).body, saved, "{tool}");

        let done = answer("accept", true);
        assert!(done.tool_problem().is_null(), "{}", done.text);
        saved = read(&f, &owner, id).body;
    }
    assert_eq!(saved["paperwork"], Value::Null);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn supplier_date_and_amount_find_the_file() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let (sharee, third) = (f.new_member().await, f.new_member().await);
    share(&f, f.account, id, sharee, true).await;
    wait_for_name_document(&f, &owner, "Scan.pdf", id).await;
    assert_eq!(find(&f, &owner, "Stadtwerke"), none(), "not saved yet");
    save(&f, &owner, id, &bill());

    wait_for_hit(&f, &owner, "Stadtwerke", id).await;
    let words = ["Stadtwerke", "2026-11-03", "03.11.2026", "84.20", "84,20"];
    for word in words {
        for token in [&owner, &member_token(&f, sharee)] {
            let hits = find(&f, token, word);
            assert_eq!(hits.len(), 1, "{word}");
            assert_eq!(hits[0]["id"], json!(gid(id)));
        }
    }
    let agent = f.token("agent", READ, "/mcp", f.home);
    let tool = f.mcp_call(&agent, "core_search", &json!({"query": "84,20"}));
    assert_eq!(tool.structured()["items"][0]["id"], json!(gid(id)));

    let facets = "/api/v1/search?type=files/file&facet.paperwork=yes&facet.paperwork_year=2026";
    let listed = f.rest(&owner, "GET", facets, None);
    assert_eq!(
        listed.body["items"].as_array().unwrap().len(),
        1,
        "{}",
        listed.text
    );

    let other = member_token(&f, third);
    for word in words {
        assert_eq!(find(&f, &other, word), none(), "{word}");
    }
    let hidden = f.rest(
        &other,
        "GET",
        "/api/v1/search?type=files/file&query=Stadtwerke&facets=paperwork&facets=paperwork_year",
        None,
    );
    for hint in ["yes", "2026\"", "Scan", "84"] {
        assert!(!hidden.body["items"].to_string().contains(hint));
        assert!(!hidden.body["facets"].to_string().contains(hint));
    }
    f.stop().await;
}

async fn wait_until_gone(f: &Fixture, token: &str, word: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while find(f, token, word) != none() {
        assert!(tokio::time::Instant::now() < deadline, "{word} stays");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The paperwork that `token` is shown, with `more` filters: names, and files by year.
fn paperwork(f: &Fixture, token: &str, more: &str) -> (Vec<String>, Value) {
    let route = format!(
        "/api/v1/search?type=files/file&facet.paperwork=yes&facets=paperwork,paperwork_year&limit=100{more}"
    );
    let listed = f.rest(token, "GET", &route, None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let mut names: Vec<_> = listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    (names, listed.body["facets"].clone())
}

async fn wait_for_paperwork(f: &Fixture, token: &str, names: &[&str]) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let (listed, _) = paperwork(f, token, "");
        if listed == names {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{listed:?} instead of {names:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn paperwork_is_listed_by_year() {
    let f = fixture().await;
    let (owner, _, new) = bill_in_a_folder(&f);
    let root = root_of(&f, &owner);
    let old = upload_pdf(&f, &owner, &root, "Old.pdf");
    let undated = upload_pdf(&f, &owner, &root, "Undated.pdf");
    upload_pdf(&f, &owner, &root, "Holiday.pdf");
    save(&f, &owner, new, &bill());
    save(&f, &owner, old, &json!({"document_date": "2025-12-31"}));
    save(&f, &owner, undated, &json!({"supplier": "School"}));

    wait_for_paperwork(&f, &owner, &["Old.pdf", "Scan.pdf", "Undated.pdf"]).await;
    let (_, counts) = paperwork(&f, &owner, "");
    let years = counts
        .as_array()
        .unwrap()
        .iter()
        .find(|facet| facet["key"] == "paperwork_year")
        .unwrap()["values"]
        .to_string();
    assert!(
        years.contains("\"2025\"") && years.contains("\"2026\""),
        "{years}"
    );

    let agent = f.token("agent", READ, "/mcp", f.home);
    for (year, name, id) in [("2026", "Scan.pdf", new), ("2025", "Old.pdf", old)] {
        let (listed, _) = paperwork(&f, &owner, &format!("&facet.paperwork_year={year}"));
        assert_eq!(listed, [name]);
        let asked = json!({"type": ["files/file"],
                           "facet_filters": {"paperwork": ["yes"], "paperwork_year": [year]}});
        let tool = f.mcp_call(&agent, "core_search", &asked);
        let items = tool.structured()["items"].as_array().unwrap().clone();
        assert_eq!(items.len(), 1, "{}", tool.text);
        assert_eq!(items[0]["id"], json!(gid(id)));
    }
    let words = "&facet.paperwork_year=2026&query=Stadtwerke";
    assert_eq!(paperwork(&f, &owner, words).0, ["Scan.pdf"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_members_paperwork_is_not_listed_or_counted() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    save(&f, &owner, id, &bill());
    let other = f.new_member().await;
    let theirs = f.token_for(other, "user", SCOPES, "/api");
    let own = upload_pdf(&f, &theirs, &root_of(&f, &theirs), "Own.pdf");
    save(&f, &theirs, own, &json!({"document_date": "2024-02-29"}));

    wait_for_paperwork(&f, &owner, &["Scan.pdf"]).await;
    wait_for_paperwork(&f, &theirs, &["Own.pdf"]).await;
    let (_, counts) = paperwork(&f, &theirs, "");
    let counts = counts.to_string();
    assert!(counts.contains("\"2024\""), "{counts}");
    assert!(!counts.contains("2026"), "{counts}");
    assert!(!counts.contains("\"count\":2"), "{counts}");
    let (listed, counts) = paperwork(&f, &theirs, "&facet.paperwork_year=2026");
    assert_eq!(listed, Vec::<String>::new());
    assert!(!counts.to_string().contains("\"count\":1"), "{counts}");

    share(&f, f.account, id, other, true).await;
    wait_for_paperwork(&f, &theirs, &["Own.pdf", "Scan.pdf"]).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_paperwork_leaves_the_list_and_keeps_the_file() {
    let f = fixture().await;
    let (owner, folder, id) = bill_in_a_folder(&f);
    save(&f, &owner, id, &bill());
    wait_for_paperwork(&f, &owner, &["Scan.pdf"]).await;

    let removed = f.rest(&owner, "DELETE", &path(id), None);
    assert!((200..300).contains(&removed.status), "{}", removed.text);
    wait_for_paperwork(&f, &owner, &[]).await;
    wait_until_gone(&f, &owner, "Stadtwerke").await;
    assert_eq!(read(&f, &owner, id).body["paperwork"], Value::Null);
    assert_eq!(
        children(&f, &owner, &folder).body["items"][0]["id"],
        json!(gid(id))
    );
    wait_for_name_document(&f, &owner, "Scan.pdf", id).await;
    f.stop().await;
}

/// The letters without sender, date and amount that `token` is shown.
fn without_details(f: &Fixture, token: &str) -> Vec<String> {
    paperwork(f, token, "&facet.paperwork_details=none").0
}

async fn wait_for_without_details(f: &Fixture, token: &str, names: &[&str]) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let listed = without_details(f, token);
        if listed == names {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{listed:?} instead of {names:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_without_details_are_listed_until_one_is_saved() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let root = root_of(&f, &owner);
    let partial = [
        ("Amount.pdf", json!({"amount_minor": 0, "currency": "EUR"})),
        ("Date.pdf", json!({"document_date": "2025-12-31"})),
        ("Sender.pdf", json!({"supplier": "School"})),
    ];
    for (name, values) in &partial {
        save(&f, &owner, upload_pdf(&f, &owner, &root, name), values);
    }
    upload_pdf(&f, &owner, &root, "Holiday.pdf");
    save(&f, &owner, id, &json!({}));

    let all = ["Amount.pdf", "Date.pdf", "Scan.pdf", "Sender.pdf"];
    wait_for_paperwork(&f, &owner, &all).await;
    assert_eq!(without_details(&f, &owner), ["Scan.pdf"]);
    let agent = f.token("agent", READ, "/mcp", f.home);
    let asked = json!({"type": ["files/file"],
                       "facet_filters": {"paperwork": ["yes"], "paperwork_details": ["none"]}});
    let tool = f.mcp_call(&agent, "core_search", &asked);
    let items = tool.structured()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1, "{}", tool.text);
    assert_eq!(items[0]["id"], json!(gid(id)));

    save(&f, &owner, id, &json!({"supplier": "School"}));
    wait_for_without_details(&f, &owner, &[]).await;
    save(&f, &owner, id, &json!({}));
    wait_for_without_details(&f, &owner, &["Scan.pdf"]).await;
    let removed = f.rest(&owner, "DELETE", &path(id), None);
    assert_eq!(removed.status, 204, "{}", removed.text);
    wait_for_without_details(&f, &owner, &[]).await;
    f.stop().await;
}

/// The letters without details as `token` sees them, with the number beside the filter.
fn hints(f: &Fixture, token: &str) -> (Vec<String>, String) {
    let route = "/api/v1/search?type=files/file&facets=paperwork_details&limit=1";
    let counted = f.rest(token, "GET", route, None);
    assert_eq!(counted.status, 200, "{}", counted.text);
    (
        without_details(f, token),
        counted.body["facets"].to_string(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_without_details_show_only_to_people_who_may_see_them() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    save(&f, &owner, id, &json!({}));
    wait_for_without_details(&f, &owner, &["Scan.pdf"]).await;
    let (_, counts) = hints(&f, &owner);
    assert!(counts.contains("\"none\""), "{counts}");

    let sharee = f.new_member().await;
    let token = member_token(&f, sharee);
    f.join_other().await;
    let elsewhere = f.token("user", SCOPES, "/api", f.other);
    for denied in [&token, &elsewhere] {
        let (listed, counts) = hints(&f, denied);
        assert_eq!(listed, Vec::<String>::new());
        assert!(!counts.contains("none"), "{counts}");
    }

    share(&f, f.account, id, sharee, true).await;
    wait_for_without_details(&f, &token, &["Scan.pdf"]).await;
    share(&f, f.account, id, sharee, false).await;
    let (listed, counts) = hints(&f, &token);
    assert_eq!(listed, Vec::<String>::new());
    assert!(!counts.contains("none"), "{counts}");

    let etag = read(&f, &owner, id).headers["etag"].clone();
    let trashed = f.rest_with_headers(
        &owner,
        "DELETE",
        &format!("/api/files/v1/nodes/{id}"),
        &[("If-Match", etag)],
        None,
    );
    assert!((200..300).contains(&trashed.status), "{}", trashed.text);
    wait_for_without_details(&f, &owner, &[]).await;
    f.stop().await;
}

/// Everything a phone or a computer could notice: the files, the events and the activities.
async fn what_clients_see(pool: &sqlx::PgPool) -> Vec<String> {
    let mut seen = Vec::new();
    for table in [
        "m_files.nodes",
        "m_files.paperwork",
        "core.events",
        "core.activities",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT row_to_json(t)::text FROM {table} t ORDER BY 1"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        seen.extend(rows);
    }
    seen
}

/// Until every event has its place in the order, which the server gives shortly after the write.
async fn wait_until_in_order(pool: &sqlx::PgPool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let open: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.events WHERE position IS NULL")
                .fetch_one(pool)
                .await
                .unwrap();
        if open == 0 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "{open} events");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The dates of the documents in search, which decide the order of the results.
async fn document_dates(pool: &sqlx::PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT concat(object_id, ' ', revision, ' ', created_at, ' ', updated_at) \
         FROM core.search_documents ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_from_before_the_update_are_listed_without_anyone_acting() {
    let f = fixture().await;
    let pool = f.admin_pool().await;
    // Only the poll of this test may run.
    sqlx::query(
        "UPDATE core.job_schedules SET enabled = false WHERE kind = 'core.search-versions'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (owner, _, id) = bill_in_a_folder(&f);
    save(&f, &owner, id, &json!({}));
    wait_for_without_details(&f, &owner, &["Scan.pdf"]).await;
    // The household as the server before this one left it.
    for statement in [
        "UPDATE core.search_documents SET facets = facets - 'paperwork_details'",
        "DELETE FROM core.search_source_versions WHERE kind LIKE 'files/%'",
        "INSERT INTO core.search_source_versions (household_id, kind, version) \
         SELECT id, kind, 2 FROM core.households, unnest(ARRAY['files/file', 'files/folder']) kind",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    assert_eq!(without_details(&f, &owner), Vec::<String>::new());
    wait_until_in_order(&pool).await;
    let (seen, dates) = (what_clients_see(&pool).await, document_dates(&pool).await);

    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($2, $1, 'default', 'core.search-versions', 'core', '{}', 'pending')",
    )
    .bind(f.home)
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await
    .unwrap();
    wait_for_without_details(&f, &owner, &["Scan.pdf"]).await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let runs: Vec<(String, String)> =
            sqlx::query_as("SELECT kind, state FROM core.search_reindex_runs")
                .fetch_all(&pool)
                .await
                .unwrap();
        // The folders hold nothing new, so they are left alone.
        if runs == [("files/file".to_owned(), "completed".to_owned())] {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "{runs:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(what_clients_see(&pool).await, seen);
    assert_eq!(document_dates(&pool).await, dates);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_corrected_supplier_replaces_the_old_one() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    save(&f, &owner, id, &bill());
    wait_for_hit(&f, &owner, "Stadtwerke", id).await;

    save(&f, &owner, id, &json!({"supplier": "Waterworks"}));
    wait_for_hit(&f, &owner, "Waterworks", id).await;
    for old in ["Stadtwerke", "84.20", "2026-11-03"] {
        assert_eq!(find(&f, &owner, old), none(), "{old}");
    }

    let removed = f.rest(&owner, "DELETE", &path(id), None);
    assert_eq!(removed.status, 204, "{}", removed.text);
    wait_until_gone(&f, &owner, "Waterworks").await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_the_share_ends_the_match() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let sharee = f.new_member().await;
    let token = member_token(&f, sharee);
    share(&f, f.account, id, sharee, true).await;
    save(&f, &owner, id, &bill());
    wait_for_hit(&f, &token, "Stadtwerke", id).await;
    assert_eq!(read(&f, &token, id).status, 200);

    share(&f, f.account, id, sharee, false).await;

    // No reindex in between: the core checks `view` when the query runs.
    for word in ["Stadtwerke", "84,20", "2026-11-03"] {
        assert_eq!(find(&f, &token, word), none(), "{word}");
    }
    // The filters count nothing either.
    let facets = "/api/v1/search?type=files/file&query=Stadtwerke&facets=paperwork_year";
    let counted = f.rest(&token, "GET", facets, None);
    assert_eq!(counted.status, 200, "{}", counted.text);
    let years = counted.body["facets"].to_string();
    assert!(!years.contains("2026"), "{years}");
    assert_eq!(read(&f, &token, id).status, 404);
    wait_for_hit(&f, &owner, "Stadtwerke", id).await;
    f.stop().await;
}

/// The values stand in front of the words, which fill the document alone already.
#[tokio::test(flavor = "multi_thread")]
async fn a_bill_with_the_longest_text_is_still_found() {
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let saved = save(&f, &owner, id, &bill());
    wait_for_hit(&f, &owner, "Stadtwerke", id).await;
    let mut tx = files_tx(&f, f.home).await;
    let hash: Vec<u8> = sqlx::query_scalar("SELECT blob_hash FROM m_files.nodes WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    let mut text = format!("{SENTENCE} ");
    text.push_str(&"wort ".repeat((256 * 1024 - text.len()) / 5));
    content_text::store(&mut tx, &hash, content_text::Status::Text, &text)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let etag = saved["etag"].as_str().unwrap().trim_matches('"').to_owned();
    index_again(&f, f.home, id, etag.parse().unwrap()).await;

    wait_for_hit(&f, &owner, "Zaunpfosten", id).await;
    wait_for_hit(&f, &owner, "Stadtwerke", id).await;
    f.stop().await;
}

/// The values of the test below, as they could be written somewhere. They are long enough that no
/// random ID or folder name holds one by chance.
const SECRETS: [&str; 4] = [
    "Xylophonbau",
    "1987-05-19",
    "7712345678901",
    "77123456789.01",
];

/// The tables of the core and of Files with a row that holds one of `values`, as text or bytes.
async fn tables_holding(pool: &sqlx::PgPool, values: &[&str]) -> Vec<String> {
    let mut pattern = values.join("|");
    for value in values {
        // Bytes print as hex digits.
        pattern.push('|');
        for byte in value.bytes() {
            write!(pattern, "{byte:02x}").unwrap();
        }
    }
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_schema || '.' || table_name FROM information_schema.tables \
         WHERE table_schema IN ('core', 'm_files') AND table_type = 'BASE TABLE' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut holding = Vec::new();
    for table in tables {
        let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} t WHERE t::text ~* $1)");
        let holds: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(&pattern)
            .fetch_one(pool)
            .await
            .unwrap();
        if holds {
            holding.push(table);
        }
    }
    holding
}

/// The secrets stay in `tables` only. A change waits in `core.search_pending` until the search
/// took it over, so this looks again for a while.
async fn only_these_hold(pool: &sqlx::PgPool, tables: &[&str]) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let holding = tables_holding(pool, &SECRETS).await;
        if holding == tables {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "{holding:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_and_events_hold_no_value() {
    let log = Log::start();
    let f = fixture().await;
    let (owner, _, id) = bill_in_a_folder(&f);
    let secret = json!({"supplier": "Xylophonbau", "document_date": "1987-05-19",
                        "amount_minor": 7_712_345_678_901_i64, "currency": "EUR"});
    let saved = save(&f, &owner, id, &secret);
    wait_for_hit(&f, &owner, "Xylophonbau", id).await;
    let mut wrong = secret.clone();
    wrong["currency"] = json!("QQZ-no-money");
    let etag = saved["etag"].as_str().unwrap();
    assert_eq!(put(&f, &owner, id, etag, &wrong).status, 400);
    assert_eq!(put(&f, &owner, id, "\"1\"", &secret).status, 412);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let mut args = secret.clone();
    args["id"] = json!(gid(id));
    args["if_match"] = json!(etag);
    args["idempotency_key"] = json!("save");
    let tool = f.mcp_call(&agent, "files_set_paperwork", &args);
    assert_eq!(tool.structured()["paperwork"], secret);

    // The answer to an assistant is kept for a retry too, but sealed.
    let pool = f.admin_pool().await;
    let own = ["core.search_documents", "m_files.paperwork"];
    only_these_hold(&pool, &own).await;
    // Over REST a request with a key keeps its answer readable until it expires. That is the
    // one other place, and it shows that this looks inside bytes.
    let headers = [
        ("Content-Type", "application/json".to_owned()),
        ("If-Match", read(&f, &owner, id).headers["etag"].clone()),
        ("Idempotency-Key", "\"kept\"".to_owned()),
    ];
    let kept = f.rest_with_headers(
        &owner,
        "PUT",
        &path(id),
        &headers,
        Some(&secret.to_string()),
    );
    assert_eq!(kept.status, 200, "{}", kept.text);
    let with_answer = ["core.idempotency_keys", own[0], own[1]];
    only_these_hold(&pool, &with_answer).await;
    let changed: String = sqlx::query_scalar(
        "SELECT envelope::text FROM core.events \
         WHERE type = 'dev.stube.files.file.updated' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(changed.contains("paperwork"), "{changed}");
    f.stop().await;

    log.holds_none_of(&[
        "xylophonbau",
        "1987-05-19",
        "7712345678901",
        "77123456789.01",
        "qqz-no-money",
    ]);
}
