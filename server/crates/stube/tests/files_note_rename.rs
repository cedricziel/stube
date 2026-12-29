//! Renaming a note keeps the links to it (notes-app D6), over the real server.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/notes.rs"]
mod notes;
#[path = "parity/mod.rs"]
mod parity;

use std::sync::atomic::{AtomicUsize, Ordering};

use notes::{Notes, local};
use parity::Reply;
use serde_json::{Value, json};

impl Notes {
    fn rename(&self, token: &str, id: &str, body: Value) -> Reply {
        let path = format!("/api/files/v1/files/{}/note-rename", local(&json!(id)));
        self.f.rest(token, "POST", &path, Some(body))
    }

    /// Renames as the owner; how many notes changed, and how many did not.
    fn renamed(&self, id: &str, name: &str) -> (i64, i64) {
        let done = self.rename(&self.user, id, json!({"name": name}));
        assert_eq!(done.status, 200, "{}", done.text);
        counts(&done)
    }

    fn read(&self, id: &str) -> Value {
        let args = json!({"id": id});
        self.f
            .mcp_call(&self.agent, "files_read", &args)
            .structured()
            .clone()
    }

    fn text(&self, id: &str) -> String {
        self.read(id)["content"].as_str().unwrap().to_owned()
    }

    fn name(&self, id: &str) -> String {
        let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
        let node = self.f.rest(&self.user, "GET", &path, None);
        node.body["name"].as_str().unwrap().to_owned()
    }

    fn book(&self) -> String {
        let book = self.folder(&self.home, "Notes");
        self.mark(&self.user, &book);
        book
    }
}

fn counts(reply: &Reply) -> (i64, i64) {
    let count = |field: &str| reply.body[field].as_i64().unwrap();
    (count("changed"), count("not_changed"))
}

#[tokio::test(flavor = "multi_thread")]
async fn links_follow_a_rename() {
    let n = Notes::new().await;
    let book = n.book();
    let trips = n.folder(&book, "Trips");
    let list = n.note(&trips, "Packing list.md", "Myself: [[Packing list]]");
    let trip = n.note(
        &book,
        "Trip.md",
        "See [[packing list#Shoes|shoes]] and [[Trips/Packing list.md]].\r\n`[[Packing list]]`",
    );
    let other = n.note(&book, "Other.md", "[[Packing lists]]");
    let before = n.read(&other);

    let asked = n.rename(
        &n.user,
        &list,
        json!({"name": "What to pack", "dry_run": true}),
    );
    assert_eq!(asked.status, 200, "{}", asked.text);
    assert_eq!(counts(&asked), (2, 0));
    assert_eq!(asked.body["links_checked"], true);
    assert_eq!(n.name(&list), "Packing list.md");

    assert_eq!(n.renamed(&list, "What to pack"), (2, 0));
    assert_eq!(n.name(&list), "What to pack.md");
    assert_eq!(
        n.text(&trip),
        "See [[What to pack#Shoes|shoes]] and [[Trips/What to pack.md]].\r\n`[[Packing list]]`"
    );
    assert_eq!(n.text(&list), "Myself: [[What to pack]]");
    assert_eq!(n.read(&other), before);
    let versions =
        n.f.mcp_call(&n.agent, "files_versions", &json!({"id": trip}));
    let kept = versions.structured()["items"].as_array().unwrap();
    assert_eq!(kept.len(), 1, "the text before is an earlier version");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_of_the_same_name_keeps_its_links() {
    let n = Notes::new().await;
    let book = n.book();
    let house = n.folder(&book, "House");
    let garden = n.folder(&book, "Garden");
    let list = n.note(&house, "List.md", "house");
    n.note(&garden, "List.md", "garden");
    n.note(&garden, "Tools.md", "garden");
    let near = n.note(&garden, "Near.md", "[[List]] and [[House/List]]");
    assert_eq!(n.renamed(&list, "Tools"), (1, 0));
    // `[[List]]` meant the one beside it. Another note already has the new name there, so
    // the link says which one is meant.
    assert_eq!(n.text(&near), "[[List]] and [[House/Tools]]");

    let house = n.note(&house, "Paint.md", "white");
    let start = n.note(&garden, "Start.md", "[[Paint]]");
    n.note(&garden, "Colour.md", "red");
    assert_eq!(n.renamed(&house, "Colour"), (1, 0));
    assert_eq!(n.text(&start), "[[House/Colour]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_i_may_only_view_stay() {
    let n = Notes::new().await;
    let (account, other, other_agent) = n.other().await;
    let book = n.book();
    let shared = n.folder(&book, "Shared");
    let list = n.note(&shared, "List.md", "Shoes");
    let mine = n.note(&book, "Mine.md", "[[List]]");
    let theirs = n.note(&shared, "Theirs.md", "[[List]]");
    n.share(&book, account, "viewer");
    // A rename needs the folder too, and what it would do is not told without that.
    for with_note in [false, true] {
        if with_note {
            n.share(&list, account, "editor");
        }
        for dry_run in [true, false] {
            let body = json!({"name": "Shoes", "dry_run": dry_run});
            let refused = n.rename(&other, &list, body);
            assert_eq!(refused.status, 403, "{}", refused.text);
        }
    }
    n.share(&shared, account, "editor");

    let done = n.rename(&other, &list, json!({"name": "Shoes"}));
    assert_eq!(done.status, 200, "{}", done.text);
    assert_eq!(counts(&done), (1, 1));
    assert_eq!(n.text(&mine), "[[List]]");
    assert_eq!(n.text(&theirs), "[[Shoes]]");
    let read =
        n.f.mcp_call(&other_agent, "files_read", &json!({"id": theirs}));
    assert_eq!(read.structured()["content"], "[[Shoes]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_in_the_trash_stay() {
    let n = Notes::new().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let list = n.note(&book, "List.md", "Shoes");
    let gone = n.note(&book, "Gone.md", "[[List]]");
    let below = n.note(&old, "Below.md", "[[List]]");
    n.trash(&gone);
    n.trash(&old);
    assert_eq!(n.renamed(&list, "Shoes"), (0, 0));
    for (id, trashed) in [(&gone, &gone), (&below, &old)] {
        let path = format!("/api/files/v1/trash/{}/restore", local(&json!(trashed)));
        let back = n.f.rest(&n.user, "POST", &path, Some(json!({})));
        assert_eq!(back.status, 200, "{}", back.text);
        assert_eq!(n.text(id), "[[List]]");
    }
    n.f.stop().await;
}

/// Whoever sees only a part could change a link that others read as a nearer note.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_sees_only_a_part_renames_only_the_file() {
    let n = Notes::new().await;
    let (account, other, other_agent) = n.other().await;
    let book = n.book();
    let trips = n.folder(&book, "Trips");
    let list = n.note(&trips, "List.md", "Shoes");
    let trip = n.note(&trips, "Trip.md", "[[List]]");
    n.share(&list, account, "editor");
    for dry_run in [true, false] {
        let done = n.rename(&other, &list, json!({"name": "Shoes", "dry_run": dry_run}));
        assert_eq!(
            done.status, 404,
            "they cannot see its folder: {}",
            done.text
        );
    }
    n.share(&trips, account, "editor");
    for dry_run in [true, false] {
        let done = n.rename(&other, &list, json!({"name": "Shoes", "dry_run": dry_run}));
        assert_eq!(done.status, 200, "{}", done.text);
        assert_eq!(counts(&done), (0, 0), "nothing says that a link may exist");
        assert_eq!(done.body["links_checked"], false);
    }
    let mut args =
        json!({"id": list, "name": "Boots", "dry_run": true, "idempotency_key": "count"});
    let counted = n.f.mcp_call(&other_agent, "files_rename_note", &args);
    let wanted = json!({"id": list, "name": "Boots.md", "changed": 0, "not_changed": 0,
        "links_checked": false});
    assert_eq!(counted.structured(), &wanted);
    args["dry_run"] = json!(false);
    args["idempotency_key"] = json!("rename");
    let done = n.f.mcp_call(&other_agent, "files_rename_note", &args);
    assert_eq!(done.structured(), &wanted);
    assert_eq!(n.name(&list), "Boots.md");
    assert_eq!(n.text(&trip), "[[List]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_in_no_notebook_is_renamed_alone() {
    let n = Notes::new().await;
    let list = n.note(&n.home, "List.md", "Shoes");
    let trip = n.note(&n.home, "Trip.md", "[[List]]");
    let done = n.rename(&n.user, &list, json!({"name": "Shoes"}));
    assert_eq!(counts(&done), (0, 0));
    // The same answer as for a notebook that the caller cannot see.
    assert_eq!(done.body["links_checked"], false);
    assert_eq!(n.text(&trip), "[[List]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_access_nothing_is_renamed() {
    let n = Notes::new().await;
    let (_, other, other_agent) = n.other().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let taken = n.note(&book, "Taken.md", "Shoes");
    let hidden = n.rename(&other, &list, json!({"name": "Shoes"}));
    assert_eq!(hidden.status, 404);
    assert!(!hidden.text.contains("List"), "{}", hidden.text);
    let args = json!({"id": list, "name": "Shoes", "idempotency_key": "rename"});
    let tool = n.f.mcp_call(&other_agent, "files_rename_note", &args);
    assert_eq!(tool.tool_problem()["status"], 404);
    let conflict = n.rename(&n.user, &list, json!({"name": "taken"}));
    assert_eq!(conflict.status, 409, "{}", conflict.text);
    for name in ["", "a#b", "a/b"] {
        assert_eq!(n.rename(&n.user, &list, json!({"name": name})).status, 400);
    }
    let picture = n.note(&book, "List.txt", "Shoes");
    let refused = n.rename(&n.user, &picture, json!({"name": "Shoes"}));
    assert_eq!(refused.status, 404);
    assert_eq!(
        (n.name(&list), n.name(&taken)),
        ("List.md".into(), "Taken.md".into())
    );
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_rename_changes_nothing() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[[List]]");
    let path = format!("/api/files/v1/files/{}/note-rename", local(&json!(list)));
    let send = || {
        let body = Some(json!({"name": "Shoes"}));
        n.f.rest_with_idempotency(&n.user, "POST", &path, body, "rename")
    };
    let first = send();
    assert_eq!(
        (first.status, counts(&first)),
        (200, (1, 0)),
        "{}",
        first.text
    );
    let after = n.read(&trip);
    let again = send();
    assert_eq!(again.body, first.body);
    assert_eq!(n.read(&trip), after);
    assert_eq!(n.renamed(&list, "Shoes"), (0, 0), "it has the name already");
    n.trash(&list);
    assert_eq!(send().status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_meanwhile_is_kept() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let trips: Vec<String> = (0..12)
        .map(|i| n.note(&book, &format!("Trip {i}.md"), "[[List]]"))
        .collect();
    let trip = &trips[6];
    let kept = AtomicUsize::new(0);
    let saved_text = |count: usize| ".".repeat(count);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let (changed, not_changed) = n.renamed(&list, "Shoes");
            assert_eq!(changed + not_changed, 12);
            assert!(not_changed <= 1, "only the note that was saved");
        });
        for i in 0..5 {
            let read = n.read(trip);
            let text = format!("{}.", read["content"].as_str().unwrap());
            let args = json!({"id": trip, "content": text, "if_match": read["content_etag"],
                "idempotency_key": format!("save {i}")});
            let saved = n.f.mcp_call(&n.agent, "files_replace", &args);
            if !saved.structured().is_null() {
                kept.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    // Whichever came first, nothing that was typed is lost.
    assert_eq!(n.name(&list), "Shoes.md");
    let saved = kept.load(Ordering::Relaxed);
    let text = n.text(trip);
    assert!(saved > 0 && text.ends_with(&saved_text(saved)), "{text}");
    let versions =
        n.f.mcp_call(&n.agent, "files_versions", &json!({"id": trip}));
    assert_ne!(versions.structured()["items"], json!([]));
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rename_needs_the_scope_that_stores_content() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[[List]]");
    let scopes = "core:read files:read files:write";
    let user = n.f.token("user", scopes, "/api", n.f.home);
    let agent = n.f.token("agent", scopes, "/mcp", n.f.home);
    for dry_run in [true, false] {
        let rest = n.rename(&user, &list, json!({"name": "Shoes", "dry_run": dry_run}));
        assert_eq!(rest.status, 403, "{}", rest.text);
        let args = json!({"id": list, "name": "Shoes", "dry_run": dry_run,
            "idempotency_key": format!("scope {dry_run}")});
        let tool = n.f.mcp_call(&agent, "files_rename_note", &args);
        assert_eq!(tool.status, 403, "{}", tool.text);
    }
    assert_eq!(n.name(&list), "List.md");
    assert_eq!(n.text(&trip), "[[List]]");
    n.f.stop().await;
}

/// The size of a file is 0 from the moment its content is attached until its upload is settled.
#[tokio::test(flavor = "multi_thread")]
async fn the_limits_count_what_is_read() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    // With the long name the first note takes 15.9 MB, so the second would pass 16 MiB.
    n.upload(&book, "First.md", &"[[List]]\n".repeat(65_000));
    let text = format!("[[List]]\n{}", "a".repeat(999_991));
    n.upload(&book, "Second.md", &text);
    n.upload(&book, "Too long.md", &text.repeat(2));
    // The links are entered by hand, so that no reading of notes is needed for them.
    n.f.admin_sql(&[
        "UPDATE m_files.nodes SET size = 0 WHERE name <> 'List.md' AND kind = 'file'",
        "INSERT INTO m_files.note_marks (household_id, note_id, kind, text, key) \
         SELECT household_id, id, 'link', 'List', 'list' FROM m_files.nodes \
         WHERE size = 0 AND kind = 'file' ON CONFLICT DO NOTHING",
        "INSERT INTO m_files.note_index (household_id, note_id, content_version, rules) \
         SELECT household_id, id, content_version, 1000 FROM m_files.nodes \
         WHERE size = 0 AND kind = 'file' \
         ON CONFLICT (household_id, note_id) DO UPDATE SET rules = 1000, \
           content_version = excluded.content_version, retry_after = NULL",
    ])
    .await;
    // A debug build reads the 16 MB slowly, and more so on a busy machine.
    let patience = std::time::Duration::from_secs(60);
    let path = format!("/api/files/v1/files/{}/note-rename", local(&json!(list)));
    let dry = |name: &str| {
        let body = json!({"name": name, "dry_run": true});
        let done =
            n.f.rest_within(patience, &n.user, "POST", &path, Some(body));
        counts(&done)
    };
    assert_eq!(dry(&"a".repeat(240)), (1, 2));
    assert_eq!(dry("Shoes"), (2, 1));
    n.f.stop().await;
}

/// A new note is saved again while the rename looks for links.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_note_saved_during_the_search_counts() {
    let n = Notes::new().await;
    let book = n.book();
    let saved = n.note(&book, "Saved.md", "[[List]] saved");
    let list = n.note(&book, "List.md", "Shoes");
    n.note(&book, "Trip.md", "[[List]]");
    let dry = json!({"name": "Shoes", "dry_run": true});
    assert_eq!(counts(&n.rename(&n.user, &list, dry)), (2, 0));
    // Newest first, so another note is read before this one.
    n.f.admin_sql(&[
        "CREATE FUNCTION m_files.saved_again() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
         UPDATE m_files.nodes n SET content_version = content_version + 1 \
         WHERE household_id = NEW.household_id AND name = 'Saved.md' AND id <> NEW.note_id \
           AND NOT EXISTS (SELECT FROM m_files.note_index i WHERE i.note_id = n.id); \
         RETURN NULL; END $$",
        "CREATE TRIGGER saved_again AFTER INSERT ON m_files.note_index FOR EACH ROW \
         EXECUTE FUNCTION m_files.saved_again()",
        "WITH gone AS (DELETE FROM m_files.note_index) DELETE FROM m_files.note_marks",
    ])
    .await;
    assert_eq!(n.renamed(&list, "Shoes"), (2, 0));
    assert_eq!(n.text(&saved), "[[Shoes]] saved");
    n.f.stop().await;
}

/// The save arrives after the texts were read and before they are written.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_saved_before_the_write_stays() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let saved = n.note(&book, "Saved.md", "[[List]] saved");
    let trip = n.note(&book, "Trip.md", "[[List]]");
    n.f.admin_sql(&[
        "CREATE FUNCTION m_files.saved_meanwhile() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
         UPDATE m_files.nodes SET content_version = content_version + 1 \
         WHERE household_id = NEW.household_id AND name = 'Saved.md'; RETURN NULL; END $$",
        "CREATE TRIGGER saved_meanwhile AFTER UPDATE OF name ON m_files.nodes FOR EACH ROW \
         WHEN (OLD.name = 'List.md' AND NEW.name = 'Shoes.md') \
         EXECUTE FUNCTION m_files.saved_meanwhile()",
    ])
    .await;
    let asked = n.rename(&n.user, &list, json!({"name": "Shoes", "dry_run": true}));
    assert_eq!(counts(&asked), (2, 0));
    assert_eq!(n.renamed(&list, "Shoes"), (1, 1));
    assert_eq!(n.name(&list), "Shoes.md");
    assert_eq!(n.text(&saved), "[[List]] saved");
    assert_eq!(n.text(&trip), "[[Shoes]]");
    n.f.stop().await;
}

/// The tool can change many notes, so an app without a standing approval asks first.
#[tokio::test(flavor = "multi_thread")]
async fn an_assistant_asks_before_a_rename() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[[List]]");
    n.f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let forms = json!({"elicitation": {"form": {}}});
    let call = |params: Value, can: &Value| {
        n.f.mcp_call_params(&n.agent, "files_rename_note", params, can)
    };
    let args = json!({"id": list, "name": "Shoes", "idempotency_key": "rename"});
    let refused = call(json!({"arguments": args}), &json!({}));
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required"
    );
    let asked = call(json!({"arguments": args}), &forms);
    let result = &asked.body["result"];
    assert_eq!(result["resultType"], "input_required", "{}", asked.text);
    let question = result["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap();
    assert!(
        question.starts_with("Rename note and links to it: ") && question.contains("List.md"),
        "{question}"
    );
    let answer = |action: &str, agreed: bool| {
        let params = json!({"arguments": args, "requestState": result["requestState"],
            "inputResponses": {"confirm": {"action": action, "content": {"confirm": agreed}}}});
        call(params, &forms)
    };
    assert_eq!(
        answer("decline", false).tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-declined"
    );
    assert_eq!(n.name(&list), "List.md");
    assert_eq!(n.text(&trip), "[[List]]");
    let done = answer("accept", true);
    assert_eq!(done.structured()["changed"], 1, "{}", done.text);
    assert_eq!(n.text(&trip), "[[Shoes]]");
    let again = call(json!({"arguments": args}), &forms);
    assert_eq!(again.structured(), done.structured());
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_rest_mcp_parity() {
    let n = Notes::new().await;
    let book = n.book();
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[[List]]");
    let args = |dry_run: bool| {
        json!({"id": list, "name": "Shoes", "dry_run": dry_run,
            "idempotency_key": format!("rename {dry_run}")})
    };
    let tool = n.f.mcp_call(&n.agent, "files_rename_note", &args(true));
    let rest = n.rename(&n.user, &list, json!({"name": "Shoes", "dry_run": true}));
    assert_eq!(tool.structured(), &rest.body);
    let args = args(false);
    let call = || {
        let tool = n.f.mcp_call(&n.agent, "files_rename_note", &args);
        tool.structured().clone()
    };
    let done = call();
    assert_eq!(done, rest.body);
    assert_eq!(call(), done);
    assert_eq!(n.text(&trip), "[[Shoes]]");
    n.f.stop().await;
}
