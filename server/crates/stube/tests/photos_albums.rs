//! Albums stay private to their owner (photos task 13.1c): the real activity feed, the real
//! change log with its production filter and the real `GET /albums/{id}` show another
//! member, an admin, a guest and another household nothing, while the owner sees the album;
//! the same holds for the photos of an album (13.2a): the real route lists them, follows the
//! owner's library and leaves hidden photos out, and an add shows in the feed and change log
//! to its owner only.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::sync::Arc;

use parity::Fixture;
use serde_json::{Value, json};
use stube_authz::ModuleAuthz;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_gateway::{PgChanges, ZeroEpoch};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, AuthzChangeFilter, CORE_ID, ChangeSet, Changes, GlobalId, Principal};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write photos:read photos:write";

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_photos::Photos::default()),
    ];
    Fixture::with_modules_and_env(modules, &env).await
}

fn engine() -> Arc<Engine> {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let photos = stube_photos::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| (CORE_ID, def))
            .chain(files.iter().map(|def| ("files", def)))
            .chain(photos.iter().map(|def| ("photos", def))),
    )
    .unwrap();
    Arc::new(Engine::new(Arc::new(schema)))
}

/// A household member with `role`.
async fn member(f: &Fixture, role: &str) -> AccountId {
    let account = f.new_member().await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = $1 WHERE household_id = $2 AND account_id = $3",
    )
    .bind(role)
    .bind(f.home)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    account
}

fn token(f: &Fixture, account: AccountId) -> String {
    f.token_for(account, "user", SCOPES, "/api")
}

fn principal(account: AccountId, f: &Fixture, role: Role) -> Principal {
    let scopes: Scopes = ["core:read", "photos:read"].into_iter().collect();
    Principal::mint(PrincipalKind::User, Jti::new("albums"), scopes)
        .with_account_id(account)
        .with_household_id(f.home)
        .with_membership_role(role)
}

/// Creates an album as the fixture's account; returns its body.
fn create_album(f: &Fixture) -> Value {
    let made = f.rest(
        &token(f, f.account),
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "Private"})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    made.body
}

fn album_path(album: &Value) -> String {
    let uuid = album["id"].as_str().unwrap().rsplit(':').next().unwrap();
    format!("/api/photos/v1/albums/{uuid}")
}

/// The ids of the objects the household feed shows `account` a `Create` of.
fn created_in_feed(f: &Fixture, account: AccountId) -> Vec<String> {
    let feed = f.rest(
        &token(f, account),
        "GET",
        "/api/v1/activity?limit=100",
        None,
    );
    assert_eq!(feed.status, 200, "{}", feed.text);
    feed.body["orderedItems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["type"] == "Create")
        .filter_map(|entry| entry["object"]["id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn album_create_activity_hidden_from_other_member_and_admin_in_feed() {
    let f = fixture().await;
    let album = create_album(&f);
    let id = album["id"].as_str().unwrap().to_owned();

    let owner = created_in_feed(&f, f.account);
    let other = created_in_feed(&f, member(&f, "member").await);
    let admin = created_in_feed(&f, member(&f, "admin").await);

    assert!(owner.contains(&id), "the owner sees the Create: {owner:?}");
    assert!(!other.contains(&id), "{other:?}");
    assert!(!admin.contains(&id), "{admin:?}");
    f.stop().await;
}

/// The album ids `account` is told were created since `state`, by the change log the
/// server wrote and the production filter, as `/changes` would answer.
async fn created_since(
    f: &Fixture,
    changes: &PgChanges,
    who: &Principal,
    state: &stube_sdk::SyncState,
) -> ChangeSet {
    let authz = ModuleAuthz::new(engine(), "photos");
    let mut tx = tx(f).await;
    let delta = changes
        .since(
            &mut tx,
            who,
            "photos/albums",
            state,
            100,
            &AuthzChangeFilter::new(&authz),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    delta
}

async fn tx(f: &Fixture) -> stube_sdk::HouseholdTx {
    ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.albums-test"))
        .await
        .unwrap()
}

/// Photos has no `/changes` route yet, so this reads the change log the server wrote through
/// the core's `Changes::since` and the production `AuthzChangeFilter`: the delta a route
/// would return.
#[tokio::test(flavor = "multi_thread")]
async fn album_change_hidden_from_other_member_and_admin_in_changes() {
    let f = fixture().await;
    let (ring, _) = KeyRing::generate(1).unwrap();
    let changes = PgChanges::new(Arc::new(PgSealer::new(ring)), Arc::new(ZeroEpoch));
    let people = [
        principal(f.account, &f, Role::Owner),
        principal(member(&f, "member").await, &f, Role::Member),
        principal(member(&f, "admin").await, &f, Role::Admin),
    ];
    let mut states = Vec::new();
    for who in &people {
        let mut tx = tx(&f).await;
        states.push(changes.state(&mut tx, who, "photos/albums").await.unwrap());
        tx.commit().await.unwrap();
    }
    let album: GlobalId = create_album(&f)["id"].as_str().unwrap().parse().unwrap();

    let [owner, other, admin] = [0, 1, 2].map(|i| (&people[i], &states[i]));
    let owner = created_since(&f, &changes, owner.0, owner.1).await;
    let other = created_since(&f, &changes, other.0, other.1).await;
    let admin = created_since(&f, &changes, admin.0, admin.1).await;

    assert_eq!(owner.created, [album], "the owner sees the change");
    assert!(
        other.created.is_empty() && other.updated.is_empty(),
        "{other:?}"
    );
    assert!(
        admin.created.is_empty() && admin.updated.is_empty(),
        "{admin:?}"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn album_get_denied_variants() {
    let f = fixture().await;
    let album = create_album(&f);
    let path = album_path(&album);
    let owner = f.rest(&token(&f, f.account), "GET", &path, None);
    assert_eq!(owner.status, 200, "{}", owner.text);

    // The owner's own account, acting in another household, cannot see the album either.
    f.join_other().await;
    let elsewhere = f.token("user", SCOPES, "/api", f.other);
    let guest = token(&f, member(&f, "guest").await);
    for (who, token) in [("another household", elsewhere), ("a guest", guest)] {
        let denied = f.rest(&token, "GET", &path, None);
        assert_eq!(denied.status, 404, "{who}: {}", denied.text);
        assert_eq!(denied.problem(), "urn:stube:problem:not-found", "{who}");
    }
    f.stop().await;
}

/// A photo the owner holds, in no album; returns the asset and the file `viewer` tuple whose
/// removal revokes the owner's hold on it.
async fn seed_photo(f: &Fixture) -> (Uuid, TupleKey) {
    seed_file_photo(f, f.account, "viewer").await
}

/// A photo `who` holds and may pass on.
async fn seed_photo_of(f: &Fixture, who: AccountId) -> (Uuid, TupleKey) {
    seed_file_photo(f, who, "editor").await
}

/// A photo of a file `who` holds as `relation`.
async fn seed_file_photo(f: &Fixture, who: AccountId, relation: &'static str) -> (Uuid, TupleKey) {
    let (asset, file) = (Uuid::now_v7(), Uuid::now_v7());
    let owner = principal(f.account, f, Role::Owner);
    let mut tx = tx(f).await;
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
         kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
         taken_source) VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', \
         'image/jpeg', 4, 'a.jpg', 'Photos', 'ready', '2026-07-12 10:00:00', \
         '2026-07-12 10:00:00', 'exif')",
    )
    .bind(asset)
    .bind(file)
    .execute(tx.conn())
    .await
    .unwrap();
    let me = SubjectRef::new("core/account", who.uuid());
    let viewer = TupleKey::new(ObjectRef::new("files/file", file), relation, me);
    let source = TupleKey::new(
        ObjectRef::new("photos/asset", asset),
        "source",
        SubjectRef::new("files/file", file),
    );
    let add = [
        TupleWrite::permanent(source),
        TupleWrite::permanent(viewer.clone()),
    ];
    engine().write(&mut tx, &owner, &add, &[]).await.unwrap();
    tx.commit().await.unwrap();
    (asset, viewer)
}

/// Puts a photo the owner holds into every album, as the cover when `cover`; returns the
/// asset and the file `viewer` tuple whose removal revokes the owner's hold on it.
async fn seed_item(f: &Fixture, cover: bool) -> (Uuid, TupleKey) {
    let (asset, viewer) = seed_photo(f).await;
    let mut tx = tx(f).await;
    // The cover counts only as an item of the album.
    sqlx::query(
        "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
         SELECT household_id, id, $1, owner_account FROM m_photos.albums",
    )
    .bind(asset)
    .execute(tx.conn())
    .await
    .unwrap();
    if cover {
        sqlx::query("UPDATE m_photos.albums SET cover_asset_id = $1")
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    (asset, viewer)
}

async fn remove_tuple(f: &Fixture, tuple: TupleKey) {
    let owner = principal(f.account, f, Role::Owner);
    let mut tx = tx(f).await;
    engine()
        .write(&mut tx, &owner, &[], &[tuple])
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An album's cover is the owner's only while they hold the photo: revoking their access to
/// its file hides the cover on the next `GET`, over the real route.
#[tokio::test(flavor = "multi_thread")]
async fn album_cover_hidden_after_library_revoked_over_http() {
    let f = fixture().await;
    let album = create_album(&f);
    let (asset, viewer) = seed_item(&f, true).await;
    let path = album_path(&album);
    let shown = f.rest(&token(&f, f.account), "GET", &path, None);
    assert_eq!(shown.body["cover"], format!("stube:photos:asset:{asset}"));

    remove_tuple(&f, viewer).await;

    let hidden = f.rest(&token(&f, f.account), "GET", &path, None);
    assert_eq!(hidden.status, 200, "{}", hidden.text);
    assert_eq!(hidden.body["cover"], Value::Null);
    f.stop().await;
}

/// The list's count and cover are live too: they drop a photo the owner no longer holds.
#[tokio::test(flavor = "multi_thread")]
async fn album_list_count_follows_library_revocation() {
    let f = fixture().await;
    create_album(&f);
    let (asset, viewer) = seed_item(&f, false).await;
    let owner = token(&f, f.account);
    let shown = f.rest(&owner, "GET", "/api/photos/v1/albums", None);
    assert_eq!(shown.status, 200, "{}", shown.text);
    assert_eq!(shown.body["items"][0]["count"], 1);
    assert_eq!(
        shown.body["items"][0]["cover"],
        format!("stube:photos:asset:{asset}")
    );

    remove_tuple(&f, viewer).await;

    let hidden = f.rest(&owner, "GET", "/api/photos/v1/albums", None);
    assert_eq!(hidden.body["items"][0]["count"], 0);
    assert_eq!(hidden.body["items"][0]["cover"], Value::Null);
    f.stop().await;
}

/// Everyone but the owner gets an empty list, and the owner loses the album when their
/// role or their owner tuple goes, over the real routes.
#[tokio::test(flavor = "multi_thread")]
async fn album_list_denied_variants() {
    let f = fixture().await;
    let album = create_album(&f);
    let path = album_path(&album);
    let list = "/api/photos/v1/albums?filter=all";
    let shown = f.rest(&token(&f, f.account), "GET", list, None);
    assert_eq!(shown.body["items"][0]["id"], album["id"], "{}", shown.text);

    f.join_other().await;
    let elsewhere = f.token("user", SCOPES, "/api", f.other);
    let people = [
        ("another member", token(&f, member(&f, "member").await)),
        ("an admin", token(&f, member(&f, "admin").await)),
        ("a guest", token(&f, member(&f, "guest").await)),
        ("another household", elsewhere),
    ];
    for (who, token) in people {
        let seen = f.rest(&token, "GET", list, None);
        assert_eq!(seen.status, 200, "{who}: {}", seen.text);
        assert_eq!(seen.body["items"], json!([]), "{who}");
    }

    // The owner, demoted to a guest, sees nothing and cannot read the album.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let demoted = token(&f, f.account);
    assert_eq!(f.rest(&demoted, "GET", list, None).body["items"], json!([]));
    assert_eq!(f.rest(&demoted, "GET", &path, None).status, 404);

    // Restored to a member without the owner tuple, they see nothing either.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'owner' WHERE account_id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let uuid: Uuid = album["id"]
        .as_str()
        .unwrap()
        .parse::<GlobalId>()
        .unwrap()
        .uuid();
    let tuple = TupleKey::new(
        ObjectRef::new("photos/album", uuid),
        "owner",
        SubjectRef::new("core/account", f.account.uuid()),
    );
    remove_tuple(&f, tuple).await;
    let orphan = token(&f, f.account);
    assert_eq!(f.rest(&orphan, "GET", list, None).body["items"], json!([]));
    assert_eq!(f.rest(&orphan, "GET", &path, None).status, 404);
    f.stop().await;
}

/// The owner's `GET /albums/{id}/assets` ids.
fn listed(f: &Fixture, token: &str, album: &Value, query: &str) -> Vec<String> {
    let path = format!("{}/assets{query}", album_path(album));
    let page = f.rest(token, "GET", &path, None);
    assert_eq!(page.status, 200, "{}", page.text);
    page.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Everyone but the owner gets `404` for the photos of an album, and the owner loses them when
/// their role or their owner tuple goes, over the real route.
#[tokio::test(flavor = "multi_thread")]
async fn album_assets_list_denied_variants() {
    let f = fixture().await;
    let album = create_album(&f);
    let (asset, _) = seed_item(&f, false).await;
    let path = format!("{}/assets", album_path(&album));
    assert_eq!(
        listed(&f, &token(&f, f.account), &album, ""),
        [format!("stube:photos:asset:{asset}")]
    );

    f.join_other().await;
    let elsewhere = f.token("user", SCOPES, "/api", f.other);
    let people = [
        ("another member", token(&f, member(&f, "member").await)),
        ("an admin", token(&f, member(&f, "admin").await)),
        ("a guest", token(&f, member(&f, "guest").await)),
        ("another household", elsewhere),
    ];
    for (who, token) in people {
        let denied = f.rest(&token, "GET", &path, None);
        assert_eq!(denied.status, 404, "{who}: {}", denied.text);
        assert_eq!(denied.problem(), "urn:stube:problem:not-found", "{who}");
    }

    // The owner, demoted to a guest, cannot list the photos.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let demoted = f.rest(&token(&f, f.account), "GET", &path, None);
    assert_eq!(demoted.status, 404, "{}", demoted.text);

    // Restored to an owner without the owner tuple, they cannot either.
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'owner' WHERE account_id = $1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let uuid: Uuid = album["id"]
        .as_str()
        .unwrap()
        .parse::<GlobalId>()
        .unwrap()
        .uuid();
    let tuple = TupleKey::new(
        ObjectRef::new("photos/album", uuid),
        "owner",
        SubjectRef::new("core/account", f.account.uuid()),
    );
    remove_tuple(&f, tuple).await;
    let orphan = f.rest(&token(&f, f.account), "GET", &path, None);
    assert_eq!(orphan.status, 404, "{}", orphan.text);
    f.stop().await;
}

/// The photos of an album are live: one the owner no longer holds leaves the page at once.
#[tokio::test(flavor = "multi_thread")]
async fn album_assets_list_follows_library_revocation() {
    let f = fixture().await;
    let album = create_album(&f);
    let (asset, viewer) = seed_item(&f, false).await;
    let owner = token(&f, f.account);
    assert_eq!(
        listed(&f, &owner, &album, ""),
        [format!("stube:photos:asset:{asset}")]
    );

    remove_tuple(&f, viewer).await;

    assert_eq!(listed(&f, &owner, &album, ""), Vec::<String>::new());
    f.stop().await;
}

/// A photo the owner hid is not listed, with or without `include_hidden`, over the real route.
#[tokio::test(flavor = "multi_thread")]
async fn hidden_asset_not_listed_over_real_stack() {
    let f = fixture().await;
    let album = create_album(&f);
    let (asset, _) = seed_item(&f, false).await;
    let owner = token(&f, f.account);
    assert_eq!(listed(&f, &owner, &album, "").len(), 1);

    let mut tx = tx(&f).await;
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
         VALUES (core.current_household(), $1, $2, true)",
    )
    .bind(asset)
    .bind(f.account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for query in ["", "?include_hidden=true"] {
        assert_eq!(
            listed(&f, &owner, &album, query),
            Vec::<String>::new(),
            "{query}"
        );
    }
    f.stop().await;
}

/// Adds `asset` to the album as the owner; returns the reply.
fn add_to(f: &Fixture, album: &Value, asset: Uuid) -> parity::Reply {
    let path = format!("{}/assets", album_path(album));
    let body = json!({"assets": [format!("stube:photos:asset:{asset}")]});
    f.rest(&token(f, f.account), "POST", &path, Some(body))
}

/// The ids of the objects the household feed shows `account` an `Add` to.
fn added_in_feed(f: &Fixture, account: AccountId) -> Vec<String> {
    let feed = f.rest(
        &token(f, account),
        "GET",
        "/api/v1/activity?limit=100",
        None,
    );
    assert_eq!(feed.status, 200, "{}", feed.text);
    feed.body["orderedItems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["type"] == "Add")
        .filter_map(|entry| entry["object"]["id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn album_add_activity_hidden_from_other_member_and_admin_in_feed() {
    let f = fixture().await;
    let album = create_album(&f);
    let id = album["id"].as_str().unwrap().to_owned();
    let (asset, _) = seed_photo(&f).await;
    let added = add_to(&f, &album, asset);
    assert_eq!(added.status, 200, "{}", added.text);

    let owner = added_in_feed(&f, f.account);
    let other = added_in_feed(&f, member(&f, "member").await);
    let admin = added_in_feed(&f, member(&f, "admin").await);

    assert!(owner.contains(&id), "the owner sees the Add: {owner:?}");
    assert!(!other.contains(&id), "{other:?}");
    assert!(!admin.contains(&id), "{admin:?}");
    f.stop().await;
}

/// As `album_change_hidden_from_other_member_and_admin_in_changes`, for an add: the change log
/// the server wrote and the production filter tell the owner the album changed, and nobody else.
#[tokio::test(flavor = "multi_thread")]
async fn album_add_change_hidden_from_other_member_and_admin_in_changes() {
    let f = fixture().await;
    let (ring, _) = KeyRing::generate(1).unwrap();
    let changes = PgChanges::new(Arc::new(PgSealer::new(ring)), Arc::new(ZeroEpoch));
    let people = [
        principal(f.account, &f, Role::Owner),
        principal(member(&f, "member").await, &f, Role::Member),
        principal(member(&f, "admin").await, &f, Role::Admin),
    ];
    let album = create_album(&f);
    let (asset, _) = seed_photo(&f).await;
    let mut states = Vec::new();
    for who in &people {
        let mut tx = tx(&f).await;
        states.push(changes.state(&mut tx, who, "photos/albums").await.unwrap());
        tx.commit().await.unwrap();
    }
    let added = add_to(&f, &album, asset);
    assert_eq!(added.status, 200, "{}", added.text);
    let album: GlobalId = album["id"].as_str().unwrap().parse().unwrap();

    let [owner, other, admin] = [0, 1, 2].map(|i| (&people[i], &states[i]));
    let owner = created_since(&f, &changes, owner.0, owner.1).await;
    let other = created_since(&f, &changes, other.0, other.1).await;
    let admin = created_since(&f, &changes, admin.0, admin.1).await;

    assert_eq!(
        owner.updated,
        [album],
        "the owner sees the change: {owner:?}"
    );
    assert!(
        other.created.is_empty() && other.updated.is_empty(),
        "{other:?}"
    );
    assert!(
        admin.created.is_empty() && admin.updated.is_empty(),
        "{admin:?}"
    );
    f.stop().await;
}

/// Removes `asset` from the album as the owner; returns the reply.
fn remove_from(f: &Fixture, album: &Value, asset: Uuid) -> parity::Reply {
    let path = format!("{}/assets/remove", album_path(album));
    let body = json!({"assets": [format!("stube:photos:asset:{asset}")]});
    f.rest(&token(f, f.account), "POST", &path, Some(body))
}

/// The ids of the objects the household feed shows `account` a `Remove` from.
fn removed_in_feed(f: &Fixture, account: AccountId) -> Vec<String> {
    let feed = f.rest(
        &token(f, account),
        "GET",
        "/api/v1/activity?limit=100",
        None,
    );
    assert_eq!(feed.status, 200, "{}", feed.text);
    feed.body["orderedItems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["type"] == "Remove")
        .filter_map(|entry| entry["object"]["id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn album_remove_activity_hidden_from_other_member_and_admin_in_feed() {
    let f = fixture().await;
    let album = create_album(&f);
    let id = album["id"].as_str().unwrap().to_owned();
    let (asset, _) = seed_photo(&f).await;
    assert_eq!(add_to(&f, &album, asset).status, 200);
    let removed = remove_from(&f, &album, asset);
    assert_eq!(removed.status, 200, "{}", removed.text);

    let owner = removed_in_feed(&f, f.account);
    let other = removed_in_feed(&f, member(&f, "member").await);
    let admin = removed_in_feed(&f, member(&f, "admin").await);

    assert!(owner.contains(&id), "the owner sees the Remove: {owner:?}");
    assert!(!other.contains(&id), "{other:?}");
    assert!(!admin.contains(&id), "{admin:?}");
    // As stored: the removal names the album it was taken out of as its origin; the add that put
    // the photo there has a target and no origin. (The feed shows neither field.)
    let album_id = Uuid::parse_str(id.rsplit(':').next().unwrap()).unwrap();
    let mut tx = f.db().instance_tx().await.unwrap();
    let stored: Vec<(String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT type, target_id, origin_id FROM core.activities \
         WHERE object_id = $1 AND type IN ('Add', 'Remove') ORDER BY id",
    )
    .bind(album_id)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        stored,
        [
            ("Add".to_owned(), Some(album_id), None),
            ("Remove".to_owned(), Some(album_id), Some(album_id)),
        ]
    );
    f.stop().await;
}

/// As `album_add_change_hidden_from_other_member_and_admin_in_changes`, for a removal.
#[tokio::test(flavor = "multi_thread")]
async fn album_remove_change_hidden_from_other_member_and_admin_in_changes() {
    let f = fixture().await;
    let (ring, _) = KeyRing::generate(1).unwrap();
    let changes = PgChanges::new(Arc::new(PgSealer::new(ring)), Arc::new(ZeroEpoch));
    let people = [
        principal(f.account, &f, Role::Owner),
        principal(member(&f, "member").await, &f, Role::Member),
        principal(member(&f, "admin").await, &f, Role::Admin),
    ];
    let album = create_album(&f);
    let (asset, _) = seed_photo(&f).await;
    assert_eq!(add_to(&f, &album, asset).status, 200);
    let mut states = Vec::new();
    for who in &people {
        let mut tx = tx(&f).await;
        states.push(changes.state(&mut tx, who, "photos/albums").await.unwrap());
        tx.commit().await.unwrap();
    }
    let removed = remove_from(&f, &album, asset);
    assert_eq!(removed.status, 200, "{}", removed.text);
    let album: GlobalId = album["id"].as_str().unwrap().parse().unwrap();

    let [owner, other, admin] = [0, 1, 2].map(|i| (&people[i], &states[i]));
    let owner = created_since(&f, &changes, owner.0, owner.1).await;
    let other = created_since(&f, &changes, other.0, other.1).await;
    let admin = created_since(&f, &changes, admin.0, admin.1).await;

    assert_eq!(
        owner.updated,
        [album],
        "the owner sees the change: {owner:?}"
    );
    assert!(
        other.created.is_empty() && other.updated.is_empty(),
        "{other:?}"
    );
    assert!(
        admin.created.is_empty() && admin.updated.is_empty(),
        "{admin:?}"
    );
    f.stop().await;
}

/// A removed photo leaves the album's count, cover and listing, and nothing else: the owner
/// still holds it.
#[tokio::test(flavor = "multi_thread")]
async fn removed_item_leaves_the_list_count_cover_and_listing() {
    let f = fixture().await;
    let album = create_album(&f);
    let owner = token(&f, f.account);
    let (kept, _) = seed_photo(&f).await;
    let (gone, _) = seed_photo(&f).await;
    for asset in [kept, gone] {
        assert_eq!(add_to(&f, &album, asset).status, 200);
    }
    let shown = f.rest(&owner, "GET", "/api/photos/v1/albums", None);
    assert_eq!(shown.body["items"][0]["count"], 2, "{}", shown.text);

    let removed = remove_from(&f, &album, gone);

    assert_eq!(removed.status, 200, "{}", removed.text);
    let after = f.rest(&owner, "GET", "/api/photos/v1/albums", None);
    assert_eq!(after.body["items"][0]["count"], 1, "{}", after.text);
    assert_eq!(
        after.body["items"][0]["cover"],
        format!("stube:photos:asset:{kept}")
    );
    assert_eq!(
        listed(&f, &owner, &album, ""),
        [format!("stube:photos:asset:{kept}")]
    );
    let still_there = f.rest(
        &owner,
        "GET",
        &format!("/api/photos/v1/assets/{gone}"),
        None,
    );
    assert_eq!(still_there.status, 200, "{}", still_there.text);
    f.stop().await;
}

/// A deleted album is gone from its owner's view and change log, stays invisible to everyone
/// else, and leaves its photo in the library.
#[tokio::test(flavor = "multi_thread")]
async fn album_delete_shows_in_the_owners_changes_only_and_keeps_the_photo() {
    let f = fixture().await;
    let (ring, _) = KeyRing::generate(1).unwrap();
    let changes = PgChanges::new(Arc::new(PgSealer::new(ring)), Arc::new(ZeroEpoch));
    let people = [
        principal(f.account, &f, Role::Owner),
        principal(member(&f, "member").await, &f, Role::Member),
        principal(member(&f, "admin").await, &f, Role::Admin),
    ];
    let album = create_album(&f);
    let (asset, _) = seed_photo(&f).await;
    assert_eq!(add_to(&f, &album, asset).status, 200);
    let mut states = Vec::new();
    for who in &people {
        let mut tx = tx(&f).await;
        states.push(changes.state(&mut tx, who, "photos/albums").await.unwrap());
        tx.commit().await.unwrap();
    }
    let owner = token(&f, f.account);

    let deleted = f.rest(&owner, "DELETE", &album_path(&album), None);

    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(f.rest(&owner, "GET", &album_path(&album), None).status, 404);
    let photo = format!("/api/photos/v1/assets/{asset}");
    assert_eq!(f.rest(&owner, "GET", &photo, None).status, 200);
    let album: GlobalId = album["id"].as_str().unwrap().parse().unwrap();
    for (index, (who, state)) in people.iter().zip(&states).enumerate() {
        let delta = created_since(&f, &changes, who, state).await;
        let expected = if index == 0 {
            vec![album.clone()]
        } else {
            vec![]
        };
        assert_eq!(delta.destroyed, expected, "{who:?}: {delta:?}");
    }
    f.stop().await;
}

/// The ids of the spaces and albums `account` sees.
fn home_and_albums(f: &Fixture, account: AccountId) -> (Vec<String>, Vec<String>) {
    let ids = |path: &str| {
        let scopes = format!("{SCOPES} files:read");
        let token = f.token_for(account, "user", &scopes, "/api");
        let reply = f.rest(&token, "GET", path, None);
        assert_eq!(reply.status, 200, "{path}: {}", reply.text);
        reply.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect()
    };
    (ids("/api/files/v1/spaces"), ids("/api/photos/v1/albums"))
}

/// Issue #1447: a removed member who is invited back owns what they owned.
#[tokio::test(flavor = "multi_thread")]
async fn rejoined_member_gets_home_and_albums_back() {
    let f = fixture().await;
    let leaver = member(&f, "member").await;
    let before = home_and_albums(&f, leaver);
    let made = f.rest(
        &token(&f, leaver),
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "Summer"})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let before = (before.0, home_and_albums(&f, leaver).1);
    assert_eq!((before.0.len(), before.1.len()), (1, 1), "{before:?}");

    let accounts = stube_identity::accounts::Accounts::new(f.db().clone());
    accounts
        .remove_member(f.home, leaver, leaver)
        .await
        .unwrap();
    accounts
        .add_member(f.home, leaver, Role::Member)
        .await
        .unwrap();

    assert_eq!(home_and_albums(&f, leaver), before);
    f.stop().await;
}

/// Family albums: a household owner sees that a shared album was left behind, and can end it.
#[tokio::test(flavor = "multi_thread")]
async fn household_owner_ends_a_left_behind_album_over_rest() {
    let f = fixture().await;
    let household_owner = member(&f, "owner").await;
    let leaver = member(&f, "member").await;
    let viewer = member(&f, "member").await;
    let made = f.rest(
        &token(&f, leaver),
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "Summer"})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let album: GlobalId = made.body["id"].as_str().unwrap().parse().unwrap();
    let share = TupleKey::new(
        ObjectRef::new("photos/album", album.uuid()),
        "viewer",
        SubjectRef::new("core/account", viewer.uuid()),
    );
    let mut tx = tx(&f).await;
    let owner = principal(leaver, &f, Role::Member);
    engine()
        .write(&mut tx, &owner, &[TupleWrite::permanent(share)], &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let accounts = stube_identity::accounts::Accounts::new(f.db().clone());
    accounts
        .remove_member(f.home, leaver, leaver)
        .await
        .unwrap();
    // The membership event marks the album; the test does not wait for its delivery.
    let mut tx = self::tx(&f).await;
    sqlx::query(
        "INSERT INTO m_photos.left_albums (household_id, album_id) \
         VALUES (core.current_household(), $1) ON CONFLICT DO NOTHING",
    )
    .bind(album.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let list = "/api/photos/v1/albums/left-behind";
    let listed = f.rest(&token(&f, household_owner), "GET", list, None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body["items"][0]["title"], "Summer");
    assert_eq!(listed.body["items"][0]["people"], 1);
    assert_eq!(f.rest(&token(&f, viewer), "GET", list, None).status, 403);

    let path = format!("{list}/{}", album.uuid());
    let owner = token(&f, household_owner);
    let deleted = f.rest_with_idempotency(&owner, "DELETE", &path, None, "end-summer");
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    let again = f.rest_with_idempotency(&owner, "DELETE", &path, None, "end-summer");
    assert_eq!(again.status, 204, "{}", again.text);
    assert!(again.idempotency_replayed());
    let gone = f.rest(&token(&f, viewer), "GET", &album_path(&made.body), None);
    assert_eq!(gone.status, 404, "{}", gone.text);
    f.stop().await;
}

fn global(album: &Value) -> &str {
    album["id"].as_str().unwrap()
}

fn account_gid(account: AccountId) -> String {
    format!("stube:core:account:{}", account.uuid())
}

/// The owner shares an album with a member and then with everyone in the household: the
/// named member reads it as a viewer, so does a member who joins later, and nobody else
/// does; a viewer neither shares it on nor sees with whom it is shared.
#[tokio::test(flavor = "multi_thread")]
async fn owner_shares_and_viewer_reads() {
    let f = fixture().await;
    let album = create_album(&f);
    let path = album_path(&album);
    let owner = token(&f, f.account);
    let named = member(&f, "member").await;
    let viewer = token(&f, named);
    assert_eq!(f.rest(&viewer, "GET", &path, None).status, 404);

    let share = json!({
        "object": global(&album), "subject": account_gid(named), "role": "viewer",
    });
    let shares = "/api/v1/shares";
    let made = f.rest_with_idempotency(&owner, "POST", shares, Some(share.clone()), "with-b");
    assert_eq!(made.status, 201, "{}", made.text);
    let again = f.rest_with_idempotency(&owner, "POST", shares, Some(share.clone()), "with-b");
    assert_eq!(again.status, 201, "{}", again.text);
    assert!(again.idempotency_replayed());

    let list = "/api/photos/v1/albums?filter=shared";
    let listed = f.rest(&viewer, "GET", list, None);
    assert_eq!(
        listed.body["items"][0]["id"], album["id"],
        "{}",
        listed.text
    );
    assert_eq!(listed.body["items"][0]["role"], "viewer");

    assert_eq!(f.rest(&viewer, "POST", shares, Some(share)).status, 403);
    let object = format!("{shares}?object={}", global(&album));
    assert_eq!(f.rest(&viewer, "GET", &object, None).status, 403);

    let everyone = json!({
        "object": global(&album),
        "subject": format!("stube:core:household:{}", f.home.uuid()),
        "audience": "members",
        "role": "viewer",
    });
    let made = f.rest(&owner, "POST", shares, Some(everyone));
    assert_eq!(made.status, 201, "{}", made.text);
    let later = token(&f, member(&f, "member").await);
    let seen = f.rest(&later, "GET", &path, None);
    assert_eq!(seen.status, 200, "{}", seen.text);
    assert_eq!(seen.body["role"], "viewer");

    let guest = member(&f, "guest").await;
    let to_guest = json!({
        "object": global(&album), "subject": account_gid(guest), "role": "viewer",
    });
    f.rest(&owner, "POST", shares, Some(to_guest));
    assert_eq!(f.rest(&token(&f, guest), "GET", &path, None).status, 404);
    f.join_other().await;
    let elsewhere = f.token("user", SCOPES, "/api", f.other);
    assert_eq!(f.rest(&elsewhere, "GET", &path, None).status, 404);
    f.stop().await;
}

/// An album takes no public link, no share that reaches guests and no editor.
#[tokio::test(flavor = "multi_thread")]
async fn album_link_creation_is_refused() {
    let f = fixture().await;
    let album = create_album(&f);
    let owner = token(&f, f.account);
    let refused = f.rest(
        &owner,
        "POST",
        "/api/v1/share-links",
        Some(json!({"object": global(&album), "role": "viewer"})),
    );
    assert_eq!(refused.status, 400, "{}", refused.text);
    let everyone = json!({
        "object": global(&album),
        "subject": format!("stube:core:household:{}", f.home.uuid()),
        "audience": "everyone",
        "role": "viewer",
    });
    let refused = f.rest(&owner, "POST", "/api/v1/shares", Some(everyone));
    assert_eq!(refused.status, 400, "{}", refused.text);
    let editor = json!({
        "object": global(&album),
        "subject": account_gid(member(&f, "member").await),
        "role": "editor",
    });
    let refused = f.rest(&owner, "POST", "/api/v1/shares", Some(editor));
    assert_eq!(refused.status, 400, "{}", refused.text);
    f.stop().await;
}

/// A single photo takes links only: it cannot be given to a person.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_share_of_a_photo_is_refused() {
    let f = fixture().await;
    let (asset, _) = seed_photo(&f).await;
    let share = json!({
        "object": format!("stube:photos:asset:{asset}"),
        "subject": account_gid(member(&f, "member").await),
        "role": "viewer",
    });
    let refused = f.rest(&token(&f, f.account), "POST", "/api/v1/shares", Some(share));
    assert_eq!(refused.status, 400, "{}", refused.text);
    f.stop().await;
}

async fn set_role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = $1 WHERE account_id = $2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An owner made a guest neither reads, changes, deletes nor shares the album, nor sees or
/// ends its shares; the people it was shared with keep it, and promotion brings it back.
#[tokio::test(flavor = "multi_thread")]
async fn owner_made_a_guest_cannot_reach_or_share_the_album() {
    let f = fixture().await;
    let author = member(&f, "member").await;
    let named = member(&f, "member").await;
    let other = member(&f, "member").await;
    let owner = token(&f, author);
    let made = f.rest(
        &owner,
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "Summer"})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let album = made.body;
    let path = album_path(&album);
    let shares = "/api/v1/shares";
    let share =
        |who| json!({"object": global(&album), "subject": account_gid(who), "role": "viewer"});
    let granted = f.rest(&owner, "POST", shares, Some(share(named)));
    assert_eq!(granted.status, 201, "{}", granted.text);
    let share_path = format!("{shares}/{}", granted.body["id"].as_str().unwrap());
    let of_album = format!("{shares}?object={}", global(&album));

    set_role(&f, author, "guest").await;

    let guest = token(&f, author);
    let list = f.rest(&guest, "GET", "/api/photos/v1/albums?filter=all", None);
    assert_eq!(list.body["items"], json!([]), "{}", list.text);
    let refused = [
        f.rest(&guest, "GET", &path, None),
        f.rest(&guest, "PATCH", &path, Some(json!({"title": "Mine"}))),
        f.rest(&guest, "DELETE", &path, None),
        f.rest(&guest, "POST", shares, Some(share(other))),
        f.rest(&guest, "GET", &of_album, None),
        f.rest(&guest, "DELETE", &share_path, None),
    ];
    for reply in refused {
        assert!(matches!(reply.status, 403 | 404), "{}", reply.text);
    }
    let viewer = token(&f, named);
    let seen = f.rest(&viewer, "GET", &path, None);
    assert_eq!(seen.status, 200, "{}", seen.text);
    assert_eq!(seen.body["title"], "Summer");

    set_role(&f, author, "member").await;

    let back = token(&f, author);
    assert_eq!(f.rest(&back, "GET", &path, None).status, 200);
    let still = f.rest(&back, "GET", &of_album, None);
    assert_eq!(
        still.body["items"].as_array().map(Vec::len),
        Some(1),
        "{}",
        still.text
    );
    f.stop().await;
}

/// A photo of the fixture account's own, which they may pass on; returns its asset.
async fn passable_photo(f: &Fixture) -> Uuid {
    let (asset, _) = seed_photo(f).await;
    let owner = principal(f.account, f, Role::Owner);
    let mut tx = tx(f).await;
    let file: Uuid = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    let editor = TupleKey::new(
        ObjectRef::new("files/file", file),
        "editor",
        SubjectRef::new("core/account", f.account.uuid()),
    );
    engine()
        .write(&mut tx, &owner, &[TupleWrite::permanent(editor)], &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    asset
}

/// Waits a few seconds, far less than the delay of a check after a file change, until
/// `viewer` sees `count` photos in the album.
fn sees_at_once(f: &Fixture, viewer: &str, album: &Value, count: usize) {
    let path = format!("{}/assets", album_path(album));
    let start = std::time::Instant::now();
    loop {
        let listed = f.rest(viewer, "GET", &path, None);
        let seen = listed.body["items"].as_array().map_or(0, Vec::len);
        if seen == count {
            return;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{seen} of {count}: {}",
            listed.text
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Whoever an album is shared with finds its photos at once, and so does a photo added
/// afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_album_shows_its_photos_at_once() {
    let f = fixture().await;
    let album = create_album(&f);
    let owner = token(&f, f.account);
    let named = member(&f, "member").await;
    let viewer = token(&f, named);
    let items = format!("{}/assets", album_path(&album));
    let add = |asset: Uuid| {
        let body = json!({"assets": [format!("stube:photos:asset:{asset}")]});
        let added = f.rest(&owner, "POST", &items, Some(body));
        assert!(added.status < 300, "{}", added.text);
    };
    add(passable_photo(&f).await);
    let share = json!({
        "object": global(&album), "subject": account_gid(named), "role": "viewer",
    });
    let made = f.rest(&owner, "POST", "/api/v1/shares", Some(share));
    assert_eq!(made.status, 201, "{}", made.text);

    sees_at_once(&f, &viewer, &album, 1);

    add(passable_photo(&f).await);
    sees_at_once(&f, &viewer, &album, 2);

    // Removing a contributor's share takes what they added from the others as soon.
    let friend = member(&f, "member").await;
    let shared = share_as(&f, &album, &account_gid(friend), "contributor", "add");
    let (photo, _) = seed_photo_of(&f, friend).await;
    let body = json!({ "assets": [format!("stube:photos:asset:{photo}")] });
    let added = f.rest_with_idempotency(&token(&f, friend), "POST", &items, Some(body), "theirs");
    assert_eq!(added.status, 200, "{}", added.text);
    sees_at_once(&f, &viewer, &album, 3);
    let share = format!(
        "/api/v1/shares/{}",
        shared["id"].as_str().expect("a share id")
    );
    let ended = f.rest_with_idempotency(&owner, "DELETE", &share, None, "unshare");
    assert_eq!(ended.status, 204, "{}", ended.text);
    sees_at_once(&f, &viewer, &album, 2);
    f.stop().await;
}

/// Runs the waiting album notice as if the adding had stopped 20 minutes ago.
async fn let_the_album_notice_fall_due(f: &Fixture) {
    f.admin_sql(&[
        "UPDATE m_photos.album_items SET added_at = added_at - interval '20 minutes'",
        "UPDATE core.jobs SET run_at = now(), payload = jsonb_set(payload, '{since}', \
         to_jsonb((payload->>'since')::bigint - 1200000000)) \
         WHERE kind = 'photos.album-notice'",
    ])
    .await;
}

/// The viewer of a shared album is told of the share and of new photos, and looking at the
/// album reads both.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_albums_viewer_is_told_of_new_photos() {
    let f = fixture().await;
    let album = create_album(&f);
    let owner = token(&f, f.account);
    let named = member(&f, "member").await;
    let viewer = token(&f, named);
    share_as(&f, &album, &account_gid(named), "viewer", "tell");
    let photo = passable_photo(&f).await;
    let body = json!({"assets": [format!("stube:photos:asset:{photo}")]});
    let items = format!("{}/assets", album_path(&album));
    let added = f.rest(&owner, "POST", &items, Some(body));
    assert!(added.status < 300, "{}", added.text);
    sees_at_once(&f, &viewer, &album, 1);
    let reader = f.token_for(named, "user", "core:read core:write photos:read", "/api");
    let inbox = || f.rest(&reader, "GET", "/api/v1/notifications", None).body;

    let wait_for_unread = |count: u64| {
        let start = std::time::Instant::now();
        while inbox()["unread_count"] != count {
            assert!(start.elapsed().as_secs() < 30, "{}", inbox());
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    };
    // Each notice has a job of its own; this one goes first, so the order below is certain.
    wait_for_unread(1);

    let_the_album_notice_fall_due(&f).await;
    wait_for_unread(2);
    let told = &inbox()["items"][0];
    assert_eq!(told["title"], "1 new photo", "{told}");
    assert_eq!(told["subject"]["id"], global(&album), "{told}");
    let shared = &inbox()["items"][1];
    assert_eq!(shared["title"], "An album was shared with you", "{shared}");
    let seen = json!({"through": "2999-01-01T00:00:00Z"});
    let looked = f.rest(
        &viewer,
        "POST",
        &format!("{}/seen", album_path(&album)),
        Some(seen),
    );
    assert_eq!(looked.status, 204, "{}", looked.text);
    assert_eq!(inbox()["unread_count"], 0);
    f.stop().await;
}

/// A share of `album` with `account` as `role`, made or changed by the fixture's account.
fn share_as(f: &Fixture, album: &Value, subject: &str, role: &str, key: &str) -> Value {
    let mut share = json!({ "object": global(album), "subject": subject, "role": role });
    if subject.contains(":household:") {
        share["audience"] = json!("members");
    }
    let owner = token(f, f.account);
    let made = f.rest_with_idempotency(&owner, "POST", "/api/v1/shares", Some(share), key);
    assert_eq!(made.status, 201, "{}", made.text);
    made.body
}

#[tokio::test(flavor = "multi_thread")]
async fn contributor_adds_and_takes_back() {
    let f = fixture().await;
    let album = create_album(&f);
    let path = album_path(&album);
    let assets = format!("{path}/assets");
    let owner = token(&f, f.account);
    let named = member(&f, "member").await;
    let contributor = token(&f, named);
    share_as(&f, &album, &account_gid(named), "contributor", "add");

    let listed = f.rest(
        &contributor,
        "GET",
        "/api/photos/v1/albums?filter=shared",
        None,
    );
    assert_eq!(
        listed.body["items"][0]["role"], "contributor",
        "{}",
        listed.text
    );
    let read = f.rest(&contributor, "GET", &path, None);
    assert_eq!(
        read.body["audience"],
        json!({ "everyone": false, "accounts": [account_gid(f.account)] }),
        "{}",
        read.text
    );

    // Their own photo, in their own library.
    let (photo, _) = seed_photo_of(&f, named).await;
    let body = json!({ "assets": [format!("stube:photos:asset:{photo}")] });
    let added = f.rest_with_idempotency(&contributor, "POST", &assets, Some(body.clone()), "one");
    assert_eq!(added.status, 200, "{}", added.text);
    assert_eq!(added.body["added"], body["assets"], "{}", added.text);
    sees_at_once(&f, &owner, &album, 1);
    let seen = f.rest(&owner, "GET", &assets, None);
    assert_eq!(
        seen.body["items"][0]["added_by"],
        account_gid(named),
        "{}",
        seen.text
    );

    let remove = format!("{assets}/remove");
    let removed = f.rest_with_idempotency(&contributor, "POST", &remove, Some(body.clone()), "two");
    assert_eq!(removed.status, 200, "{}", removed.text);
    assert_eq!(removed.body["removed"], body["assets"], "{}", removed.text);
    sees_at_once(&f, &owner, &album, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn role_changes_without_a_new_share() {
    let f = fixture().await;
    let album = create_album(&f);
    let path = album_path(&album);
    let owner = token(&f, f.account);
    let named = member(&f, "member").await;
    let friend = token(&f, named);
    let subject = account_gid(named);

    let first = share_as(&f, &album, &subject, "viewer", "v");
    let read = f.rest(&friend, "GET", &path, None);
    assert_eq!(
        (&read.body["role"], &read.body["audience"]),
        (&json!("viewer"), &Value::Null)
    );
    let owners = f.rest(&owner, "GET", &path, None);
    assert_eq!(
        owners.body["audience"],
        json!({ "everyone": false, "accounts": [subject] }),
        "{}",
        owners.text
    );
    let second = share_as(&f, &album, &subject, "contributor", "c");
    assert_eq!(second["id"], first["id"]);
    assert_eq!(
        f.rest(&friend, "GET", &path, None).body["role"],
        "contributor"
    );
    let third = share_as(&f, &album, &subject, "viewer", "v2");
    assert_eq!(third["id"], first["id"]);
    assert_eq!(f.rest(&friend, "GET", &path, None).body["role"], "viewer");

    // Everyone may add, and the share by name takes nothing from that.
    let household = format!("stube:core:household:{}", f.home.uuid());
    share_as(&f, &album, &household, "contributor", "all");
    let read = f.rest(&friend, "GET", &path, None);
    assert_eq!(read.body["role"], "contributor", "{}", read.text);
    assert_eq!(read.body["audience"]["everyone"], true, "{}", read.text);
    let guest = member(&f, "guest").await;
    share_as(&f, &album, &account_gid(guest), "contributor", "g");
    assert_eq!(f.rest(&token(&f, guest), "GET", &path, None).status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn contributor_cannot_rename_delete_or_share() {
    let f = fixture().await;
    let album = create_album(&f);
    let path = album_path(&album);
    let named = member(&f, "member").await;
    let contributor = token(&f, named);
    share_as(&f, &album, &account_gid(named), "contributor", "c");
    let etag = f.rest(&contributor, "GET", &path, None).body["revision"].clone();

    for edit in [
        json!({ "title": "Mine" }),
        json!({ "sort": "added_desc" }),
        json!({ "cover": null }),
    ] {
        let refused = f.rest(&contributor, "PATCH", &path, Some(edit));
        assert_eq!(refused.status, 404, "{}", refused.text);
    }
    let refused = f.rest(&contributor, "DELETE", &path, None);
    assert_eq!(refused.status, 404, "{}", refused.text);
    let other = json!({
        "object": global(&album),
        "subject": account_gid(member(&f, "member").await),
        "role": "contributor",
    });
    let refused = f.rest(&contributor, "POST", "/api/v1/shares", Some(other));
    assert_eq!(refused.status, 403, "{}", refused.text);
    let object = format!("/api/v1/shares?object={}", global(&album));
    assert_eq!(f.rest(&contributor, "GET", &object, None).status, 403);
    let after = f.rest(&contributor, "GET", &path, None);
    assert_eq!(
        (&after.body["title"], &after.body["revision"]),
        (&json!("Private"), &etag)
    );
    f.stop().await;
}

/// Before photos leave an album, the question names the album, and tells a contributor
/// that it is someone else's.
#[tokio::test(flavor = "multi_thread")]
async fn the_question_before_a_removal_names_the_album() {
    let f = fixture().await;
    let album = create_album(&f);
    let photo = format!("stube:photos:asset:{}", Uuid::now_v7());
    let contributor = member(&f, "member").await;
    share_as(&f, &album, &account_gid(contributor), "contributor", "add");
    f.approve_account(contributor).await;
    let scope = TxScope::for_job(f.home, "test.approval");
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&scope)
        .await
        .unwrap();
    sqlx::query("UPDATE core.mcp_approvals SET unattended_writes = false")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for (account, by) in [
        (f.account, ""),
        (contributor, " (added or changed by someone else)"),
    ] {
        let asked = f.mcp_call_as(
            &f.token_for(account, "agent", SCOPES, "/mcp"),
            "photos_remove_from_album",
            &json!({"id": album["id"], "assets": [photo]}),
            &json!({"elicitation": {"form": {}}}),
        );
        assert_eq!(
            asked.body["result"]["inputRequests"]["confirm"]["params"]["message"],
            format!(
                "Remove photos from an album: album{by} \"Private\" ({})\nphotos (1): {photo}",
                global(&album)
            ),
            "{}",
            asked.text
        );
    }
    f.stop().await;
}
