//! Photos search through the real server (photos-online-search group 5): a member finds the
//! photos they can access and nobody else's, with real tuples and real tokens.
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
use serde_json::json;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, CORE_ID, GlobalId, HouseholdId, Principal};
use uuid::Uuid;

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    Fixture::with_modules_and_env(
        vec![
            Box::new(stube_files::Files::default()),
            Box::new(stube_photos::Photos::default()),
        ],
        &env,
    )
    .await
}

fn engine() -> Engine {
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
    Engine::new(Arc::new(schema))
}

fn actor(account: AccountId, household: HouseholdId) -> Principal {
    let scopes: Scopes = ["core:read", "photos:read"].into_iter().collect();
    Principal::mint(PrincipalKind::User, Jti::new("seed"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

const FIELDS: [&str; 5] = ["Marienplatz", "Pixel", "Tensorcam", "Tele50", "July"];

/// A ready asset of `owner` carrying one distinct word in each indexed field, readable
/// through its Files file; no document exists until a reindex runs.
async fn seed_photo(f: &Fixture, owner: AccountId) -> (Uuid, Uuid) {
    let (id, file) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
         kind, media_type, size, file_name, folder_path, state, width, height, taken_local, \
         taken_at, taken_source, place_city, camera_make, camera_model, lens, description, \
         thumbhash) VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', \
         'image/jpeg', 4, 'IMG_4021.jpg', 'Trips', 'ready', 320, 240, '2026-07-12 10:00:00', \
         '2026-07-12 10:00:00', 'exif', 'Munich', 'Pixel', 'Tensorcam', 'Tele50', \
         'Marienplatz', decode('010203', 'hex'))",
    )
    .bind(id)
    .bind(file)
    .execute(tx.conn())
    .await
    .unwrap();
    let source = TupleKey::new(
        ObjectRef::new("photos/asset", id),
        "source",
        SubjectRef::new("files/file", file),
    );
    let viewer = TupleKey::new(
        ObjectRef::new("files/file", file),
        "viewer",
        SubjectRef::new("core/account", owner.uuid()),
    );
    let add = [TupleWrite::permanent(source), TupleWrite::permanent(viewer)];
    engine()
        .write(&mut tx, &actor(owner, f.home), &add, &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (id, file)
}

async fn promote_admin(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'admin' WHERE household_id = $1")
        .bind(f.home)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Starts the household's reindex, which pages every eligible asset into the index.
fn reindex(f: &Fixture) {
    let token = f.token("user", "core:write core:admin", "/api", f.home);
    let started = f.rest_with_idempotency(
        &token,
        "POST",
        "/api/v1/search/reindex",
        Some(json!({})),
        &format!("photos-search-{}", Uuid::now_v7()),
    );
    assert_eq!(started.status, 202, "{}", started.text);
}

fn search(f: &Fixture, token: &str, query: &str) -> Vec<String> {
    let path = format!("/api/v1/search?type=photos/asset&mode=lexical&query={query}");
    let reply = f.rest(token, "GET", &path, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let items = reply.body["items"].as_array().unwrap();
    items
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Waits until `token` finds `id` for `query`: the reindex runs in a job.
async fn wait_for_hit(f: &Fixture, token: &str, query: &str, id: Uuid) {
    let want = global(id);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    while !search(f, token, query).contains(&want) {
        assert!(tokio::time::Instant::now() < deadline, "no hit for {query}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

fn global(id: Uuid) -> String {
    GlobalId::from_parts("photos", "asset", id)
        .unwrap()
        .to_string()
}

/// Grants or revokes `account`'s direct view of the Files file behind a photo.
async fn share_file(f: &Fixture, owner: AccountId, file: Uuid, account: AccountId, on: bool) {
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    let key = TupleKey::new(
        ObjectRef::new("files/file", file),
        "viewer",
        SubjectRef::new("core/account", account.uuid()),
    );
    let (add, remove) = if on {
        (vec![TupleWrite::permanent(key)], vec![])
    } else {
        (vec![], vec![key])
    };
    let actor = actor(owner, f.home);
    engine()
        .write(&mut tx, &actor, &add, &remove)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn user_token(f: &Fixture, account: AccountId) -> String {
    f.token_for(account, "user", "core:read photos:read", "/api")
}

#[tokio::test(flavor = "multi_thread")]
async fn member_finds_own_photo_by_each_indexed_field() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);

    wait_for_hit(&f, &token, FIELDS[0], id).await;
    let missing: Vec<_> = FIELDS
        .into_iter()
        .filter(|word| !search(&f, &token, word).contains(&global(id)))
        .collect();
    assert!(missing.is_empty(), "not found by: {missing:?}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn private_photo_of_another_member_is_not_found() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, other) = (f.new_member().await, f.new_member().await);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;

    for word in FIELDS {
        assert!(
            search(&f, &user_token(&f, other), word).is_empty(),
            "{word}"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_grant_adds_and_revocation_removes_the_match() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, friend) = (f.new_member().await, f.new_member().await);
    let (id, file) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;
    assert_eq!(
        search(&f, &user_token(&f, friend), FIELDS[0]),
        Vec::<String>::new()
    );

    share_file(&f, owner, file, friend, true).await;
    assert!(search(&f, &user_token(&f, friend), FIELDS[0]).contains(&global(id)));

    share_file(&f, owner, file, friend, false).await;
    assert_eq!(
        search(&f, &user_token(&f, friend), FIELDS[0]),
        Vec::<String>::new()
    );
    f.stop().await;
}
