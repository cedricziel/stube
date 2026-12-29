//! Node stat, batch stat and path (files task 7.2, design D27).

pub mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::{
    FakeBlobs, FakeJobs, FixedSettings, app, begin, call, call_with, context,
    context_with_services, engine, file_with_content, grant, home, household, link_to, linked_file,
    linked_folder, member, migrated,
};
use http::{Method, StatusCode, header};
use serde_json::{Value, json};
use stube_files::content_text;
use stube_files::nodes::StatRequest;
use stube_files::scan_text::{self, READER_VERSION, Status};
use stube_sdk::GlobalId;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::Jti;
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

fn gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

#[tokio::test(flavor = "multi_thread")]
async fn stat_if_none_match_returns_304() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &alice, space, root, "Taxes").await;
        tx.commit().await.unwrap();
        id
    };
    let app = app(&db, ctx, alice, "test");
    let path = format!("/api/files/v1/nodes/{folder}");

    let (status, headers, body) =
        call_with(app.clone(), Method::GET, &path, "test", None, &[], None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Taxes");
    let etag = headers[header::ETAG].to_str().unwrap().to_owned();

    let (status, _, body) = call_with(
        app,
        Method::GET,
        &path,
        "test",
        None,
        &[("if-none-match", &etag)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_stat_hides_invisible_and_missing_alike() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (alice_space, alice_root) = home(&ctx, &alice).await;
    let (bob_space, bob_root) = home(&ctx, &bob).await;
    let mine = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &alice, alice_space, alice_root, "Mine").await;
        tx.commit().await.unwrap();
        id
    };
    let theirs = {
        let mut tx = begin(db.db(), h).await;
        let id = linked_folder(&mut tx, &bob, bob_space, bob_root, "Theirs").await;
        tx.commit().await.unwrap();
        id
    };
    let missing = Uuid::now_v7();
    let app = app(&db, ctx, alice, "test");
    let ids = [gid(mine), gid(theirs), gid(missing)];

    let (status, body) = call(
        app,
        Method::POST,
        "/api/files/v1/nodes/stat",
        "test",
        None,
        Some(&json!({"ids": ids}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "Mine");
    // Bob's folder and the missing id are indistinguishable.
    assert_eq!(body["not_found"], json!([gid(theirs), gid(missing)]));
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_stat_over_100_is_validation_error() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let app = app(&db, context(db.db()), alice, "test");
    let ids: Vec<String> = (0..101).map(|_| gid(Uuid::now_v7())).collect();

    let (status, body) = call(
        app,
        Method::POST,
        "/api/files/v1/nodes/stat",
        "test",
        None,
        Some(&json!({"ids": ids}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:validation");
}

#[tokio::test(flavor = "multi_thread")]
async fn path_and_stat_stop_at_the_highest_visible_ancestor() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (trips, year) = {
        let mut tx = begin(db.db(), h).await;
        let trips = linked_folder(&mut tx, &alice, space, root, "Trips").await;
        let year = linked_folder(&mut tx, &alice, space, trips, "2026").await;
        tx.commit().await.unwrap();
        (trips, year)
    };
    let bob_app = app(&db, context(db.db()), bob.clone(), "test");
    // Bob sees 2026 (and, below it, the year's files), not Trips or the root.
    {
        let mut tx = begin(db.db(), h).await;
        engine()
            .write(
                &mut tx,
                &alice,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/folder", year),
                    "viewer",
                    SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let (status, body) = call(
        bob_app.clone(),
        Method::GET,
        &format!("/api/files/v1/nodes/{year}/path"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["items"],
        json!([{"id": gid(year), "kind": "folder", "name": "2026"}])
    );

    let (status, body) = call(
        bob_app,
        Method::GET,
        &format!("/api/files/v1/nodes/{year}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["parent"], Value::Null);

    // Alice still sees the whole chain.
    let alice_app = app(&db, context(db.db()), alice, "test");
    let (status, body) = call(
        alice_app,
        Method::GET,
        &format!("/api/files/v1/nodes/{year}/path"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let names: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Home", "Trips", "2026"]);
    let _ = trips;
}

fn fid(id: Uuid) -> String {
    format!("stube:files:file:{id}")
}

async fn exists(app: axum::Router, ids: &[String]) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        "/api/files/v1/nodes/exists",
        "test",
        None,
        Some(&json!({"ids": ids}).to_string()),
    )
    .await
}

#[expect(
    clippy::unwrap_used,
    reason = "a failed setup statement fails the test"
)]
async fn run(tx: &mut HouseholdTx, sql: &'static str, node: Uuid) {
    sqlx::query(sql)
        .bind(node)
        .execute(tx.conn())
        .await
        .unwrap();
}

const TRASH: &str = "UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1";
const PURGING: &str = "UPDATE m_files.nodes SET purging = true WHERE id = $1";

#[tokio::test(flavor = "multi_thread")]
async fn exists_counts_live_and_trashed_nodes_the_caller_can_view() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let other = household(db.db(), "B").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let carol = member(db.db(), other, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (bob_space, bob_root) = home(&ctx, &bob).await;
    let mut tx = begin(db.db(), h).await;
    let live = linked_file(&mut tx, &alice, space, root, "live").await;
    let folder = linked_folder(&mut tx, &alice, space, root, "folder").await;
    let bin = linked_folder(&mut tx, &alice, space, root, "bin").await;
    let in_bin = linked_file(&mut tx, &alice, space, bin, "in bin").await;
    run(&mut tx, TRASH, bin).await;
    let doomed = linked_folder(&mut tx, &alice, space, root, "doomed").await;
    let in_doomed = linked_file(&mut tx, &alice, space, doomed, "in doomed").await;
    run(&mut tx, TRASH, doomed).await;
    run(&mut tx, PURGING, doomed).await;
    let theirs = linked_file(&mut tx, &bob, bob_space, bob_root, "theirs").await;
    // Alice's upload, since moved where she cannot look: as hidden as any other.
    let moved = linked_file(&mut tx, &bob, bob_space, bob_root, "moved").await;
    sqlx::query("UPDATE m_files.nodes SET created_by = $2 WHERE id = $1")
        .bind(moved)
        .bind(alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let missing = Uuid::now_v7();

    let ids = [
        fid(live),
        gid(folder),
        gid(bin),
        fid(in_bin),
        fid(moved),
        fid(theirs),
        fid(missing),
        gid(missing),
        gid(doomed),
        fid(in_doomed),
        // The other kind than the node is.
        gid(live),
        fid(folder),
    ];
    let (status, body) = exists(app(&db, ctx, alice, "test"), &ids).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["exists"], json!(ids[..4]));
    assert_eq!(body["gone"], json!(ids[4..]));

    let elsewhere = app(&db, context(db.db()), carol, "test");
    let (status, body) = exists(elsewhere, &ids).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["exists"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn exists_refuses_other_ids_and_more_than_100() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let many: Vec<String> = (0..101).map(|_| fid(Uuid::now_v7())).collect();
    let node = Uuid::now_v7();
    for ids in [
        vec![fid(Uuid::now_v7()), "nonsense".to_owned()],
        vec![format!("stube:photos:asset:{}", Uuid::now_v7())],
        // Another spelling of a node's UUID is refused, never answered `gone`.
        vec![fid(node).to_uppercase()],
        vec![format!(
            "stube:files:file:{}",
            node.to_string().to_uppercase()
        )],
        vec![format!("stube:files:file:{}", node.simple())],
        vec![format!("stube:files:file:{}", node.braced())],
        many,
    ] {
        let app = app(&db, context(db.db()), alice.clone(), "test");
        let (status, body) = exists(app, &ids).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:validation");
    }
}

const PDF: Option<&str> = Some("application/pdf");

/// Where a test puts its files, and who does it.
struct Place<'a> {
    actor: &'a stube_sdk::Principal,
    space: Uuid,
    folder: Uuid,
}

impl Place<'_> {
    /// A file `name` with `hash` repeated as its content hash.
    async fn file(
        &self,
        tx: &mut HouseholdTx,
        name: &str,
        hash: u8,
        media_type: Option<&str>,
    ) -> Uuid {
        let (space, folder) = (self.space, self.folder);
        let id = file_with_content(tx, space, folder, name, &[hash; 32], media_type, 10).await;
        let file = ObjectRef::new("files/file", id);
        let parent = SubjectRef::new("files/folder", folder);
        grant(tx, self.actor, vec![(file, "parent", parent)]).await;
        id
    }

    /// A PDF without a text layer.
    #[expect(clippy::unwrap_used, reason = "a fixture fails the test by panicking")]
    async fn scan(&self, tx: &mut HouseholdTx, name: &str, hash: u8) -> Uuid {
        let id = self.file(tx, name, hash, PDF).await;
        content_text::store(tx, &[hash; 32], content_text::Status::NoText, "")
            .await
            .unwrap();
        id
    }
}

/// What the listing of `folder` and `POST /nodes/stat` say about each file, by name. Both
/// must say the same; `null` stands for a file without the field.
#[expect(clippy::unwrap_used, reason = "a fixture fails the test by panicking")]
async fn said(app: &axum::Router, folder: Uuid) -> BTreeMap<String, Value> {
    let path = format!("/api/files/v1/folders/{folder}/children");
    let (status, listed) = call(app.clone(), Method::GET, &path, "test", None, None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let ids: Vec<&Value> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["id"])
        .collect();
    let (status, stat) = call(
        app.clone(),
        Method::POST,
        "/api/files/v1/nodes/stat",
        "test",
        None,
        Some(&json!({"ids": ids}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stat}");
    let statuses = |body: &Value| -> BTreeMap<String, Value> {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                let name = item["name"].as_str().unwrap().to_owned();
                (name, item.get("scan_text").cloned().unwrap_or_default())
            })
            .collect()
    };
    assert_eq!(statuses(&listed), statuses(&stat));
    statuses(&listed)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_says_whether_it_was_read() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let cases = [
        ("new.pdf", None, "waiting"),
        ("read.pdf", Some((Status::Read, "Hecke")), "read"),
        ("partial.pdf", Some((Status::Partial, "Hecke")), "partial"),
        ("empty.pdf", Some((Status::NoWords, "")), "no-words"),
        ("failed.pdf", Some((Status::Failed, "")), "failed"),
        // Turned off and on again: it is read once more.
        ("again.pdf", Some((Status::Off, "")), "waiting"),
    ];
    let place = Place {
        actor: &alice,
        space,
        folder: root,
    };
    {
        let mut tx = begin(db.db(), h).await;
        for (hash, (name, row, _)) in (1u8..).zip(&cases) {
            place.scan(&mut tx, name, hash).await;
            if let Some((status, text)) = row {
                scan_text::store(&mut tx, &[hash; 32], *status, text, READER_VERSION)
                    .await
                    .unwrap();
            }
        }
        // The storage could not give this one.
        place.scan(&mut tx, "later.pdf", 20).await;
        let hour = std::time::Duration::from_secs(3600);
        scan_text::defer(&mut tx, &[20; 32], READER_VERSION, hour)
            .await
            .unwrap();
        // A newer reader reads both again; the words of the first are found until then.
        for (name, hash, status, text) in [
            ("old-words.pdf", 21, Status::Read, "Hecke"),
            ("old-failure.pdf", 22, Status::Failed, ""),
        ] {
            place.scan(&mut tx, name, hash).await;
            scan_text::store(&mut tx, &[hash; 32], status, text, READER_VERSION - 1)
                .await
                .unwrap();
        }
        // Switched so often that no reader takes it again.
        place.scan(&mut tx, "worn-out.pdf", 23).await;
        scan_text::store(&mut tx, &[23; 32], Status::Off, "", READER_VERSION)
            .await
            .unwrap();
        sqlx::query("UPDATE m_files.scan_text SET step = 1007 WHERE blob_hash = $1")
            .bind([23u8; 32])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let shown = said(&app(&db, ctx, alice.clone(), "test"), root).await;

    let mut want: BTreeMap<String, Value> = cases
        .iter()
        .map(|(name, _, says)| ((*name).to_owned(), json!(says)))
        .collect();
    want.insert("later.pdf".to_owned(), json!("waiting"));
    want.insert("old-words.pdf".to_owned(), json!("read"));
    want.insert("old-failure.pdf".to_owned(), json!("waiting"));
    want.insert("worn-out.pdf".to_owned(), json!("failed"));
    assert_eq!(shown, want);

    // Before the words are erased, the switch alone decides.
    let off = context_with_services(
        db.db(),
        Arc::new(FakeBlobs::default()),
        Value::Null,
        Arc::new(FixedSettings {
            household: json!({"read_scans": false}),
        }),
        Arc::new(FakeJobs::default()),
    );
    let shown = said(&app(&db, off, alice, "test"), root).await;
    assert!(shown.values().all(|says| says == "off"), "{shown:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_scans_carry_the_status() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let (folder, scan_id) = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Post").await;
        let place = Place {
            actor: &alice,
            space,
            folder,
        };
        let scan_id = place.scan(&mut tx, "scan.pdf", 1).await;
        linked_folder(&mut tx, &alice, space, folder, "2026").await;
        for (name, hash, media_type, status) in [
            ("words.pdf", 2, PDF, Some(content_text::Status::Text)),
            ("locked.pdf", 3, PDF, Some(content_text::Status::Protected)),
            ("unread.pdf", 4, PDF, None),
            ("photo.jpg", 5, Some("image/jpeg"), None),
            // The scan's bytes under another type: no reader takes it.
            ("scan.bin", 1, Some("application/octet-stream"), None),
        ] {
            place.file(&mut tx, name, hash, media_type).await;
            if let Some(status) = status {
                content_text::store(&mut tx, &[hash; 32], status, "")
                    .await
                    .unwrap();
            }
        }
        // Found to be encrypted only when its pages were about to be read.
        place.scan(&mut tx, "encrypted.pdf", 6).await;
        scan_text::store(&mut tx, &[6; 32], Status::Protected, "", READER_VERSION)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (folder, scan_id)
    };
    // The same scan elsewhere says nothing about this household.
    let other = household(db.db(), "B").await;
    let mut tx = begin(db.db(), other).await;
    scan_text::store(&mut tx, &[1; 32], Status::Failed, "", READER_VERSION)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let api = app(&db, ctx.clone(), alice.clone(), "test");
    let shown = said(&api, folder).await;

    let with: Vec<_> = shown.iter().filter(|(_, says)| !says.is_null()).collect();
    assert_eq!(with, [(&"scan.pdf".to_owned(), &json!("waiting"))]);
    let path = format!("/api/files/v1/nodes/{scan_id}");
    let (status, one) = call(api, Method::GET, &path, "test", None, None).await;
    assert_eq!(status, StatusCode::OK, "{one}");
    assert_eq!(one.get("scan_text"), None, "its ETag would not change");

    // Whoever holds a link learns nothing about the household's reading.
    let link = Uuid::now_v7();
    link_to(db.db(), &alice, link, scan_id).await;
    let bearer = stube_sdk::Principal::mint_link(
        GlobalId::from_parts("core", "link", link).unwrap(),
        h,
        Jti::new("link"),
        ["files:read"].into_iter().collect(),
    );
    let ids = vec![format!("stube:files:file:{scan_id}")];
    let stat = stube_files::nodes::batch_stat(&ctx, &bearer, StatRequest { ids })
        .await
        .unwrap();
    assert_eq!(stat.items.len(), 1);
    assert_eq!(stat.items[0].scan_text, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_the_caller_cannot_view_says_nothing() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let place = Place {
        actor: &alice,
        space,
        folder: root,
    };
    let mut tx = begin(db.db(), h).await;
    let id = place.scan(&mut tx, "Arztbrief.pdf", 1).await;
    tx.commit().await.unwrap();
    let file = format!("stube:files:file:{id}");
    let bob_app = app(&db, ctx, bob, "test");

    let path = format!("/api/files/v1/folders/{root}/children");
    let (status, listed) = call(bob_app.clone(), Method::GET, &path, "test", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!listed.to_string().contains("scan_text"), "{listed}");
    let (status, stat) = call(
        bob_app,
        Method::POST,
        "/api/files/v1/nodes/stat",
        "test",
        None,
        Some(&json!({"ids": [file]}).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{stat}");
    assert_eq!(stat, json!({"items": [], "not_found": [file]}));
}
