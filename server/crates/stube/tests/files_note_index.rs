//! The links written in notes over the real server (notes-app D5): the job that reads them.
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

use notes::{Notes, local};
use serde_json::json;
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
