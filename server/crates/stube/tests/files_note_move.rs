//! Moving a note within its notebook keeps every link leading where it led (notes-app D6a), over
//! the real server.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/note_texts.rs"]
mod note_texts;
#[expect(dead_code, reason = "helpers the other test binaries use")]
#[path = "common/notes.rs"]
mod notes;
#[path = "parity/mod.rs"]
mod parity;

use std::time::Duration;

use note_texts::counts;
use notes::{Notes, local};
use parity::Reply;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;

impl Notes {
    fn try_move(&self, token: &str, id: &str, body: Value) -> Reply {
        let path = format!("/api/files/v1/files/{}/note-move", local(&json!(id)));
        let patience = Duration::from_secs(40);
        self.f
            .rest_within(patience, token, "POST", &path, Some(body))
    }

    /// Moves as the owner, after a look at what it would do, which must say the same.
    fn moved(&self, id: &str, parent: &str) -> Reply {
        let asked = self.try_move(&self.user, id, json!({"parent": parent, "dry_run": true}));
        assert_eq!(asked.status, 200, "{}", asked.text);
        let done = self.try_move(&self.user, id, json!({"parent": parent}));
        assert_eq!(done.status, 200, "{}", done.text);
        assert_eq!(counts(&asked), counts(&done));
        assert_eq!(asked.body["kept"], done.body["kept"]);
        assert_eq!(self.parent(id), parent);
        done
    }

    fn undone(&self, id: &str, parent: &str, first: &Reply) -> Reply {
        let body = json!({"parent": parent, "undo": first.body["changes"]});
        let done = self.try_move(&self.user, id, body);
        assert_eq!(done.status, 200, "{}", done.text);
        assert_eq!(self.parent(id), parent);
        done
    }

    fn parent(&self, id: &str) -> String {
        let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
        let node = self.f.rest(&self.user, "GET", &path, None);
        node.body["parent"].as_str().unwrap().to_owned()
    }

    fn write(&self, id: &str, text: &str) {
        let read = self.read(id);
        let args = json!({"id": id, "content": text, "if_match": read["content_etag"],
            "idempotency_key": format!("{id} {text}")});
        let done = self.f.mcp_call(&self.agent, "files_replace", &args);
        assert!(done.structured()["id"].is_string(), "{}", done.text);
    }
}

fn kept(reply: &Reply) -> Vec<&str> {
    let kept = reply.body["kept"].as_array().unwrap();
    kept.iter()
        .map(|note| note["name"].as_str().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn links_with_a_folder_follow_a_move() {
    let n = Notes::new().await;
    let book = n.book();
    let recipes = n.folder(&book, "Recipes");
    let baking = n.folder(&book, "Baking");
    let bread = n.note(&recipes, "Bread.md", "rye");
    let trip = n.note(
        &book,
        "Trip.md",
        "[[Recipes/Bread#Oven|bake]] [[Bread]]\r\n[x](Recipes/Bread.md#oven \"B\") `[[Recipes/Bread]]`",
    );
    let other = n.note(
        &book,
        "Other.md",
        "[[Recipes/Breads]] [[Bread]] [y](Bread.md)",
    );
    let before = n.read(&other);
    let done = n.moved(&bread, &baking);
    assert_eq!(counts(&done), (1, 0));
    assert_eq!(done.body["links_checked"], true);
    assert_eq!(
        n.text(&trip),
        "[[Baking/Bread#Oven|bake]] [[Bread]]\r\n[x](Baking/Bread.md#oven \"B\") `[[Recipes/Bread]]`"
    );
    assert_eq!(n.read(&other), before);
    let versions =
        n.f.mcp_call(&n.agent, "files_versions", &json!({"id": trip}));
    let kept = versions.structured()["items"].as_array().unwrap();
    assert_eq!(kept.len(), 1, "the text before is an earlier version");

    assert_eq!(counts(&n.moved(&bread, &book)), (1, 0));
    assert!(
        n.text(&trip)
            .starts_with("[[Bread#Oven|bake]] [[Bread]]\r\n[x](Bread.md#oven")
    );
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_would_lead_elsewhere_gets_its_folder() {
    let n = Notes::new().await;
    let book = n.book();
    let recipes = n.folder(&book, "Recipes");
    let old = n.folder(&n.folder(&book, "Old"), "2025");
    let bread = n.note(&recipes, "Bread.md", "rye");
    let cakes = n.folder(&book, "Cakes");
    n.note(&cakes, "Bread.md", "sweet");
    let trip = n.note(&recipes, "Trip.md", "[[Bread]]");
    assert_eq!(counts(&n.moved(&bread, &old)), (1, 0));
    assert_eq!(n.text(&trip), "[[2025/Bread]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_moved_note_takes_no_links_of_another() {
    let n = Notes::new().await;
    let book = n.book();
    let recipes = n.folder(&book, "Recipes");
    let baking = n.folder(&book, "Baking");
    let cakes = n.folder(&book, "Cakes");
    n.note(&cakes, "Bread.md", "sweet");
    let bread = n.note(&recipes, "Bread.md", "rye");
    let plan = n.note(&baking, "Plan.md", "[[Bread]] [[Recipes/Bread]] [[Salt]]");
    assert_eq!(counts(&n.moved(&bread, &baking)), (1, 0));
    assert_eq!(n.text(&plan), "[[Cakes/Bread]] [[Baking/Bread]] [[Salt]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_moved_note_keeps_its_own_links_and_pictures() {
    let n = Notes::new().await;
    let book = n.book();
    let recipes = n.folder(&book, "Recipes");
    let baking = n.folder(&book, "Baking");
    let picture = |parent: &str| {
        let args = json!({"parent": parent, "name": "Map.png", "content": "png",
            "media_type": "image/png"});
        let made = n.f.mcp_call(&n.agent, "files_write", &args);
        made.structured()["id"].as_str().unwrap().to_owned()
    };
    let map = picture(&recipes);
    n.note(&recipes, "Yeast.md", "dry");
    let text = "![x](Map.png) [y](Yeast.md) ![[Map.png]] [[Yeast]] [me](Bread.md) \
                [z](https://example.org) [gone](Gone.md)";
    let bread = n.note(&recipes, "Bread.md", text);
    assert_eq!(counts(&n.moved(&bread, &baking)), (1, 0));
    let after = "![x](../Recipes/Map.png) [y](../Recipes/Yeast.md) ![[Map.png]] [[Yeast]] \
                 [me](Bread.md) [z](https://example.org) [gone](../Recipes/Gone.md)";
    assert_eq!(n.text(&bread), after);
    assert_eq!(n.parent(&map), recipes);

    // Back again, every address still leads where it did, so none is written anew.
    n.moved(&bread, &recipes);
    assert_eq!(n.text(&bread), after);
    // Where other files have these names, the links say which ones are meant.
    picture(&baking);
    n.note(&baking, "Yeast.md", "fresh");
    assert_eq!(counts(&n.moved(&bread, &baking)), (1, 0));
    let named = after
        .replace("[[Map", "[[Recipes/Map")
        .replace("[[Yeast", "[[Recipes/Yeast");
    assert_eq!(n.text(&bread), named);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_without_a_folder_to_name_is_named_before() {
    let n = Notes::new().await;
    let book = n.book();
    let baking = n.folder(&book, "Baking");
    let recipes = n.folder(&book, "Recipes");
    n.note(&book, "Bread.md", "sweet");
    let bread = n.note(&recipes, "Bread.md", "rye");
    // It means the Bread directly in the notebook, which no folder names.
    let plan = n.note(&baking, "Plan.md", "[[Bread]]");
    let done = n.moved(&bread, &baking);
    assert_eq!(counts(&done), (0, 1));
    assert_eq!(kept(&done), ["Plan.md"]);
    assert_eq!(done.body["kept"][0]["id"], json!(plan));
    assert_eq!(n.text(&plan), "[[Bread]]");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_another_notebook_is_refused() {
    let n = Notes::new().await;
    let book = n.book();
    let bread = n.note(&book, "Bread.md", "rye");
    let other = n.folder(&n.home, "Other");
    n.mark(&n.user, &other);
    let hidden = n.folder(&book, ".trash");
    for parent in [&other, &n.home, &hidden] {
        for change_links in [true, false] {
            let body = json!({"parent": parent, "change_links": change_links});
            let refused = n.try_move(&n.user, &bread, body);
            assert_eq!(refused.status, 409, "{}", refused.text);
            let kind = "urn:stube:problem:files:other-notebook";
            assert_eq!(refused.body["type"], kind);
        }
    }
    assert_eq!(n.parent(&bread), book);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_sees_only_a_part_moves_only_the_file() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.book();
    let trips = n.folder(&book, "Trips");
    let old = n.folder(&trips, "Old");
    let list = n.note(&trips, "List.md", "![x](Map.png)");
    let trip = n.note(&trips, "Trip.md", "[[Trips/List]] [a](List.md)");
    n.note(&book, "Secret.md", "[[Trips/List]]");
    n.share(&trips, account, "editor");
    // The same words for a note in no notebook.
    let loose = n.folder(&n.home, "Loose");
    let inner = n.folder(&loose, "Inner");
    let note = n.note(&loose, "List.md", "![x](Map.png)");
    n.share(&loose, account, "editor");
    for dry_run in [true, false] {
        let send = |id: &str, parent: &str| {
            let done = n.try_move(&other, id, json!({"parent": parent, "dry_run": dry_run}));
            assert_eq!(done.status, 200, "{}", done.text);
            let mut body = done.body;
            for field in ["id", "parent"] {
                body.as_object_mut().unwrap().remove(field);
            }
            body
        };
        let wanted = json!({"changed": 0, "not_changed": 0, "kept": [], "changes": [],
            "links_checked": false, "too_many_links": false});
        assert_eq!(send(&list, &old), wanted);
        assert_eq!(send(&note, &inner), wanted);
    }
    assert_eq!(n.parent(&list), old);
    assert_eq!(n.text(&list), "![x](Map.png)");
    assert_eq!(n.text(&trip), "[[Trips/List]] [a](List.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_i_may_only_view_are_named_and_stay() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.book();
    let shared = n.folder(&book, "Shared");
    let old = n.folder(&shared, "Old");
    let list = n.note(&shared, "List.md", "Shoes");
    let mine = n.note(&book, "Mine.md", "[[Shared/List]] [a](Shared/List.md)");
    let theirs = n.note(&shared, "Theirs.md", "[a](List.md)");
    n.share(&book, account, "viewer");
    n.share(&shared, account, "editor");
    let done = n.try_move(&other, &list, json!({"parent": old}));
    assert_eq!(counts(&done), (1, 1), "{}", done.text);
    assert_eq!(kept(&done), ["Mine.md"]);
    assert_eq!(n.text(&mine), "[[Shared/List]] [a](Shared/List.md)");
    assert_eq!(n.text(&theirs), "[a](Old/List.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_links_are_refused_before_anything_changes() {
    let n = Notes::new().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[a](List.md)");
    let dry = json!({"parent": old, "dry_run": true});
    assert_eq!(counts(&n.try_move(&n.user, &list, dry.clone())), (1, 0));
    // The same note 201 times more, already read for links, and one of them hidden.
    n.f.admin_sql(&[
        "INSERT INTO m_files.nodes SELECT (jsonb_populate_record(n, jsonb_build_object( \
           'id', gen_random_uuid(), 'name', 'Trip ' || g || '.md', \
           'name_key', 'trip ' || g || '.md'))).* \
         FROM m_files.nodes n, generate_series(1, 201) g WHERE n.name = 'Trip.md'",
        "INSERT INTO core.authz_tuples SELECT (jsonb_populate_record(t, jsonb_build_object( \
           'id', gen_random_uuid(), 'object_id', copy.id))).* \
         FROM core.authz_tuples t \
         JOIN m_files.nodes n ON n.id = t.object_id AND n.name = 'Trip.md' \
         JOIN m_files.nodes copy ON copy.name LIKE 'Trip %'",
        "INSERT INTO m_files.note_marks (household_id, note_id, kind, text, key) \
         SELECT household_id, id, 'address', 'List.md', 'list' FROM m_files.nodes \
         WHERE name LIKE 'Trip %'",
        "INSERT INTO m_files.note_index (household_id, note_id, content_version, rules) \
         SELECT household_id, id, content_version, 1000 FROM m_files.nodes \
         WHERE name LIKE 'Trip %'",
        "DELETE FROM core.authz_tuples WHERE object_id = \
           (SELECT id FROM m_files.nodes WHERE name = 'Trip 201.md')",
    ])
    .await;
    let asked = n.try_move(&n.user, &list, dry);
    assert_eq!(counts(&asked), (0, 201));
    assert_eq!(asked.body["too_many_links"], true);
    assert_eq!(kept(&asked).len(), 200);
    let refused = n.try_move(&n.user, &list, json!({"parent": old}));
    assert_eq!(refused.status, 409, "{}", refused.text);
    let kind = "urn:stube:problem:files:too-many-links";
    assert_eq!(refused.body["type"], kind);
    assert_eq!(refused.body["notes"], 201);
    assert_eq!(n.parent(&list), book);
    let alone = json!({"parent": old, "change_links": false});
    let done = n.try_move(&n.user, &list, alone);
    assert_eq!((done.status, counts(&done)), (200, (0, 0)), "{}", done.text);
    assert_eq!(n.parent(&list), old);
    assert_eq!(n.text(&trip), "[a](List.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_move_changes_nothing() {
    let n = Notes::new().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[a](List.md)");
    let path = format!("/api/files/v1/files/{}/note-move", local(&json!(list)));
    let send = || {
        let body = Some(json!({"parent": old}));
        n.f.rest_with_idempotency(&n.user, "POST", &path, body, "move")
    };
    let first = send();
    assert_eq!(
        (first.status, counts(&first)),
        (200, (1, 0)),
        "{}",
        first.text
    );
    let after = n.read(&trip);
    assert_eq!(send().body, first.body);
    assert_eq!(n.read(&trip), after);
    let again = n.try_move(&n.user, &list, json!({"parent": old}));
    assert_eq!((again.status, counts(&again)), (200, (0, 0)), "it is there");
    n.trash(&list);
    assert_eq!(send().status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_is_denied_without_access() {
    let n = Notes::new().await;
    let (account, other, other_agent) = n.other().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let list = n.note(&book, "List.md", "Shoes");
    let trip = n.note(&book, "Trip.md", "[a](List.md)");
    let body = json!({"parent": old});
    let hidden = n.try_move(&other, &list, body.clone());
    assert_eq!(hidden.status, 404);
    assert!(!hidden.text.contains("List"), "{}", hidden.text);
    let args = json!({"id": list, "parent": old, "idempotency_key": "move"});
    let tool = n.f.mcp_call(&other_agent, "files_move_note", &args);
    assert_eq!(tool.tool_problem()["status"], 404);
    // The note alone, then the folder only to look at.
    n.share(&list, account, "editor");
    assert_eq!(n.try_move(&other, &list, body.clone()).status, 404);
    n.share(&book, account, "viewer");
    assert_eq!(n.try_move(&other, &list, body.clone()).status, 403);

    let text = n.note(&book, "List.txt", "Shoes");
    assert_eq!(n.try_move(&n.user, &text, body.clone()).status, 404);
    assert_eq!(
        n.try_move(&n.user, &list, json!({"parent": trip})).status,
        404
    );
    n.note(&old, "list.md", "taken");
    let taken = n.try_move(&n.user, &list, body);
    assert_eq!(taken.status, 409, "{}", taken.text);
    assert_eq!(n.parent(&list), book);
    assert_eq!(n.text(&trip), "[a](List.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn move_rest_mcp_parity() {
    let n = Notes::new().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let list = n.note(&book, "List.md", "![x](Map.png)");
    let trip = n.note(&book, "Trip.md", "[a](List.md)");
    let args = |dry_run: bool| {
        json!({"id": list, "parent": old, "dry_run": dry_run,
            "idempotency_key": format!("move {dry_run}")})
    };
    let tool = n.f.mcp_call(&n.agent, "files_move_note", &args(true));
    let rest = n.try_move(&n.user, &list, json!({"parent": old, "dry_run": true}));
    assert_eq!(tool.structured(), &rest.body);
    let call = |args: &Value| {
        let tool = n.f.mcp_call(&n.agent, "files_move_note", args);
        tool.structured().clone()
    };
    let done = call(&args(false));
    assert_eq!(done["changed"], 2);
    assert_eq!(call(&args(false)), done);
    assert_eq!(n.text(&trip), "[a](Old/List.md)");
    let back = json!({"id": list, "parent": book, "undo": done["changes"],
        "idempotency_key": "back"});
    assert_eq!(call(&back)["changed"], 2);
    assert_eq!(n.text(&trip), "[a](List.md)");
    assert_eq!(n.text(&list), "![x](Map.png)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_puts_every_text_back() {
    let n = Notes::new().await;
    let book = n.book();
    let recipes = n.folder(&book, "Recipes");
    let old = n.folder(&book, "Old");
    let bread = n.note(&recipes, "Bread.md", "![x](<Map.png>)");
    n.note(&book, "Bread.md", "sweet");
    // A move back would find this link still leading to the note, and leave the folder in it.
    let trip = n.note(&recipes, "Trip.md", "[[Bread]] [a](./Bread.md)");
    let done = n.moved(&bread, &old);
    assert_eq!(counts(&done), (2, 0));
    assert_eq!(n.text(&trip), "[[Old/Bread]] [a](../Old/Bread.md)");
    let back = n.undone(&bread, &recipes, &done);
    assert_eq!(counts(&back), (2, 0));
    assert_eq!(n.text(&trip), "[[Bread]] [a](./Bread.md)");
    assert_eq!(n.text(&bread), "![x](<Map.png>)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_keeps_a_change_made_meanwhile() {
    let n = Notes::new().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let bread = n.note(&book, "Bread.md", "rye");
    let trip = n.note(&book, "Trip.md", "[a](Bread.md)");
    let list = n.note(&book, "List.md", "[b](Bread.md)");
    let done = n.moved(&bread, &old);
    n.write(&trip, "By hand: [a](Old/Bread.md)");
    let back = n.undone(&bread, &book, &done);
    assert_eq!(counts(&back), (2, 0));
    assert_eq!(n.text(&trip), "By hand: [a](Bread.md)");
    assert_eq!(n.text(&list), "[b](Bread.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_changes_no_note_i_may_not_edit() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.book();
    let shared = n.folder(&book, "Shared");
    let old = n.folder(&shared, "Old");
    let list = n.note(&old, "List.md", "Shoes");
    let mine = n.note(&book, "Mine.md", "first");
    n.write(&mine, "second");
    let secret = n.note(&n.home, "Secret.md", "first");
    n.write(&secret, "second");
    n.share(&book, account, "viewer");
    n.share(&shared, account, "editor");
    let all = "SELECT id::text, content_version FROM m_files.nodes WHERE kind = 'file'";
    let versions: Vec<(String, i64)> = sqlx::query_as(all)
        .fetch_all(&n.f.admin_pool().await)
        .await
        .unwrap();
    let undo: Vec<Value> = versions
        .iter()
        .map(|(id, version)| json!({"id": format!("stube:files:file:{id}"), "version": version}))
        .collect();
    let done = n.try_move(&other, &list, json!({"parent": shared, "undo": undo}));
    assert_eq!(done.status, 200, "{}", done.text);
    assert!(!done.text.contains("Secret"), "{}", done.text);
    assert_eq!(n.text(&mine), "second");
    assert_eq!(n.text(&secret), "second");
    n.f.stop().await;
}

/// The list comes from the caller, so it may name files that no move has changed.
#[tokio::test(flavor = "multi_thread")]
async fn undo_takes_back_nothing_but_links() {
    let n = Notes::new().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let bread = n.note(&book, "Bread.md", "rye");
    let edited = n.note(&book, "Edited.md", "first [a](Bread.md)");
    let other = n.folder(&n.home, "Other");
    n.mark(&n.user, &other);
    let away = n.note(&other, "Away.md", "[a](One.md)");
    let args = json!({"parent": book, "name": "Plain.txt", "content": "[a](One.md)"});
    let made = n.f.mcp_call(&n.agent, "files_write", &args);
    let plain = made.structured()["id"].as_str().unwrap().to_owned();
    assert_eq!(n.moved(&bread, &old).status, 200);
    n.write(&edited, "second [a](Old/Bread.md)");
    n.write(&away, "[a](Two.md)");
    n.write(&plain, "[a](Two.md)");
    let all = "SELECT 'stube:files:file:' || id, content_version FROM m_files.nodes \
               WHERE kind = 'file'";
    let versions: Vec<(String, i64)> = sqlx::query_as(all)
        .fetch_all(&n.f.admin_pool().await)
        .await
        .unwrap();
    let undo: Vec<Value> = versions
        .iter()
        .map(|(id, version)| json!({"id": id, "version": version}))
        .collect();
    let back = n.try_move(&n.user, &bread, json!({"parent": book, "undo": undo}));
    assert_eq!(back.status, 200, "{}", back.text);
    assert_eq!(n.text(&edited), "second [a](Bread.md)");
    assert_eq!(n.text(&away), "[a](Two.md)");
    assert_eq!(n.text(&plain), "[a](Two.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_puts_no_older_text_back_when_a_save_is_hidden() {
    let n = Notes::new().await;
    let (account, ..) = n.other().await;
    let book = n.book();
    let old = n.folder(&book, "Old");
    let bread = n.note(&book, "Bread.md", "rye");
    let trip = n.note(&book, "Trip.md", "first [a](Bread.md)");
    n.write(&trip, "second [a](Bread.md)");
    let done = n.moved(&bread, &old);
    assert_eq!(n.text(&trip), "second [a](Old/Bread.md)");
    // The save just before the move belongs to somebody else's Home.
    let hide = "UPDATE m_files.note_versions SET owner_account = $1::text::uuid \
                WHERE content_version = (SELECT max(content_version) \
                  FROM m_files.note_versions WHERE file_id = $2::text::uuid)";
    let hidden = sqlx::query(hide)
        .bind(account.uuid().to_string())
        .bind(local(&json!(trip)))
        .execute(&n.f.admin_pool().await)
        .await
        .unwrap();
    assert_eq!(hidden.rows_affected(), 1);
    n.undone(&bread, &book, &done);
    assert_eq!(n.text(&trip), "second [a](Bread.md)");
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_to_a_taken_name_changes_nothing() {
    let n = Notes::new().await;
    let book = n.book();
    let recipes = n.folder(&book, "Recipes");
    let old = n.folder(&book, "Old");
    let bread = n.note(&recipes, "Bread.md", "rye");
    let trip = n.note(&book, "Trip.md", "[a](Recipes/Bread.md)");
    let done = n.moved(&bread, &old);
    let undo = json!({"parent": recipes, "undo": done.body["changes"]});
    let taken = n.note(&recipes, "Bread.md", "another");
    let refused = n.try_move(&n.user, &bread, undo.clone());
    assert_eq!(refused.status, 409, "{}", refused.text);
    n.trash(&taken);
    n.trash(&recipes);
    assert_eq!(n.try_move(&n.user, &bread, undo).status, 404);
    assert_eq!(n.parent(&bread), old);
    assert_eq!(n.text(&trip), "[a](Old/Bread.md)");
    n.f.stop().await;
}
