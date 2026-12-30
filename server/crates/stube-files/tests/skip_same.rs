//! A folder that is uploaded again adds nothing that is there (notes-daily-use task 11.4): the
//! question before any bytes are sent, and what it must not tell.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use common::{
    Storage, account_of, app, begin, context_with, external_file, file_with_content, grant,
    household, member, migrated, send, space,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::{BlobHash, Principal};
use uuid::Uuid;

const TOKEN: &str = "test-token";
const PLAN: &[u8] = b"# Plan\n";

struct World {
    db: TestDb,
    storage: Storage,
    /// Has uploaded the plan and may do everything.
    alice: Principal,
    /// May add to the folder.
    bob: Principal,
    space: Uuid,
    root: Uuid,
    plan: BlobHash,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let (space, root) = space(&mut tx).await;
        let folder = || ObjectRef::new("files/folder", root);
        grant(
            &mut tx,
            &alice,
            vec![
                (folder(), "owner", account_of(&alice)),
                (folder(), "editor", account_of(&bob)),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        let storage = Storage::unlimited(db.db());
        let plan = storage.upload(&alice, PLAN, Some("text/markdown")).await;
        Self {
            db,
            storage,
            alice,
            bob,
            space,
            root,
            plan,
        }
    }

    async fn post(&self, who: &Principal, name: &str, hash: &BlobHash) -> (StatusCode, Value) {
        let ctx = context_with(self.db.db(), self.storage.handle());
        let body = json!({
            "parent": format!("stube:files:folder:{}", self.root),
            "name": name,
            "blob": hash.to_string(),
            "on_conflict": "rename",
            "skip_same": true,
        });
        let (status, _, bytes) = send(
            app(&self.db, ctx, who.clone(), TOKEN),
            Method::POST,
            "/api/files/v1/files",
            TOKEN,
            &[("content-type", "application/json")],
            Some(body.to_string().as_bytes()),
        )
        .await;
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    /// The names in the folder, also of what is hidden or in the trash.
    async fn names(&self) -> Vec<String> {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        sqlx::query_scalar("SELECT name FROM m_files.nodes WHERE parent_id = $1 ORDER BY name")
            .bind(self.root)
            .fetch_all(tx.conn())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_file_that_is_there_needs_no_bytes_and_stays_as_it_is() {
    let w = World::new().await;
    let (status, first) = w.post(&w.alice, "Plan.md", &w.plan).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");

    // Bob sent no bytes. A name that differs only in case is the same name.
    for (who, name) in [
        (&w.bob, "Plan.md"),
        (&w.bob, "plan.md"),
        (&w.alice, "Plan.md"),
    ] {
        let (status, there) = w.post(who, name, &w.plan).await;
        assert_eq!(status, StatusCode::OK, "{there}");
        for field in ["id", "name", "version", "modified_at", "blake3"] {
            assert_eq!(there[field], first[field], "{field}");
        }
    }
    assert_eq!(w.names().await, ["Plan.md"]);
}

#[tokio::test]
async fn the_question_tells_nothing_about_a_file_that_is_hidden() {
    let w = World::new().await;
    let other = w.storage.upload(&w.alice, b"Other\n", None).await;
    let mut tx = begin(w.db.db(), w.alice.household_id().unwrap()).await;
    let mut add = async |name: &str, hash: &BlobHash, seen: bool| {
        let hash = hash.as_bytes().as_slice();
        let id = file_with_content(&mut tx, w.space, w.root, name, hash, None, 7).await;
        if seen {
            let parent = SubjectRef::new("files/folder", w.root);
            let file = ObjectRef::new("files/file", id);
            grant(&mut tx, &w.alice, vec![(file, "parent", parent)]).await;
        }
        id
    };
    add("Hidden.md", &w.plan, false).await;
    add("Changed.md", &other, true).await;
    let gone = add("Gone.md", &w.plan, true).await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(gone)
        .execute(tx.conn())
        .await
        .unwrap();
    // It has no stored hash, and nothing reads the disk for this.
    external_file(&mut tx, w.space, w.root, "Mounted.md").await;
    tx.commit().await.unwrap();
    let before = w.names().await;

    let (status, mut nothing) = w.post(&w.bob, "Nothing.md", &w.plan).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{nothing}");
    assert_eq!(nothing["type"], "urn:stube:problem:not-found");
    let same = |answer: &mut Value| {
        // The two fields that name the request itself.
        for field in ["instance", "request_id"] {
            answer.as_object_mut().unwrap().remove(field);
        }
    };
    same(&mut nothing);
    for name in ["Hidden.md", "Changed.md", "Gone.md", "Mounted.md"] {
        let (status, mut answer) = w.post(&w.bob, name, &w.plan).await;
        same(&mut answer);
        assert_eq!(
            (status, &answer),
            (StatusCode::NOT_FOUND, &nothing),
            "{name}"
        );
    }
    assert_eq!(w.names().await, before);

    // With the bytes, a hidden name is a taken one, as without the option.
    let mine = w.storage.upload(&w.bob, PLAN, None).await;
    for (name, saved) in [
        ("Hidden.md", "Hidden (1).md"),
        ("Changed.md", "Changed (1).md"),
        ("Gone.md", "Gone.md"),
    ] {
        let (status, made) = w.post(&w.bob, name, &mine).await;
        assert_eq!(
            (status, &made["name"]),
            (StatusCode::CREATED, &json!(saved))
        );
    }
}

#[tokio::test]
async fn the_question_needs_the_right_to_add() {
    let w = World::new().await;
    w.post(&w.alice, "Plan.md", &w.plan).await;
    let home = w.alice.household_id().unwrap();
    let viewer = member(w.db.db(), home, "member").await;
    let stranger = member(w.db.db(), home, "member").await;
    let mut tx = begin(w.db.db(), home).await;
    let folder = ObjectRef::new("files/folder", w.root);
    grant(
        &mut tx,
        &w.alice,
        vec![(folder, "viewer", account_of(&viewer))],
    )
    .await;
    tx.commit().await.unwrap();
    for (who, status, kind) in [
        (&viewer, StatusCode::FORBIDDEN, "forbidden"),
        (&stranger, StatusCode::NOT_FOUND, "not-found"),
    ] {
        let (answered, body) = w.post(who, "Plan.md", &w.plan).await;
        assert_eq!(answered, status, "{body}");
        assert_eq!(body["type"], format!("urn:stube:problem:{kind}"));
    }
}
