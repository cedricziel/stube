//! Notebooks over REST and an assistant (notes-app D2 and D3): marked folders, who sees
//! them, and the flat list of notes.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/notes.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod notes;
#[path = "parity/mod.rs"]
mod parity;

use std::collections::BTreeSet;

use notes::{BOOKS, Notes, local};
use parity::Reply;
use serde_json::{Value, json};

impl Notes {
    fn books(&self, token: &str) -> Vec<Value> {
        let reply = self.f.rest(token, "GET", BOOKS, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        reply.body["items"].as_array().unwrap().clone()
    }

    fn notes(&self, token: &str, book: &str) -> Reply {
        let id = local(&json!(book)).to_owned();
        self.f
            .rest(token, "GET", &format!("{BOOKS}/{id}/notes"), None)
    }
}

fn names(reply: &Reply) -> BTreeSet<String> {
    assert_eq!(reply.status, 200, "{}", reply.text);
    let items = reply.body["items"].as_array().unwrap();
    items
        .iter()
        .map(|item| item["name"].as_str().unwrap().to_owned())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_becomes_a_notebook_and_back() {
    let n = Notes::new().await;
    let recipes = n.folder(&n.home, "Recipes");
    n.note(&recipes, "Bread.md", "Sunday");

    let made = n.mark(&n.user, &recipes);
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(made.body["id"], json!(recipes));
    assert_eq!(made.body["name"], "Recipes");
    assert_eq!(n.mark(&n.user, &recipes).status, 200);
    assert_eq!(n.books(&n.user), std::slice::from_ref(&made.body));

    let one = format!("{BOOKS}/{}", local(&made.body["id"]));
    for _ in 0..2 {
        assert_eq!(n.f.rest(&n.user, "DELETE", &one, None).status, 204);
    }
    assert_eq!(n.books(&n.user), Vec::<Value>::new());
    let children = format!("/api/files/v1/folders/{}/children", local(&made.body["id"]));
    let left = n.f.rest(&n.user, "GET", &children, None);
    assert_eq!(names(&left), set(&["Bread.md"]));

    let note = n.note(&n.home, "Loose.md", "Sunday");
    assert_eq!(n.mark(&n.user, &note).status, 409);
    assert_eq!(n.mark(&n.user, &n.home).status, 400);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_notebook_is_private() {
    let n = Notes::new().await;
    let (_, other, _) = n.other().await;
    let made =
        n.f.rest(&n.user, "POST", BOOKS, Some(json!({"name": "Diary"})));
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(made.body["own"], true);
    assert_eq!(made.body["shared"], false);
    assert_eq!(made.body["can_edit"], true);
    assert_eq!(n.books(&other), Vec::<Value>::new());
    let id = made.body["id"].as_str().unwrap();
    assert_eq!(n.notes(&other, id).status, 404);
    let again =
        n.f.rest(&n.user, "POST", BOOKS, Some(json!({"name": "diary"})));
    assert_eq!(again.status, 409, "{}", again.text);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_request_makes_one_notebook() {
    let n = Notes::new().await;
    let first = json!({"name": "Notes", "ensure": true});
    let ensure = || n.f.rest(&n.user, "POST", BOOKS, Some(first.clone()));
    let replies: Vec<Reply> = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..3).map(|_| scope.spawn(ensure)).collect();
        calls.into_iter().map(|call| call.join().unwrap()).collect()
    });
    for reply in &replies {
        assert!(matches!(reply.status, 200 | 201), "{}", reply.text);
        assert_eq!(reply.body["id"], replies[0].body["id"]);
    }
    assert_eq!(n.books(&n.user).len(), 1);

    let keyed = || {
        let body = Some(json!({"name": "Garden"}));
        n.f.rest_with_idempotency(&n.user, "POST", BOOKS, body, "garden")
    };
    let made = keyed();
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(keyed().body, made.body);
    assert_eq!(n.books(&n.user).len(), 2);
    n.trash(made.body["id"].as_str().unwrap());
    assert_eq!(keyed().status, 404);
    assert_eq!(n.books(&n.user).len(), 1);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_existing_folder_becomes_the_first_notebook() {
    let n = Notes::new().await;
    let notes = n.folder(&n.home, "notes");
    let made = n.f.rest(
        &n.user,
        "POST",
        BOOKS,
        Some(json!({"name": "Notes", "ensure": true})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(made.body["id"], json!(notes));
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn listing_makes_nothing() {
    let n = Notes::new().await;
    assert_eq!(n.books(&n.user), Vec::<Value>::new());
    assert_eq!(n.books(&n.user), Vec::<Value>::new());
    let children = format!("/api/files/v1/folders/{}/children", local(&json!(n.home)));
    let home = n.f.rest(&n.user, "GET", &children, None);
    assert_eq!(home.body["items"], json!([]));
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_cannot_mark_a_folder() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let trips = n.folder(&n.home, "Trips");
    assert_eq!(n.mark(&other, &trips).status, 404);
    n.share(&trips, account, "viewer");
    assert_eq!(n.mark(&other, &trips).status, 403);
    assert_eq!(n.mark(&n.user, &trips).status, 201);
    let one = format!("{BOOKS}/{}", local(&json!(trips)));
    assert_eq!(n.f.rest(&other, "DELETE", &one, None).status, 403);
    assert_eq!(n.books(&n.user).len(), 1);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_member_sees_only_the_shared_notebook() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let trips = n.folder(&n.home, "Trips");
    let diary = n.folder(&n.home, "Diary");
    for folder in [&trips, &diary] {
        assert_eq!(n.mark(&n.user, folder).status, 201);
    }
    n.share(&trips, account, "viewer");

    let seen = n.books(&other);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["id"], json!(trips));
    assert_eq!(seen[0]["own"], false);
    assert_eq!(seen[0]["can_edit"], false);
    let mine = n.books(&n.user);
    let shared: Vec<_> = mine.iter().map(|b| (&b["name"], &b["shared"])).collect();
    assert_eq!(
        shared,
        [
            (&json!("Diary"), &json!(false)),
            (&json!("Trips"), &json!(true))
        ]
    );
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_text_of_a_private_notebook_leaves_no_trace_in_a_search() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let garden = n.folder(&n.home, "Garden");
    let diary = n.folder(&n.home, "Diary");
    for folder in [&garden, &diary] {
        assert_eq!(n.mark(&n.user, folder).status, 201);
    }
    n.share(&garden, account, "viewer");
    let beans = n.note(&garden, "Beans.md", "Sow next to the Meerrettich.");
    // More than one search looks at, so what it says about the rest shows too. Uploaded, because
    // an assistant may not call this many tools at once.
    for day in 0..205 {
        n.upload(&diary, &format!("{day}.md"), "Meerrettich, Meerrettich!");
    }
    let search = |token: &str, folder: &str| {
        let path = format!("/api/files/v1/search?q=meerrettich&media=text&folder={folder}");
        n.f.rest(token, "GET", &path, None)
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let mine = search(&n.user, &diary);
        let theirs = search(&other, &garden);
        if mine.body["truncated"] == true && theirs.body["items"] != json!([]) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "never found: {}",
            theirs.text
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }

    assert_eq!(search(&n.user, &garden).body["truncated"], true);
    let seen = search(&other, &garden);
    assert_eq!(seen.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(seen.body["items"][0]["id"], json!(beans));
    assert_eq!(seen.body["truncated"], false);
    assert_eq!(seen.body["next_cursor"], Value::Null);
    assert_eq!(search(&other, &diary).status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn revoked_access_removes_the_notebook() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let trips = n.folder(&n.home, "Trips");
    n.mark(&n.user, &trips);
    let share = n.share(&trips, account, "editor");
    assert_eq!(n.books(&other)[0]["can_edit"], true);
    assert_eq!(n.notes(&other, &trips).status, 200);

    let path = format!("/api/v1/shares/{share}");
    assert_eq!(n.f.rest(&n.user, "DELETE", &path, None).status, 204);
    assert_eq!(n.books(&other), Vec::<Value>::new());
    assert_eq!(n.notes(&other, &trips).status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_has_no_notebooks_and_a_path_from_what_is_shared() {
    let n = Notes::new().await;
    let trips = n.folder(&n.home, "Trips");
    n.mark(&n.user, &trips);
    let link = n.f.rest(
        &n.user,
        "POST",
        "/api/v1/share-links",
        Some(json!({"object": trips, "role": "viewer"})),
    );
    assert_eq!(link.status, 201, "{}", link.text);
    let redeemed = n.f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": link.body["token"]})),
    );
    let token = redeemed.body["access_token"].as_str().unwrap();
    assert_eq!(n.f.rest(token, "GET", BOOKS, None).status, 403);
    assert_eq!(n.notes(token, &trips).status, 403);

    // Files follows links with this instead: it begins at the folder that is shared.
    let start = n.note(&trips, "Start.md", "Sunday");
    let (account, other, _) = n.other().await;
    n.share(&trips, account, "viewer");
    let path = format!("/api/files/v1/nodes/{}/path", local(&json!(start)));
    for guest in [token, &other] {
        let seen = n.f.rest(guest, "GET", &path, None);
        assert_eq!(seen.status, 200, "{}", seen.text);
        let ids: Vec<&Value> = seen.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| &item["id"])
            .collect();
        assert_eq!(ids, [&json!(trips), &json!(start)]);
    }
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_are_listed_with_their_folders() {
    let n = Notes::new().await;
    let book = n.folder(&n.home, "Notes");
    let house = n.folder(&book, "House");
    let roof = n.note(&house, "Roof.MD", "Sunday");
    n.note(&book, "Start.markdown", "Sunday");
    n.note(&book, "Plan.pdf", "Sunday");
    assert_eq!(n.notes(&n.user, &book).status, 404, "not a notebook yet");
    n.mark(&n.user, &book);

    let all = n.notes(&n.user, &book);
    assert_eq!(names(&all), set(&["House", "Roof.MD", "Start.markdown"]));
    let items = all.body["items"].as_array().unwrap();
    let found = items.iter().find(|item| item["id"] == json!(roof)).unwrap();
    assert_eq!(found["parent"], json!(house));
    assert_eq!(found["kind"], "file");

    let mut paged = Vec::new();
    let mut cursor = String::new();
    loop {
        let path = format!(
            "{BOOKS}/{}/notes?limit=1{cursor}",
            local(&json!(book)).to_owned()
        );
        let page = n.f.rest(&n.user, "GET", &path, None);
        assert_eq!(page.status, 200, "{}", page.text);
        paged.extend(page.body["items"].as_array().unwrap().clone());
        let Some(next) = page.body["next_cursor"].as_str() else {
            break;
        };
        cursor = format!("&cursor={next}");
    }
    assert_eq!(&paged, items);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unchanged_list_is_not_sent_again() {
    let n = Notes::new().await;
    let book = n.folder(&n.home, "Notes");
    let house = n.folder(&book, "House");
    let roof = n.note(&house, "Roof.md", "Sunday");
    n.mark(&n.user, &book);
    let path = format!("{BOOKS}/{}/notes?limit=1", local(&json!(book)));
    let mut etag = String::new();
    let mut ask = || {
        let headers = [("If-None-Match", etag.clone())];
        let reply = n.f.rest_with_headers(&n.user, "GET", &path, &headers, None);
        if let Some(next) = reply.headers.get("etag") {
            next.clone_into(&mut etag);
        }
        reply.status
    };
    assert_eq!((ask(), ask()), (200, 304));
    n.note(&n.home, "Elsewhere.md", "Sunday");
    assert_eq!(ask(), 304, "a change outside the notebook");
    n.note(&house, "Cellar.md", "Sunday");
    assert_eq!((ask(), ask()), (200, 304));
    n.trash(&roof);
    assert_eq!((ask(), ask()), (200, 304));
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dot_folders_are_left_out() {
    let n = Notes::new().await;
    let book = n.folder(&n.home, "Notes");
    let settings = n.folder(&book, ".settings");
    let deeper = n.folder(&settings, "themes");
    n.note(&deeper, "Readme.md", "Sunday");
    n.note(&book, ".draft.md", "Sunday");
    n.note(&book, "Start.md", "Sunday");
    n.mark(&n.user, &book);
    assert_eq!(names(&n.notes(&n.user, &book)), set(&["Start.md"]));
    n.f.stop().await;
}

/// Asks for each item alone, as the caller, and keeps those that answer.
fn one_by_one(n: &Notes, token: &str, ids: &[&String]) -> BTreeSet<String> {
    ids.iter()
        .filter(|id| {
            let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
            n.f.rest(token, "GET", &path, None).status == 200
        })
        .map(|id| (*id).clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_is_what_each_item_answers() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let (deep_account, deep, _) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let house = n.folder(&book, "House");
    let roof = n.note(&house, "Roof.md", "Sunday");
    let start = n.note(&book, "Start.md", "Sunday");
    let gone = n.note(&book, "Gone.md", "Sunday");
    let early = n.note(&book, "Gone early.md", "Sunday");
    let old = n.folder(&book, "Old");
    let old_note = n.note(&old, "Old note.md", "Sunday");
    let garden = n.folder(&book, "Garden");
    let beans = n.note(&garden, "Beans.md", "Sunday");
    n.mark(&n.user, &book);
    n.mark(&n.user, &garden);
    // Trashed before the share: `view` reaches it, and still nobody is shown it.
    n.trash(&early);
    n.share(&book, account, "viewer");
    n.share(&roof, deep_account, "viewer");
    n.trash(&gone);
    n.trash(&old);

    let inside = [
        &house, &roof, &start, &gone, &early, &old, &old_note, &garden, &beans,
    ];
    for token in [&n.user, &other] {
        let listed = n.notes(token, &book);
        let ids: BTreeSet<String> = listed.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(ids, one_by_one(&n, token, &inside));
        assert_eq!(ids.len(), 5);
    }
    // A share of one note deeper down opens neither the notebook nor its list.
    assert_eq!(one_by_one(&n, &deep, &inside).len(), 1);
    assert_eq!(n.books(&deep), Vec::<Value>::new());
    assert_eq!(n.notes(&deep, &book).status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_notebook_in_a_trashed_folder_is_not_listed() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let old = n.folder(&n.home, "Old");
    let book = n.folder(&old, "Notes");
    n.note(&book, "Start.md", "Sunday");
    n.mark(&n.user, &book);
    n.share(&book, account, "viewer");
    assert_eq!(n.books(&other).len(), 1);
    n.trash(&old);
    for token in [&n.user, &other] {
        assert_eq!(n.books(token), Vec::<Value>::new());
        assert_eq!(n.notes(token, &book).status, 404);
    }
    assert_eq!(n.mark(&n.user, &book).status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_access_the_list_is_not_found() {
    let n = Notes::new().await;
    let (_, other, other_agent) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    n.mark(&n.user, &book);
    let hidden = n.notes(&other, &book);
    let nothing = n.notes(
        &other,
        "stube:files:folder:0190aa00-0000-7000-8000-000000000001",
    );
    assert_eq!((hidden.status, nothing.status), (404, 404));
    assert_eq!(hidden.body["type"], nothing.body["type"]);
    let tool =
        n.f.mcp_call(&other_agent, "files_list_notes", &json!({"id": book}));
    assert_eq!(tool.tool_problem()["status"], 404);
    n.trash(&book);
    assert_eq!(n.notes(&n.user, &book).status, 404);
    assert_eq!(n.books(&n.user), Vec::<Value>::new());
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notebooks_rest_mcp_parity() {
    let n = Notes::new().await;
    let (account, other, other_agent) = n.other().await;
    let call = |tool: &str, args: Value| n.f.mcp_call(&n.agent, tool, &args);
    let args = json!({"name": "Notes", "idempotency_key": "first"});
    let made = call("files_create_notebook", args.clone())
        .structured()
        .clone();
    assert_eq!(call("files_create_notebook", args).structured(), &made);
    let id = made["id"].as_str().unwrap().to_owned();
    n.note(&id, "Start.md", "Sunday");
    let trips = n.folder(&n.home, "Trips");
    let marked = call("files_create_notebook", json!({"folder": trips}));
    assert_eq!(marked.structured()["name"], "Trips");
    n.share(&trips, account, "viewer");

    for (user, agent) in [(&n.user, &n.agent), (&other, &other_agent)] {
        let tool = n.f.mcp_call(agent, "files_list_notebooks", &json!({}));
        assert_eq!(tool.structured()["items"], json!(n.books(user)));
    }
    assert_eq!(
        call("files_list_notes", json!({"id": id})).structured(),
        &n.notes(&n.user, &id).body
    );
    let denied =
        n.f.mcp_call(&other_agent, "files_remove_notebook", &json!({"id": trips}));
    assert_eq!(denied.tool_problem()["status"], 403);
    let removed = call("files_remove_notebook", json!({"id": id}));
    assert!(removed.tool_problem().is_null(), "{}", removed.text);
    assert_eq!(n.books(&n.user).len(), 1);
    n.f.stop().await;
}

impl Notes {
    /// Every item in the folder: its path, version and text.
    fn copy_of(&self, folder: &str, at: &str) -> BTreeSet<(String, String, String)> {
        let path = format!("/api/files/v1/folders/{}/children", local(&json!(folder)));
        let reply = self.f.rest(&self.user, "GET", &path, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        let mut all = BTreeSet::new();
        for item in reply.body["items"].as_array().unwrap() {
            let id = item["id"].as_str().unwrap();
            let name = format!("{at}/{}", item["name"].as_str().unwrap());
            if item["kind"] == "folder" {
                all.extend(self.copy_of(id, &name));
                all.insert((name, id.to_owned(), String::new()));
                continue;
            }
            let content = format!("/api/files/v1/files/{}/content", local(&item["id"]));
            let text = self.f.rest(&self.user, "GET", &content, None);
            assert_eq!(text.status, 200, "{}", text.text);
            all.insert((name, format!("{id} {}", item["version"]), text.text));
        }
        all
    }

    /// The names of the notes that link here, once there are any.
    async fn linked_from(&self, token: &str, id: &str) -> Vec<Value> {
        let path = format!("/api/files/v1/files/{}/note-links", local(&json!(id)));
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let reply = self.f.rest(token, "GET", &path, None);
            assert_eq!(reply.status, 200, "{}", reply.text);
            let items = reply.body["linked_from"].as_array().unwrap();
            if !items.is_empty() {
                return items.iter().map(|item| item["name"].clone()).collect();
            }
            assert!(tokio::time::Instant::now() < deadline, "no links were read");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_notebook_comes_in_and_goes_out_unchanged() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let garden = n.folder(&n.home, "Garden");
    let beds = n.folder(&garden, "Beds");
    let settings = n.folder(&garden, ".settings");
    n.note(&settings, "app.json", "{\"theme\": \"dark\"}");
    n.note(
        &garden,
        "Start.md",
        "\u{feff}---\r\ntags: [plan]\r\n---\r\n\r\nSee [[Beans]] and [[Not yet]].  \r\n",
    );
    let beans = n.note(
        &beds,
        "Beans.md",
        "Sow in May. #spring\n\n[Back](../Start.md)",
    );
    let diary = n.folder(&n.home, "Diary");
    n.note(&diary, "Monday.md", "[[Beans]] #secret");
    let before = n.copy_of(&garden, "");
    assert_eq!(before.len(), 5, "{before:?}");

    assert_eq!(n.mark(&n.user, &garden).status, 201);
    assert_eq!(n.mark(&n.user, &diary).status, 201);
    assert_eq!(
        names(&n.notes(&n.user, &garden)),
        set(&["Beds", "Beans.md", "Start.md"])
    );
    assert_eq!(n.linked_from(&n.user, &beans).await, [json!("Start.md")]);

    n.share(&garden, account, "viewer");
    let seen = n.books(&other);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["name"], "Garden");
    assert_eq!(n.linked_from(&other, &beans).await, [json!("Start.md")]);
    assert_eq!(n.notes(&other, &diary).status, 404);

    let one = format!("{BOOKS}/{}", local(&json!(garden)));
    assert_eq!(n.f.rest(&n.user, "DELETE", &one, None).status, 204);
    assert_eq!(n.books(&other), Vec::<Value>::new());
    assert_eq!(n.copy_of(&garden, ""), before);
    n.f.stop().await;
}
