//! Supplier, date and amount of a file (household-paperwork group 2): what is stored, what
//! is refused, and what happens to the values when the file changes.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{
    RecordedEvents, Storage, account_of, app, app_with_tokens, begin, call, call_with,
    context_with_recorders, external_file, folder, grant, home, household, linked_folder, member,
    migrated, revoke,
};
use http::{Method, StatusCode, header};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use uuid::Uuid;

/// The largest whole number that every client reads exactly.
const LARGEST: i64 = 9_007_199_254_740_991;

struct World {
    db: TestDb,
    storage: Storage,
    ctx: ModuleCtx,
    events: Arc<RecordedEvents>,
    household: HouseholdId,
    alice: Principal,
    space: Uuid,
    root: Uuid,
}

struct Answer {
    status: StatusCode,
    etag: String,
    body: Value,
}

fn bill() -> Value {
    json!({"supplier": "Stadtwerke", "document_date": "2026-11-03",
           "amount_minor": 8420, "currency": "EUR"})
}

fn paperwork(id: Uuid) -> String {
    format!("/api/files/v1/nodes/{id}/paperwork")
}

fn uuid(item: &Value) -> Uuid {
    let id = item["id"].as_str().unwrap();
    id.rsplit(':').next().unwrap().parse().unwrap()
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let alice = member(db.db(), household, "member").await;
        let storage = Storage::unlimited(db.db());
        let (ctx, events, _) = context_with_recorders(db.db(), storage.handle(), Value::Null);
        let (space, root) = home(&ctx, &alice).await;
        Self {
            db,
            storage,
            ctx,
            events,
            household,
            alice,
            space,
            root,
        }
    }

    fn app(&self) -> axum::Router {
        app(&self.db, self.ctx.clone(), self.alice.clone(), "test")
    }

    async fn file(&self, name: &str) -> Uuid {
        let bytes = name.as_bytes();
        let hash = self
            .storage
            .upload(&self.alice, bytes, Some("text/plain"))
            .await;
        let body = json!({"parent": format!("stube:files:folder:{}", self.root),
                          "name": name, "blob": hash.to_string()});
        let made = self
            .send(Method::POST, "/api/files/v1/files", None, None, Some(body))
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        uuid(&made.body)
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        etag: Option<&str>,
        key: Option<&str>,
        body: Option<Value>,
    ) -> Answer {
        let headers: Vec<_> = etag.map(|tag| ("if-match", tag)).into_iter().collect();
        let body = body.map(|body| body.to_string());
        let (status, headers, body) = call_with(
            self.app(),
            method,
            path,
            "test",
            key,
            &headers,
            body.as_deref(),
        )
        .await;
        let etag = headers
            .get(header::ETAG)
            .map_or("", |tag| tag.to_str().unwrap());
        Answer {
            status,
            etag: etag.to_owned(),
            body,
        }
    }

    async fn get(&self, id: Uuid) -> Answer {
        let got = self
            .send(Method::GET, &paperwork(id), None, None, None)
            .await;
        assert_eq!(got.status, StatusCode::OK, "{}", got.body);
        assert_eq!(got.body["etag"], got.etag);
        got
    }

    /// Saves `values` over what the file has now.
    async fn put(&self, id: Uuid, values: Value) -> Answer {
        let etag = self.get(id).await.etag;
        self.send(Method::PUT, &paperwork(id), Some(&etag), None, Some(values))
            .await
    }

    async fn node(&self, id: Uuid) -> Value {
        let path = format!("/api/files/v1/nodes/{id}");
        self.send(Method::GET, &path, None, None, None).await.body
    }

    async fn rows(&self) -> i64 {
        let mut tx = begin(self.db.db(), self.household).await;
        sqlx::query_scalar("SELECT count(*) FROM m_files.paperwork")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_without_the_right_changes_nothing() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let saved = w.put(id, bill()).await;
    let bob = member(w.db.db(), w.household, "member").await;
    let app = app_with_tokens(
        &w.db,
        w.ctx.clone(),
        &[("alice", w.alice.clone()), ("bob", bob.clone())],
    );
    let ask = |method: Method, path: String| {
        let (app, etag) = (app.clone(), saved.etag.clone());
        async move {
            let body = (method == Method::PUT).then(|| json!({"supplier": "Bob"}).to_string());
            let headers = [("if-match", etag.as_str())];
            call_with(app, method, &path, "bob", None, &headers, body.as_deref()).await
        }
    };

    let unknown = paperwork(Uuid::now_v7());
    for method in [Method::GET, Method::PUT, Method::DELETE] {
        for path in [paperwork(id), unknown.clone()] {
            let (status, _, body) = ask(method.clone(), path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {body}");
            assert_eq!(body["type"], "urn:stube:problem:not-found");
        }
    }

    let viewer = (ObjectRef::new("files/file", id), "viewer", account_of(&bob));
    let mut tx = begin(w.db.db(), w.household).await;
    grant(&mut tx, &w.alice, vec![viewer.clone()]).await;
    tx.commit().await.unwrap();
    let (status, _, body) = ask(Method::GET, paperwork(id)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (&body["paperwork"], &body["can_edit"]),
        (&bill(), &json!(false))
    );
    for method in [Method::PUT, Method::DELETE] {
        let (status, _, body) = ask(method, paperwork(id)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    let mut tx = begin(w.db.db(), w.household).await;
    revoke(&mut tx, &w.alice, vec![viewer]).await;
    tx.commit().await.unwrap();
    let (status, _, _) = ask(Method::GET, paperwork(id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(w.get(id).await.body, saved.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_amount_is_kept_to_the_cent() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let before = w.node(id).await;
    assert_eq!(w.get(id).await.body["paperwork"], Value::Null);

    for (amount, currency) in [
        (8420, "EUR"),
        (1, "EUR"),
        (0, "EUR"),
        (-8420, "EUR"),
        (8420, "JPY"),
        (1_234_567, "KWD"),
        (LARGEST, "USD"),
        (-LARGEST, "USD"),
    ] {
        let mut values = bill();
        values["amount_minor"] = json!(amount);
        values["currency"] = json!(currency);
        let saved = w.put(id, values.clone()).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
        assert_eq!(saved.body["paperwork"], values);
        assert_eq!(saved.body["etag"], saved.etag);
        assert_eq!(w.get(id).await.body, saved.body);
    }

    let kept = w.get(id).await.body;
    for amount in [
        json!(84.2),
        json!(8420.0),
        json!("84.20"),
        json!(LARGEST + 1),
        json!(-LARGEST - 1),
        json!(u64::MAX),
        json!(true),
    ] {
        let mut values = bill();
        values["amount_minor"] = amount.clone();
        let refused = w.put(id, values).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{amount}");
        assert_eq!(refused.body["type"], "urn:stube:problem:validation");
        assert_eq!(refused.body["errors"][0]["pointer"], "/amount_minor");
    }
    assert_eq!(w.get(id).await.body, kept);

    let after = w.node(id).await;
    for same in ["blake3", "content_version", "size", "media_type", "name"] {
        assert_eq!(after[same], before[same], "{same}");
    }
    assert!(after["version"].as_i64() > before["version"].as_i64());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_amount_needs_a_currency() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let etag = w.get(id).await.etag;
    let long = "x".repeat(201);
    for (values, field) in [
        (json!({"amount_minor": 77_123}), "/currency"),
        (
            json!({"amount_minor": 77_123, "currency": null}),
            "/currency",
        ),
        (json!({"currency": "EUR"}), "/amount_minor"),
        (
            json!({"amount_minor": 77_123, "currency": "QQZ"}),
            "/currency",
        ),
        (
            json!({"amount_minor": 77_123, "currency": "eur"}),
            "/currency",
        ),
        (json!({"document_date": "2026-02-30"}), "/document_date"),
        (json!({"document_date": "30.11.2026"}), "/document_date"),
        (json!({"document_date": "0000-11-03"}), "/document_date"),
        (json!({"document_date": 20_261_103}), "/document_date"),
        (json!({"supplier": long}), "/supplier"),
        (json!({"supplier": "Zaun\u{0}pfosten"}), "/supplier"),
        (json!({"supplier": "Zaun\npfosten"}), "/supplier"),
        (json!({"supplier": 77_123}), "/supplier"),
        (json!({"Zaunpfosten": "Zaunpfosten"}), ""),
        (json!(["Zaunpfosten"]), ""),
    ] {
        let refused = w.put(id, values.clone()).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{values}");
        assert_eq!(refused.body["type"], "urn:stube:problem:validation");
        assert_eq!(refused.body["errors"][0]["pointer"], field, "{values}");
        let text = refused.body.to_string();
        for value in [
            "77123", "QQZ", "eur", "02-30", "30.11", "20261103", "Zaun", "xxx",
        ] {
            assert!(!text.contains(value), "{text}");
        }
    }
    assert_eq!((w.rows().await, w.get(id).await.etag), (0, etag));
}

#[tokio::test(flavor = "multi_thread")]
async fn each_value_is_optional() {
    let w = World::new().await;
    let id = w.file("letter.txt").await;
    let empty =
        json!({"supplier": null, "document_date": null, "amount_minor": null, "currency": null});
    for (sent, field, kept) in [
        (json!({}), "supplier", Value::Null),
        (json!({"supplier": "  "}), "supplier", Value::Null),
        (json!({"supplier": " School "}), "supplier", json!("School")),
        (
            json!({"supplier": "ä".repeat(200)}),
            "supplier",
            json!("ä".repeat(200)),
        ),
        (
            json!({"document_date": "2028-02-29"}),
            "document_date",
            json!("2028-02-29"),
        ),
    ] {
        let saved = w.put(id, sent).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
        let mut want = empty.clone();
        want[field] = kept;
        assert_eq!(saved.body["paperwork"], want, "each save replaces all");
        assert_eq!(w.rows().await, 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_version_changes_nothing() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let stale = w.get(id).await.etag;
    let first = w.put(id, bill()).await;
    let events = w.events.published().len();

    for tag in [Some(stale.as_str()), Some("\"nonsense"), None] {
        let second = json!({"supplier": "Someone else"});
        let refused = w
            .send(Method::PUT, &paperwork(id), tag, None, Some(second))
            .await;
        assert_eq!(refused.status, StatusCode::PRECONDITION_FAILED, "{tag:?}");
        assert_eq!(
            refused.body["type"],
            "urn:stube:problem:precondition-failed"
        );
    }
    assert_eq!(w.get(id).await.body, first.body);
    assert_eq!(w.events.published().len(), events);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_saves_at_once_keep_one() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let etag = w.get(id).await.etag;
    let path = paperwork(id);
    let save = |name: &str| {
        let body = Some(json!({"supplier": name}));
        w.send(Method::PUT, &path, Some(&etag), None, body)
    };
    let (one, two) = tokio::join!(save("One"), save("Two"));
    let mut statuses = [one.status.as_u16(), two.status.as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 412]);
    let kept = if one.status == StatusCode::OK {
        one
    } else {
        two
    };
    assert_eq!(w.get(id).await.body, kept.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_changes_nothing_more() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let etag = w.get(id).await.etag;
    let path = paperwork(id);
    let save = || {
        w.send(
            Method::PUT,
            &path,
            Some(&etag),
            Some("\"save\""),
            Some(bill()),
        )
    };
    let first = save().await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let events = w.events.published().len();
    let again = save().await;
    assert_eq!(
        (again.status, &again.etag, &again.body),
        (first.status, &first.etag, &first.body)
    );
    assert_eq!(w.get(id).await.etag, first.etag);

    let remove = || w.send(Method::DELETE, &path, None, Some("\"remove\""), None);
    assert_eq!(remove().await.status, StatusCode::NO_CONTENT);
    let removed = w.get(id).await.etag;
    assert_eq!(remove().await.status, StatusCode::NO_CONTENT);
    assert_eq!(w.get(id).await.etag, removed);
    assert_eq!(w.events.published().len(), events + 1);

    // A repeated answer holds the values, so it needs the access of a new one.
    let trashed = format!("/api/files/v1/nodes/{id}");
    let gone = w.send(Method::DELETE, &trashed, None, None, None).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert_eq!(save().await.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_takes_the_values_and_leaves_the_file() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    let before = w.node(id).await;
    w.put(id, bill()).await;
    let path = paperwork(id);

    let removed = w.send(Method::DELETE, &path, None, None, None).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.body);
    let left = w.get(id).await;
    assert_eq!((w.rows().await, &left.body["paperwork"]), (0, &Value::Null));
    assert_eq!(w.node(id).await["blake3"], before["blake3"]);

    let events = w.events.published().len();
    let twice = w.send(Method::DELETE, &path, None, None, None).await;
    assert_eq!(twice.status, StatusCode::NO_CONTENT);
    assert_eq!(w.get(id).await.etag, left.etag, "nothing was there");
    assert_eq!(w.events.published().len(), events);
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_move_edit_and_restore_keep_the_values() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    w.put(id, bill()).await;
    let bills = {
        let mut tx = begin(w.db.db(), w.household).await;
        let bills = linked_folder(&mut tx, &w.alice, w.space, w.root, "Bills").await;
        tx.commit().await.unwrap();
        bills
    };
    let node = format!("/api/files/v1/nodes/{id}");
    for body in [
        json!({"name": "power.txt"}),
        json!({"parent": format!("stube:files:folder:{bills}")}),
    ] {
        let etag = w.get(id).await.etag;
        let done = w
            .send(Method::PATCH, &node, Some(&etag), None, Some(body))
            .await;
        assert_eq!(done.status, StatusCode::OK, "{}", done.body);
        assert_eq!(w.get(id).await.body["paperwork"], bill());
    }

    let content = format!("/api/files/v1/files/{id}/content");
    let etag = format!("\"{}\"", w.node(id).await["content_version"]);
    let blob = w
        .storage
        .upload(&w.alice, b"another page", Some("text/plain"))
        .await;
    let body = json!({"blob": blob.to_string()});
    let edited = w
        .send(Method::PUT, &content, Some(&etag), None, Some(body))
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(w.get(id).await.body["paperwork"], bill());

    let trashed = w.send(Method::DELETE, &node, None, None, None).await;
    assert_eq!(trashed.status, StatusCode::NO_CONTENT);
    let hidden = w.send(Method::GET, &paperwork(id), None, None, None).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    let restore = format!("/api/files/v1/trash/{id}/restore");
    let restored = w
        .send(Method::POST, &restore, None, None, Some(json!({})))
        .await;
    assert_eq!(restored.status, StatusCode::OK, "{}", restored.body);
    assert_eq!(w.get(id).await.body["paperwork"], bill());

    w.send(Method::DELETE, &node, None, None, None).await;
    let purge = format!("/api/files/v1/trash/{id}");
    let purged = w.send(Method::DELETE, &purge, None, None, None).await;
    assert_eq!(purged.status, StatusCode::NO_CONTENT, "{}", purged.body);
    assert_eq!(w.rows().await, 0, "a permanent deletion takes them");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_starts_without_them() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    w.put(id, bill()).await;
    let body = json!({"parent": format!("stube:files:folder:{}", w.root), "name": "copy.txt"});
    let path = format!("/api/files/v1/nodes/{id}/copy");
    let copied = w
        .send(Method::POST, &path, None, Some("\"copy\""), Some(body))
        .await;
    assert!(copied.status.is_success(), "{}", copied.body);
    let copy = uuid(&copied.body);
    assert_ne!(copy, id);
    assert_eq!(w.get(copy).await.body["paperwork"], Value::Null);
    assert_eq!(w.get(id).await.body["paperwork"], bill());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mounted_file_is_refused() {
    let w = World::new().await;
    let id = {
        let mut tx = begin(w.db.db(), w.household).await;
        let disk = linked_folder(&mut tx, &w.alice, w.space, w.root, "Disk").await;
        let id = external_file(&mut tx, w.space, disk, "bill.jpg").await;
        let parent = (
            ObjectRef::new("files/file", id),
            "parent",
            SubjectRef::new("files/folder", disk),
        );
        grant(&mut tx, &w.alice, vec![parent]).await;
        tx.commit().await.unwrap();
        id
    };
    let seen = w.get(id).await;
    assert_eq!(seen.body["can_edit"], false);
    for method in [Method::PUT, Method::DELETE] {
        let body = (method == Method::PUT).then(bill);
        let refused = w
            .send(method, &paperwork(id), Some(&seen.etag), None, body)
            .await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        assert_eq!(refused.body["type"], "urn:stube:problem:files:read-only");
    }
    assert_eq!((w.rows().await, w.get(id).await.etag), (0, seen.etag));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_and_another_household_have_none() {
    let w = World::new().await;
    let id = w.file("bill.txt").await;
    w.put(id, bill()).await;
    let folder = {
        let mut tx = begin(w.db.db(), w.household).await;
        let id = folder(&mut tx, w.space, w.root, "Bills").await;
        tx.commit().await.unwrap();
        id
    };
    let of_folder = w
        .send(Method::GET, &paperwork(folder), None, None, None)
        .await;
    assert_eq!(of_folder.status, StatusCode::NOT_FOUND);

    let other = household(w.db.db(), "Next door").await;
    let eve = member(w.db.db(), other, "owner").await;
    let app = app(&w.db, w.ctx.clone(), eve, "eve");
    let (status, body) = call(app, Method::GET, &paperwork(id), "eve", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let mut tx = begin(w.db.db(), other).await;
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.paperwork")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(seen, 0, "row-level security hides the other household");
}
