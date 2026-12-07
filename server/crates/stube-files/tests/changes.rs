//! Changes sync (files tasks 13.1–13.3, design D11): recording a space's node changes,
//! the `state` its listing carries, `GET /spaces/{id}/changes` and the filter that decides
//! which destroyed nodes reach a caller.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{app, begin, call, context, engine, folder, household, linked_file, member, migrated};
use http::{Method, StatusCode};
use stube_files::changes::{self, MAX_PER_TRANSACTION};
use stube_files::spaces::{self, Audience, NewSpace, Space, SpaceKind, SpaceRole};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::{ChangeKind, GlobalId, ModuleCtx, Principal};
use uuid::Uuid;

/// A node's global ID as the change log records it.
fn gid(kind: &str, id: Uuid) -> GlobalId {
    GlobalId::from_parts("files", kind, id).unwrap()
}

/// The UUID at the end of a node global ID.
fn node_id(global: &str) -> Uuid {
    Uuid::parse_str(global.rsplit(':').next().unwrap()).unwrap()
}

/// A shared space created by `admin`.
async fn shared(ctx: &ModuleCtx, admin: &Principal, name: &str) -> Space {
    spaces::create(
        ctx,
        admin,
        NewSpace {
            name: name.to_owned(),
            audience: Audience::Everyone,
            role: SpaceRole::Viewer,
        },
    )
    .await
    .unwrap()
}

/// The space of `kind` in `principal`'s listing.
async fn listed(ctx: &ModuleCtx, principal: &Principal, kind: SpaceKind) -> Space {
    spaces::list(ctx, principal)
        .await
        .unwrap()
        .into_iter()
        .find(|s| s.kind == kind)
        .unwrap()
}

/// Percent-encodes a sealed state for a query string; the test sealer emits JSON.
fn encode(state: &str) -> String {
    state
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// `GET /spaces/{space}/changes?since=&max_changes=` as the app's single token.
async fn delta(
    app: axum::Router,
    space: Uuid,
    since: &str,
    max_changes: u32,
) -> (StatusCode, serde_json::Value) {
    let path = format!(
        "/api/files/v1/spaces/{space}/changes?since={}&max_changes={max_changes}",
        encode(since)
    );
    call(app, Method::GET, &path, "test", None, None).await
}

/// The ids of one `ChangeSet` bucket.
fn ids(body: &serde_json::Value, bucket: &str) -> Vec<String> {
    serde_json::from_value(body[bucket].clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn created_and_updated_are_recorded_in_the_space_collection() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    // The first listing creates the caller's home, which writes a tuple, so it happens
    // before the client takes a state.
    let _home = listed(&ctx, &admin, SpaceKind::Home).await;
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);

    // The state a client holds comes with the space listing (D3), before any change.
    let state = family.state.clone();
    assert!(!state.is_empty(), "the listing carries a state");

    // An upload creates the file and records it.
    let mut tx = begin(db.db(), h).await;
    let note = linked_file(&mut tx, &admin, family.id, root, "notes.txt").await;
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("file", note), ChangeKind::Created)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let after_create = listed(&ctx, &admin, SpaceKind::Shared).await.state;

    // A rename updates it.
    let mut tx = begin(db.db(), h).await;
    sqlx::query(
        "UPDATE m_files.nodes SET name = 'note.txt', name_key = 'note.txt', version = version + 1 \
         WHERE id = $1",
    )
    .bind(note)
    .execute(tx.conn())
    .await
    .unwrap();
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("file", note), ChangeKind::Updated)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), admin, "test");
    // Created and then updated folds into `created` for a client that saw neither.
    let (status, first) = delta(app.clone(), family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(ids(&first, "created"), [gid("file", note).to_string()]);
    assert!(ids(&first, "updated").is_empty(), "{first}");
    assert_eq!(first["has_more"], false);

    // A client that held the state after the upload sees the rename as `updated`.
    let (status, second) = delta(app, family.id, &after_create, 500).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(ids(&second, "updated"), [gid("file", note).to_string()]);
    assert!(ids(&second, "created").is_empty(), "{second}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cross_space_move_is_destroyed_and_created() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let family_root = node_id(&family.root);
    let home = listed(&ctx, &admin, SpaceKind::Home).await;
    let home_root = node_id(&home.root);

    let mut tx = begin(db.db(), h).await;
    let note = linked_file(&mut tx, &admin, family.id, family_root, "notes.txt").await;
    tx.commit().await.unwrap();
    let (from_family, from_home) = (
        listed(&ctx, &admin, SpaceKind::Shared).await.state,
        listed(&ctx, &admin, SpaceKind::Home).await.state,
    );

    // The move swaps the row and its parent tuple, then records both spaces in one
    // transaction, lowest collection first (D11).
    let mut tx = begin(db.db(), h).await;
    sqlx::query("UPDATE m_files.nodes SET space_id = $2, parent_id = $3 WHERE id = $1")
        .bind(note)
        .bind(home.id)
        .bind(home_root)
        .execute(tx.conn())
        .await
        .unwrap();
    let object = ObjectRef::new("files/file", note);
    engine()
        .write(
            &mut tx,
            &admin,
            &[TupleWrite::permanent(TupleKey::new(
                object.clone(),
                "parent",
                SubjectRef::new("files/folder", home_root),
            ))],
            &[TupleKey::new(
                object,
                "parent",
                SubjectRef::new("files/folder", family_root),
            )],
        )
        .await
        .unwrap();
    let mut collections = [
        (family_root, ChangeKind::Destroyed),
        (home_root, ChangeKind::Created),
    ];
    collections.sort_by_key(|(root, _)| changes::collection(*root));
    for (root, kind) in collections {
        changes::record(&ctx, &mut tx, root, &[(gid("file", note), kind)])
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), admin, "test");
    let (status, moved) = delta(app.clone(), family.id, &from_family, 500).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(ids(&moved, "destroyed"), [gid("file", note).to_string()]);
    let (status, arrived) = delta(app, home.id, &from_home, 500).await;
    assert_eq!(status, StatusCode::OK, "{arrived}");
    assert_eq!(ids(&arrived, "created"), [gid("file", note).to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn trashing_big_folder_records_one_change() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);

    let mut tx = begin(db.db(), h).await;
    let photos = folder(&mut tx, family.id, root, "Photos").await;
    let children: Vec<Uuid> = (1..=2000).map(|_| Uuid::now_v7()).collect();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, size) \
         SELECT core.current_household(), c.id, 'file', $1, $2, \
                'photo-' || c.n || '.jpg', 'photo-' || c.n || '.jpg', 'managed', \
                decode(repeat('00', 32), 'hex'), 1 \
           FROM unnest($3::uuid[]) WITH ORDINALITY AS c(id, n)",
    )
    .bind(family.id)
    .bind(photos)
    .bind(&children)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let state = listed(&ctx, &admin, SpaceKind::Shared).await.state;

    // Trashing records the folder alone: a client drops the local subtree.
    let mut tx = begin(db.db(), h).await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(photos)
        .execute(tx.conn())
        .await
        .unwrap();
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("folder", photos), ChangeKind::Destroyed)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), admin, "test");
    let (status, body) = delta(app, family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body, "destroyed"), [gid("folder", photos).to_string()]);
    assert!(ids(&body, "created").is_empty(), "{body}");
    assert!(ids(&body, "updated").is_empty(), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_of_invisible_space_is_not_found() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let guest = member(db.db(), h, "guest").await;
    let ctx = context(db.db());
    let family = spaces::create(
        &ctx,
        &admin,
        NewSpace {
            name: "Family".to_owned(),
            audience: Audience::Members,
            role: SpaceRole::Editor,
        },
    )
    .await
    .unwrap();

    // Guests are outside the space's audience.
    let app = app(&db, context(db.db()), guest, "test");
    let (status, body) = delta(app.clone(), family.id, "garbage", 500).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");

    // An unknown space is the same answer, so ids do not leak.
    let (status, _) = delta(app, Uuid::now_v7(), "garbage", 500).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn state_before_share_is_410() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let bob = member(db.db(), h, "member").await;
    let carol = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);

    // Bob views the space and takes its state from the listing.
    let state = listed(&ctx, &bob, SpaceKind::Shared).await.state;

    // A share changes who can see the household's objects.
    let mut tx = begin(db.db(), h).await;
    engine()
        .write(
            &mut tx,
            &admin,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", root),
                "viewer",
                SubjectRef::new("core/account", carol.account_id().unwrap().uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), bob, "test");
    let (status, problem) = delta(app, family.id, &state, 500).await;
    assert_eq!(status, StatusCode::GONE, "{problem}");
    assert_eq!(
        problem["type"],
        "urn:stube:problem:cannot-calculate-changes"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn large_copy_never_exceeds_500_changes_per_transaction() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);
    let state = family.state.clone();

    // A 1200-file folder copy, committed in batches of 250, each with its parent tuple.
    let copies: Vec<Uuid> = (1..=1200).map(|_| Uuid::now_v7()).collect();
    let mut tx = begin(db.db(), h).await;
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, size) \
         SELECT core.current_household(), c.id, 'file', $1, $2, \
                'copy-' || c.n || '.jpg', 'copy-' || c.n || '.jpg', 'managed', \
                decode(repeat('00', 32), 'hex'), 1 \
           FROM unnest($3::uuid[]) WITH ORDINALITY AS c(id, n)",
    )
    .bind(family.id)
    .bind(root)
    .bind(&copies)
    .execute(tx.conn())
    .await
    .unwrap();
    let tuples: Vec<TupleWrite> = copies
        .iter()
        .map(|id| {
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", *id),
                "parent",
                SubjectRef::new("files/folder", root),
            ))
        })
        .collect();
    engine().write(&mut tx, &admin, &tuples, &[]).await.unwrap();
    tx.commit().await.unwrap();

    for batch in copies.chunks(250) {
        let entries: Vec<(GlobalId, ChangeKind)> = batch
            .iter()
            .map(|id| (gid("file", *id), ChangeKind::Created))
            .collect();
        let mut tx = begin(db.db(), h).await;
        changes::record(&ctx, &mut tx, root, &entries)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    // The recorder refuses a transaction that alone exceeds the page size.
    let mut tx = begin(db.db(), h).await;
    let too_many = vec![(gid("file", copies[0]), ChangeKind::Created); MAX_PER_TRANSACTION + 1];
    let error = changes::record(&ctx, &mut tx, root, &too_many)
        .await
        .unwrap_err();
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let app = app(&db, context(db.db()), admin, "test");
    let (status, first) = delta(app.clone(), family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(ids(&first, "created").len(), 500, "{first}");
    assert_eq!(first["has_more"], true);
    let (status, second) = delta(
        app.clone(),
        family.id,
        first["new_state"].as_str().unwrap(),
        500,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(ids(&second, "created").len(), 500, "{second}");
    assert_eq!(second["has_more"], true);
    let (status, third) = delta(app, family.id, second["new_state"].as_str().unwrap(), 500).await;
    assert_eq!(status, StatusCode::OK, "{third}");
    assert_eq!(ids(&third, "created").len(), 200, "{third}");
    assert_eq!(third["has_more"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_listing_carries_the_space_state() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let _home = listed(&ctx, &admin, SpaceKind::Home).await;
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);
    let before = family.state.clone();

    let mut tx = begin(db.db(), h).await;
    let note = linked_file(&mut tx, &admin, family.id, root, "notes.txt").await;
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("file", note), ChangeKind::Created)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), admin, "test");
    let (status, body) = call(
        app.clone(),
        Method::GET,
        &format!("/api/files/v1/folders/{root}/children"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["name"], "notes.txt");
    let state = body["state"].as_str().unwrap().to_owned();

    // The state the listing carried covers the upload it shows, and the older state
    // still reports it as a change.
    let (status, fresh) = delta(app.clone(), family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    assert!(ids(&fresh, "created").is_empty(), "{fresh}");
    let (status, earlier) = delta(app, family.id, &before, 500).await;
    assert_eq!(status, StatusCode::OK, "{earlier}");
    assert_eq!(ids(&earlier, "created"), [gid("file", note).to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn trashed_file_is_destroyed_for_space_member() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);

    let mut tx = begin(db.db(), h).await;
    let report = linked_file(&mut tx, &admin, family.id, root, "report.pdf").await;
    tx.commit().await.unwrap();
    let state = listed(&ctx, &bob, SpaceKind::Shared).await.state;

    // The trashed node keeps its row and its live tuples: only the space root was
    // checked, so the member who views the space saw it.
    let mut tx = begin(db.db(), h).await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(report)
        .execute(tx.conn())
        .await
        .unwrap();
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("file", report), ChangeKind::Destroyed)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), bob, "test");
    let (status, body) = delta(app, family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body, "destroyed"), [gid("file", report).to_string()]);
    assert!(ids(&body, "created").is_empty(), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn moved_out_file_is_destroyed_for_space_member() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);
    let home = listed(&ctx, &admin, SpaceKind::Home).await;
    let home_root = node_id(&home.root);

    let mut tx = begin(db.db(), h).await;
    let report = linked_file(&mut tx, &admin, family.id, root, "report.pdf").await;
    tx.commit().await.unwrap();
    let state = listed(&ctx, &bob, SpaceKind::Shared).await.state;

    // The file moves into the admin's private home: Bob cannot view it any more, but he
    // saw it before the move.
    let mut tx = begin(db.db(), h).await;
    sqlx::query("UPDATE m_files.nodes SET space_id = $2, parent_id = $3 WHERE id = $1")
        .bind(report)
        .bind(home.id)
        .bind(home_root)
        .execute(tx.conn())
        .await
        .unwrap();
    let object = ObjectRef::new("files/file", report);
    engine()
        .write(
            &mut tx,
            &admin,
            &[TupleWrite::permanent(TupleKey::new(
                object.clone(),
                "parent",
                SubjectRef::new("files/folder", home_root),
            ))],
            &[TupleKey::new(
                object,
                "parent",
                SubjectRef::new("files/folder", root),
            )],
        )
        .await
        .unwrap();
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("file", report), ChangeKind::Destroyed)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), bob, "test");
    let (status, body) = delta(app, family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body, "destroyed"), [gid("file", report).to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_file_never_visible_is_not_reported() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let root = node_id(&family.root);
    let home = listed(&ctx, &admin, SpaceKind::Home).await;
    let home_root = node_id(&home.root);

    // A file of the admin's private home, which Bob never viewed.
    let mut tx = begin(db.db(), h).await;
    let secret = linked_file(&mut tx, &admin, home.id, home_root, "secret.txt").await;
    tx.commit().await.unwrap();
    let state = listed(&ctx, &bob, SpaceKind::Shared).await.state;

    // The purge deletes the row; the destroyed entry is recorded in the home's
    // collection and, to prove the filter, in the collection Bob reads too.
    let mut tx = begin(db.db(), h).await;
    changes::record(
        &ctx,
        &mut tx,
        root,
        &[(gid("file", secret), ChangeKind::Destroyed)],
    )
    .await
    .unwrap();
    changes::record(
        &ctx,
        &mut tx,
        home_root,
        &[(gid("file", secret), ChangeKind::Destroyed)],
    )
    .await
    .unwrap();
    sqlx::query("DELETE FROM m_files.nodes WHERE id = $1")
        .bind(secret)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let app = app(&db, context(db.db()), bob, "test");
    let (status, body) = delta(app.clone(), family.id, &state, 500).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        ids(&body, "destroyed").is_empty(),
        "a node Bob never viewed is not reported: {body}"
    );
    // The home itself stays invisible.
    let (status, _) = delta(app, home.id, "garbage", 500).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn link_principal_cannot_sync_a_space() {
    use stube_sdk::principal::{Jti, Scopes};

    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let admin = member(db.db(), h, "admin").await;
    let ctx = context(db.db());
    let family = shared(&ctx, &admin, "Family").await;
    let link = Principal::mint_link(
        GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
        h,
        Jti::new("link"),
        Scopes::default(),
    );

    // D12: `/changes` refuses link principals; they are rooted at the linked node.
    let app = app(&db, context(db.db()), link, "test");
    let (status, problem) = delta(app, family.id, "garbage", 500).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:forbidden");
}

/// The route is a read:
#[test]
fn changes_route_is_a_read_operation() {
    let routes = changes::routes();
    let route = routes
        .iter()
        .find(|r| r.path == "/spaces/{id}/changes")
        .unwrap();
    assert_eq!(route.method.as_str(), "GET");
    assert_eq!(route.meta.scope, stube_sdk::ScopeLevel::Read);
    assert_eq!(route.meta.idempotency, stube_sdk::IdempotencyMode::None);
}
