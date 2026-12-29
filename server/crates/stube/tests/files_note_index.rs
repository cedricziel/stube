//! The links written in notes over the real server (notes-app D5): the job that reads them,
//! and who is told what links to a note.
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

use std::time::Duration;

use notes::{BOOKS, Notes, local};
use parity::Reply;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::{HouseholdTx, TxScope, TxSource as _};
use uuid::Uuid;

type Mark = (String, String, String);

impl Notes {
    /// The module's own view of the household.
    async fn tx(&self) -> HouseholdTx {
        ModuleTxSource::new(self.f.db().clone(), "files")
            .unwrap()
            .begin(&TxScope::for_job(self.f.home, "files.notes-test"))
            .await
            .unwrap()
    }

    async fn marks(&self, id: &str) -> Vec<Mark> {
        let mut tx = self.tx().await;
        sqlx::query_as(
            "SELECT kind, key, text FROM m_files.note_marks WHERE note_id = $1 ORDER BY kind, text",
        )
        .bind(uuid(id))
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }

    /// The version of the row that says what was read, when it is that of the file now.
    async fn read_row(&self, id: &str) -> Option<String> {
        let mut tx = self.tx().await;
        sqlx::query_scalar(
            "SELECT i.xmin::text FROM m_files.note_index i JOIN m_files.nodes n ON n.id = i.note_id \
             WHERE n.id = $1 AND i.content_version = n.content_version",
        )
        .bind(uuid(id))
        .fetch_optional(tx.conn())
        .await
        .unwrap()
    }

    /// Waits until the notes as they are now are read.
    async fn wait_read(&self, ids: &[&str]) {
        for id in ids {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
            while self.read_row(id).await.is_none() {
                assert!(tokio::time::Instant::now() < deadline, "{id} was not read");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }

    fn save(&self, id: &str, text: &str) {
        let read = self
            .f
            .mcp_call(&self.agent, "files_read", &json!({"id": id}));
        let args = json!({"id": id, "content": text,
            "if_match": read.structured()["content_etag"],
            "idempotency_key": format!("save {text}")});
        let saved = self.f.mcp_call(&self.agent, "files_replace", &args);
        assert!(!saved.structured().is_null(), "{}", saved.text);
    }

    fn links(&self, token: &str, id: &str) -> Reply {
        let path = format!("/api/files/v1/files/{}/note-links", local(&json!(id)));
        self.f.rest(token, "GET", &path, None)
    }

    /// The names of the notes that link to `id`.
    fn from(&self, token: &str, id: &str) -> Vec<String> {
        let reply = self.links(token, id);
        assert_eq!(reply.status, 200, "{}", reply.text);
        assert_eq!(reply.body["truncated"], false);
        let items = reply.body["linked_from"].as_array().unwrap();
        items
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn uuid(id: &str) -> Uuid {
    local(&json!(id)).parse().unwrap()
}

fn mark(kind: &str, key: &str, text: &str) -> Mark {
    (kind.to_owned(), key.to_owned(), text.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_note_is_indexed() {
    let n = Notes::new().await;
    let id = n.note(
        &n.home,
        "Plan.md",
        "[[Trips/Packing list|pack]] and [[packing LIST#Shoes]] ![[map.png]] #Garden `[[no]]`",
    );
    n.wait_read(&[&id]).await;
    let first = [
        mark("embed", "map.png", "map.png"),
        mark("link", "packing list", "Trips/Packing list"),
        mark("link", "packing list", "packing LIST"),
        mark("tag", "garden", "Garden"),
    ];
    let mut read = n.marks(&id).await;
    read.sort();
    assert_eq!(read, first);

    n.save(&id, "Only [[Shoes.md]] now");
    n.wait_read(&[&id]).await;
    assert_eq!(n.marks(&id).await, [mark("link", "shoes", "Shoes.md")]);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_event_changes_nothing() {
    let n = Notes::new().await;
    let id = n.note(&n.home, "Plan.md", "[[Shoes]]");
    n.wait_read(&[&id]).await;
    let row = n.read_row(&id).await;
    let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
    let renamed = n.f.rest_with_headers(
        &n.user,
        "PATCH",
        &path,
        &[("Content-Type", "application/merge-patch+json".to_owned())],
        Some(&json!({"name": "Plans.md"}).to_string()),
    );
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    let later = n.note(&n.home, "Later.md", "[[Plans]]");
    n.wait_read(&[&later]).await;
    assert_eq!(n.read_row(&id).await, row);
    assert_eq!(n.marks(&id).await, [mark("link", "shoes", "Shoes")]);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_from_before_are_indexed() {
    let n = Notes::new().await;
    let old = n.note(&n.home, "Old.md", "[[Shoes]]");
    let long = n.note(
        &n.home,
        "Long.md",
        &format!("[[Shoes]]{}", " x".repeat(600_000)),
    );
    n.wait_read(&[&old, &long]).await;
    assert_eq!(n.marks(&long).await, []);
    let mut tx = n.tx().await;
    for table in ["note_marks", "note_index"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM m_files.{table}")))
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let new = n.note(&n.home, "New.md", "Sunday");
    n.wait_read(&[&new, &old, &long]).await;
    assert_eq!(n.marks(&old).await, [mark("link", "shoes", "Shoes")]);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_that_fails_does_not_stop_the_others() {
    let n = Notes::new().await;
    n.f.admin_sql(&["ALTER TABLE m_files.note_marks ADD CONSTRAINT refused CHECK (text <> 'Bad')"])
        .await;
    let old = n.note(&n.home, "Old.md", "[[Shoes]]");
    n.wait_read(&[&old]).await;
    let bad = n.note(&n.home, "Bad.md", "[[Bad]]");
    n.wait_read(&[&bad]).await;
    let mut tx = n.tx().await;
    for table in ["note_marks", "note_index"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM m_files.{table}")))
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    // The newest note is read first, then the bad one, then the old one.
    let new = n.note(&n.home, "New.md", "Sunday");
    n.wait_read(&[&new, &bad, &old]).await;
    assert_eq!(n.marks(&bad).await, []);
    assert_eq!(n.marks(&old).await, [mark("link", "shoes", "Shoes")]);
    n.f.stop().await;
}

/// The size of a file is 0 from the moment its content is attached until its upload is settled.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_note_is_not_read_while_its_size_is_unknown() {
    let n = Notes::new().await;
    let text = format!("[[Shoes]]\n{}", "a".repeat(1024 * 1024));
    let long = n.upload(&n.home, "Long.md", &text);
    let short = n.note(&n.home, "Short.md", "[[Shoes]]");
    n.wait_read(&[&long, &short]).await;
    n.f.admin_sql(&[
        "UPDATE m_files.nodes SET size = 0 WHERE name IN ('Long.md', 'Short.md')",
        "DELETE FROM m_files.note_marks",
        "DELETE FROM m_files.note_index",
    ])
    .await;
    let new = n.note(&n.home, "New.md", "Sunday");
    n.wait_read(&[&new, &long, &short]).await;
    assert_eq!(n.marks(&long).await, []);
    assert_eq!(n.marks(&short).await, [mark("link", "shoes", "Shoes")]);
    let mut tx = n.tx().await;
    let later: Vec<String> = sqlx::query_scalar(
        "SELECT n.name FROM m_files.note_index i JOIN m_files.nodes n ON n.id = i.note_id \
         WHERE i.retry_after IS NOT NULL",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert_eq!(later, ["Long.md"]);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_note_leaves_no_rows() {
    let n = Notes::new().await;
    let id = n.note(&n.home, "Plan.md", "[[Shoes]] #garden");
    n.wait_read(&[&id]).await;
    n.trash(&id);
    let path = format!("/api/files/v1/trash/{}", local(&json!(id)));
    let gone = n.f.rest(&n.user, "DELETE", &path, None);
    assert!(matches!(gone.status, 202 | 204), "{}", gone.text);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while n.read_row(&id).await.is_some() || !n.marks(&id).await.is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "the rows stay");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn linked_from_names_only_visible_notes() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let trips = n.folder(&book, "Trips");
    n.mark(&n.user, &book);
    let list = n.note(&book, "Packing list.md", "See [[Packing list]]");
    let april = n.note(
        &trips,
        "April.md",
        "[[packing list]] and [[Packing list#Shoes]]",
    );
    let diary = n.note(&book, "Diary.md", "[[Packing list|pack]]");
    let outside = n.note(&n.home, "Outside.md", "[[Packing list]]");
    let hidden = n.folder(&book, ".settings");
    let settings = n.note(&hidden, "Hidden.md", "[[Packing list]]");
    n.wait_read(&[&list, &april, &diary, &outside, &settings])
        .await;
    assert_eq!(n.marks(&settings).await, []);
    assert_eq!(n.from(&n.user, &list), ["April.md", "Diary.md"]);

    n.share(&list, account, "viewer");
    let share = n.share(&april, account, "viewer");
    assert_eq!(n.from(&other, &list), ["April.md"]);
    let path = format!("/api/v1/shares/{share}");
    assert_eq!(n.f.rest(&n.user, "DELETE", &path, None).status, 204);
    assert_eq!(n.from(&other, &list), Vec::<String>::new());
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_in_no_notebook_is_linked_from_its_folder() {
    let n = Notes::new().await;
    let trips = n.folder(&n.home, "Trips");
    let list = n.note(&trips, "List.md", "Sunday");
    let april = n.note(&trips, "April.md", "[[List]]");
    let above = n.note(&n.home, "Above.md", "[[List]]");
    n.wait_read(&[&april, &above]).await;
    assert_eq!(n.from(&n.user, &list), ["April.md"]);
    n.f.stop().await;
}

/// Somebody who may not view the nearer note of the same name reads the link as leading to
/// the other one, as the window does, and is told nothing that would show there is another.
#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_note_of_the_same_name_is_not_told() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let trips = n.folder(&book, "Trips");
    n.mark(&n.user, &book);
    let near = n.note(&trips, "List.md", "near");
    let far = n.note(&book, "List.md", "far");
    let april = n.note(&trips, "April.md", "[[List]]");
    n.wait_read(&[&april]).await;
    for id in [&far, &april] {
        n.share(id, account, "viewer");
    }
    assert_eq!(n.from(&n.user, &near), ["April.md"]);
    assert_eq!(n.from(&n.user, &far), Vec::<String>::new());
    assert_eq!(n.from(&other, &far), ["April.md"]);
    let hidden = n.links(&other, &near);
    assert_eq!(hidden.status, 404);
    n.f.stop().await;
}

/// The list is every note that answers alone and holds the link.
#[tokio::test(flavor = "multi_thread")]
async fn links_are_what_each_note_answers() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let old = n.folder(&book, "Old");
    n.mark(&n.user, &book);
    let list = n.note(&book, "List.md", "Shoes");
    let texts = [
        (&book, "Early.md", "[[List]]"),
        (&book, "Gone.md", "[[List]]"),
        (&old, "Below.md", "[[List]]"),
        (&book, "Here.md", "- [ ] **[[list]]**"),
        (&book, "Other.md", "[[Lists]]"),
    ];
    let notes = texts.map(|(folder, name, text)| n.note(folder, name, text));
    let all: Vec<&str> = notes.iter().map(String::as_str).collect();
    n.wait_read(&all).await;
    // Trashed before the share: `view` reaches it, and still nobody is told.
    n.trash(&notes[0]);
    n.share(&book, account, "viewer");
    n.trash(&notes[1]);
    n.trash(&old);

    for token in [&n.user, &other] {
        let one_by_one: Vec<&str> = notes
            .iter()
            .zip(&texts)
            .filter(|(id, (_, _, text))| {
                let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
                n.f.rest(token, "GET", &path, None).status == 200
                    && text.to_lowercase().contains("[[list]]")
            })
            .map(|(_, (_, name, _))| *name)
            .collect();
        assert_eq!(n.from(token, &list), one_by_one);
        assert_eq!(one_by_one, ["Here.md"]);
    }
    let restore = format!("/api/files/v1/trash/{}/restore", local(&json!(notes[1])));
    let back = n.f.rest(&n.user, "POST", &restore, Some(json!({})));
    assert_eq!(back.status, 200, "{}", back.text);
    assert_eq!(n.from(&other, &list), ["Gone.md", "Here.md"]);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_access_links_are_not_found() {
    let n = Notes::new().await;
    let (_, other, other_agent) = n.other().await;
    n.f.join_other().await;
    let list = n.note(&n.home, "List.md", "Shoes");
    let picture = n.note(&n.home, "List.txt", "Shoes");
    let missing = "stube:files:file:0190aa00-0000-7000-8000-000000000001";
    let nothing = n.links(&other, missing);
    let hidden = n.links(&other, &list);
    assert_eq!((hidden.status, nothing.status), (404, 404));
    assert_eq!(hidden.body["type"], nothing.body["type"]);
    assert!(!hidden.text.contains("List"), "{}", hidden.text);
    let outsider = n.f.token("user", "core:read files:read", "/api", n.f.other);
    assert_eq!(n.links(&outsider, &list).status, 404);
    let tool =
        n.f.mcp_call(&other_agent, "files_note_links", &json!({"id": list}));
    assert_eq!(tool.tool_problem()["status"], 404);
    for id in [&picture, &n.home] {
        assert_eq!(n.links(&n.user, id).status, 404);
    }
    n.trash(&list);
    assert_eq!(n.links(&n.user, &list).status, 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn links_rest_mcp_parity() {
    let n = Notes::new().await;
    let (account, other, other_agent) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    n.mark(&n.user, &book);
    let list = n.note(&book, "List.md", "Shoes");
    let april = n.note(&book, "April.md", "[[List]]");
    let may = n.note(&book, "May.md", "[[List]]");
    n.wait_read(&[&april, &may]).await;
    n.share(&list, account, "viewer");
    n.share(&may, account, "viewer");
    for (user, agent, count) in [(&n.user, &n.agent, 2), (&other, &other_agent, 1)] {
        let tool =
            n.f.mcp_call(agent, "files_note_links", &json!({"id": list}));
        let rest = n.links(user, &list).body;
        assert_eq!(tool.structured(), &rest);
        assert_eq!(rest["linked_from"].as_array().map(Vec::len), Some(count));
        assert_eq!(
            rest["linked_from"][count - 1],
            json!({"id": may, "name": "May.md"})
        );
    }
    n.f.stop().await;
}

impl Notes {
    fn tags(&self, token: &str, book: &str) -> Reply {
        let path = format!("{BOOKS}/{}/tags", local(&json!(book)));
        self.f.rest(token, "GET", &path, None)
    }

    /// Every tag with its count, and the names of its notes when asked for alone.
    fn tagged(&self, token: &str, book: &str) -> Vec<(String, i64, Vec<String>)> {
        let reply = self.tags(token, book);
        assert_eq!(reply.status, 200, "{}", reply.text);
        let items = reply.body["items"].as_array().unwrap();
        items
            .iter()
            .map(|item| {
                let tag = item["tag"].as_str().unwrap().to_owned();
                let asked = tag.to_uppercase().replace('/', "%2F");
                let path = format!("{BOOKS}/{}/notes?limit=50&tag={asked}", local(&json!(book)));
                let list = self.f.rest(token, "GET", &path, None);
                assert_eq!(list.status, 200, "{}", list.text);
                let notes = list.body["items"].as_array().unwrap();
                let mut names: Vec<_> = notes
                    .iter()
                    .map(|note| note["name"].as_str().unwrap().to_owned())
                    .collect();
                names.sort();
                (tag, item["notes"].as_i64().unwrap(), names)
            })
            .collect()
    }
}

fn tag(name: &str, notes: &[&str]) -> (String, i64, Vec<String>) {
    let count = i64::try_from(notes.len()).unwrap();
    let names = notes.iter().map(|name| (*name).to_owned()).collect();
    (name.to_owned(), count, names)
}

#[tokio::test(flavor = "multi_thread")]
async fn tags_count_only_visible_notes() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let garden = n.folder(&book, "Garden");
    let hidden = n.folder(&book, ".settings");
    n.mark(&n.user, &book);
    n.mark(&n.user, &garden);
    let notes = [
        n.note(&book, "House.md", "#house/roof and #garden #garden"),
        n.note(&garden, "Beans.md", "#Garden in May"),
        n.note(&garden, "Peas.md", "#garden"),
        n.note(&n.home, "Loose.md", "#garden"),
        n.note(&hidden, "Theme.md", "#garden"),
    ];
    n.wait_read(&notes.each_ref().map(String::as_str)).await;
    let beans = ["Beans.md", "House.md", "Peas.md"];
    assert_eq!(
        n.tagged(&n.user, &book),
        [tag("garden", &beans), tag("house/roof", &["House.md"])]
    );
    n.share(&garden, account, "viewer");
    assert_eq!(
        n.tagged(&other, &garden),
        n.tagged(&n.user, &garden),
        "the same notebook for both"
    );
    let own = n.tagged(&other, &garden);
    assert_eq!(own.len(), 1);
    assert_eq!(
        (own[0].1, &own[0].2),
        (2, &vec!["Beans.md".to_owned(), "Peas.md".to_owned()])
    );
    n.f.stop().await;
}

/// The counts are what the notes that answer alone hold.
#[tokio::test(flavor = "multi_thread")]
async fn tags_are_what_each_note_answers() {
    let n = Notes::new().await;
    let (account, other, _) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let old = n.folder(&book, "Old");
    n.mark(&n.user, &book);
    let notes = [
        n.note(&book, "Early.md", "#garden"),
        n.note(&book, "Gone.md", "#garden #gone"),
        n.note(&old, "Below.md", "#garden #old"),
        n.note(&book, "Here.md", "#garden"),
    ];
    n.wait_read(&notes.each_ref().map(String::as_str)).await;
    n.trash(&notes[0]);
    n.share(&book, account, "viewer");
    n.trash(&notes[1]);
    n.trash(&old);
    for token in [&n.user, &other] {
        let alone = notes.iter().filter(|id| {
            let path = format!("/api/files/v1/nodes/{}", local(&json!(id)));
            n.f.rest(token, "GET", &path, None).status == 200
        });
        assert_eq!(alone.count(), 1);
        assert_eq!(n.tagged(token, &book), [tag("garden", &["Here.md"])]);
    }
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_access_tags_are_not_found() {
    let n = Notes::new().await;
    let (account, other, other_agent) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    n.mark(&n.user, &book);
    let note = n.note(&book, "Beans.md", "#garden");
    n.wait_read(&[&note]).await;
    // One note of the notebook is not the notebook.
    n.share(&note, account, "viewer");
    let hidden = n.tags(&other, &book);
    assert_eq!(hidden.status, 404);
    assert!(!hidden.text.contains("garden"), "{}", hidden.text);
    let tool =
        n.f.mcp_call(&other_agent, "files_list_note_tags", &json!({"id": book}));
    assert_eq!(tool.tool_problem()["status"], 404);
    let args = json!({"id": book, "tag": "garden"});
    let tool = n.f.mcp_call(&other_agent, "files_list_notes", &args);
    assert_eq!(tool.tool_problem()["status"], 404);
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tags_rest_mcp_parity() {
    let n = Notes::new().await;
    let book = n.folder(&n.home, "Notes");
    n.mark(&n.user, &book);
    let beans = n.note(&book, "Beans.md", "#garden");
    let roof = n.note(&book, "Roof.md", "#house/roof");
    n.wait_read(&[&beans, &roof]).await;
    let call = |tool: &str, args: Value| n.f.mcp_call(&n.agent, tool, &args);
    assert_eq!(
        call("files_list_note_tags", json!({"id": book})).structured(),
        &n.tags(&n.user, &book).body
    );
    let path = format!("{BOOKS}/{}/notes?tag=house%2Froof", local(&json!(book)));
    let rest = n.f.rest(&n.user, "GET", &path, None).body;
    assert_eq!(rest["items"][0]["name"], "Roof.md");
    assert_eq!(
        call("files_list_notes", json!({"id": book, "tag": "house/roof"})).structured(),
        &rest
    );
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_are_listed_with_their_folders() {
    let n = Notes::new().await;
    let (_, _, other_agent) = n.other().await;
    let book = n.folder(&n.home, "Notes");
    let trips = n.folder(&book, "Trips");
    let hidden = n.folder(&book, ".settings");
    n.mark(&n.user, &book);
    let picture = |parent: &str, name: &str| {
        let args = json!({"parent": parent, "name": name, "content": "GIF89a",
            "media_type": "image/gif"});
        let made = n.f.mcp_call(&n.agent, "files_write", &args);
        made.structured()["id"].as_str().unwrap().to_owned()
    };
    picture(&trips, "map.gif");
    picture(&hidden, "icon.gif");
    let gone = picture(&book, "gone.gif");
    n.trash(&gone);
    n.note(&book, "April.md", "![[map.gif]]");
    let path = format!("{BOOKS}/{}/notes?show=pictures", local(&json!(book)));
    let rest = n.f.rest(&n.user, "GET", &path, None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let items = rest.body["items"].as_array().unwrap();
    let mut names: Vec<_> = items.iter().map(|item| item["name"].clone()).collect();
    names.sort_by_key(ToString::to_string);
    assert_eq!(names, [json!("Trips"), json!("map.gif")]);
    let args = json!({"id": book, "show": "pictures"});
    let tool = n.f.mcp_call(&n.agent, "files_list_notes", &args);
    assert_eq!(tool.structured(), &rest.body);
    let denied = n.f.mcp_call(&other_agent, "files_list_notes", &args);
    assert_eq!(denied.tool_problem()["status"], 404);
    n.f.stop().await;
}
