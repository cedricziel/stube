//! Photos search through the real server (photos-online-search group 5): a member finds the
//! photos they can access and nobody else's, with real tuples and real tokens.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/files_search.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod files_search;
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
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::{AccountId, CORE_ID, GlobalId, HouseholdId, Principal};
use uuid::Uuid;

async fn fixture() -> Fixture {
    fixture_env(&[]).await
}

async fn fixture_env(extra: &[(&str, &str)]) -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    env.extend(
        extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    );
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

const FIELDS: [&str; 6] = [
    "Marienplatz",
    "Pixel",
    "Tensorcam",
    "Tele50",
    "July",
    "Juli",
];

/// One ready, searchable asset row in the household of `tx`.
async fn insert_asset(tx: &mut HouseholdTx, id: Uuid, file: Uuid) {
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
         kind, media_type, size, file_name, folder_path, state, width, height, taken_local, \
         taken_at, taken_source, place_city, place_region, place_country, place_geoname, \
         place_version, latitude, longitude, camera_make, camera_model, lens, description, \
         thumbhash) VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', \
         'image/jpeg', 4, 'IMG_4021.jpg', 'Trips', 'ready', 320, 240, '2026-07-12 10:00:00', \
         '2026-07-12 10:00:00', 'exif', 'Munich', 'Bavaria', 'DE', 2867714, 1, 48.1374, \
         11.5755, 'Pixel', 'Tensorcam', 'Tele50', \
         'Marienplatz', decode('010203', 'hex'))",
    )
    .bind(id)
    .bind(file)
    .execute(tx.conn())
    .await
    .unwrap();
}

/// A ready asset of `owner` carrying one distinct word in each indexed field, readable
/// through its Files file; no document exists until a reindex runs.
async fn seed_photo(f: &Fixture, owner: AccountId) -> (Uuid, Uuid) {
    seed_photo_on(f, owner, Uuid::now_v7()).await
}

/// [`seed_photo`] on an existing Files file.
async fn seed_photo_on(f: &Fixture, owner: AccountId, file: Uuid) -> (Uuid, Uuid) {
    let id = Uuid::now_v7();
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    insert_asset(&mut tx, id, file).await;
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
    let started = start_reindex(f);
    assert_eq!(started.status, 202, "{}", started.text);
}

fn start_reindex(f: &Fixture) -> parity::Reply {
    let token = f.token("user", "core:write core:admin", "/api", f.home);
    f.rest_with_idempotency(
        &token,
        "POST",
        "/api/v1/search/reindex",
        Some(json!({})),
        &format!("photos-search-{}", Uuid::now_v7()),
    )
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
async fn a_march_photo_is_found_in_either_language() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    sqlx::query("UPDATE m_photos.assets SET taken_local = '2026-03-05 10:00:00' WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    reindex(&f);

    wait_for_hit(&f, &token, "March", id).await;
    for word in ["march", "März", "2026"] {
        assert!(search(&f, &token, word).contains(&global(id)), "{word}");
    }
    for word in ["July", "Juli", "April"] {
        assert!(!search(&f, &token, word).contains(&global(id)), "{word}");
    }
    f.stop().await;
}

/// The recurring `core.search-versions` job coming due, as it does within five minutes of
/// an upgrade.
async fn enqueue_versions_job(f: &Fixture) -> Uuid {
    let job = Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($2, $1, 'default', 'core.search-versions', 'core', '{}', 'pending')",
    )
    .bind(f.home)
    .bind(job)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'default')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    job
}

async fn wait_for_job(f: &Fixture, job: Uuid) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let mut tx = f.db().instance_tx().await.unwrap();
        let state: String = sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = $1")
            .bind(job)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        if state == "succeeded" {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "the job is {state}");
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// Runs the household's reindexes that nobody asked for, and the version recorded for photos.
async fn automatic_runs(f: &Fixture) -> (Vec<String>, Option<i32>) {
    let mut tx = f.db().instance_tx().await.unwrap();
    let runs = sqlx::query_scalar(
        "SELECT coalesce(kind, '*') FROM core.search_reindex_runs \
         WHERE household_id = $1 AND requested_by = '00000000-0000-0000-0000-000000000000'",
    )
    .bind(f.home)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let version = sqlx::query_scalar(
        "SELECT version FROM core.search_source_versions \
         WHERE household_id = $1 AND kind = 'photos/asset'",
    )
    .bind(f.home)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (runs, version)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_photo_document_is_found_by_the_german_month_without_anyone_acting() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    sqlx::query("UPDATE m_photos.assets SET taken_local = '2026-03-14 10:00:00' WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    reindex(&f);
    wait_for_hit(&f, &token, "März", id).await;

    // The household as it was before the upgrade: the document without the German month,
    // and no version recorded.
    let mut core = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.search_documents \
         SET body = replace(body, 'March März', 'March'), \
             tsv = core.search_tsv3('simple', title, replace(body, 'March März', 'March')) \
         WHERE kind = 'photos/asset'",
    )
    .execute(core.conn())
    .await
    .unwrap();
    sqlx::query("DELETE FROM core.search_source_versions WHERE kind = 'photos/asset'")
        .execute(core.conn())
        .await
        .unwrap();
    core.commit().await.unwrap();
    assert!(!search(&f, &token, "März").contains(&global(id)));
    // Search keeps finding it while it waits.
    assert!(search(&f, &token, "March").contains(&global(id)));

    // The job comes due; nobody starts a reindex.
    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    wait_for_hit(&f, &token, "März", id).await;
    assert!(search(&f, &token, "March").contains(&global(id)));
    assert_eq!(
        automatic_runs(&f).await,
        (vec!["photos/asset".to_owned()], Some(3))
    );

    // Coming due again, as after a restart, starts nothing.
    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    assert_eq!(
        automatic_runs(&f).await,
        (vec!["photos/asset".to_owned()], Some(3))
    );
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

/// The word every asset of the rank-201 fixture carries, so their lexical scores tie.
const TIED: &str = "Quartzfoam";

/// What the rank-201 fixture seeds: one eligible asset and 200 others the member hides.
struct Tied {
    eligible: Uuid,
    /// The Files file of the 200th, which the member reaches only by one direct share.
    shared_file: Uuid,
}

/// 201 ready assets with identical indexed text. The eligible one has the oldest
/// `updated_at`, so the order `ts_rank_cd DESC, updated_at DESC, object_id DESC` puts it
/// 201st. The member views 200 of them through their own files, the 200th through one
/// viewer tuple on a file of `other`, and hides all 200 that are not the eligible one.
async fn seed_tied(f: &Fixture, member: AccountId, other: AccountId) -> Tied {
    let ids: Vec<Uuid> = (0..201).map(|_| Uuid::now_v7()).collect();
    let files: Vec<Uuid> = (0..201).map(|_| Uuid::now_v7()).collect();
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
         kind, media_type, size, file_name, folder_path, state, width, height, taken_local, \
         taken_at, taken_source, description, thumbhash, updated_at) \
         SELECT core.current_household(), a.id, a.file, 1, 'managed', 'photo', 'image/jpeg', \
         4, 'bulk.jpg', 'Trips', 'ready', 320, 240, '2026-07-12 10:00:00', \
         '2026-07-12 10:00:00', 'exif', $3, decode('010203', 'hex'), \
         now() - CASE WHEN a.n = 1 THEN interval '1 day' ELSE interval '0 seconds' END \
         FROM unnest($1::uuid[], $2::uuid[]) WITH ORDINALITY AS a(id, file, n)",
    )
    .bind(&ids)
    .bind(&files)
    .bind(TIED)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
         SELECT core.current_household(), unnest($1::uuid[]), $2, true",
    )
    .bind(&ids[1..])
    .bind(member.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    let mut add = Vec::new();
    for (n, (id, file)) in ids.iter().zip(&files).enumerate() {
        let viewer = if n == 200 { other } else { member };
        let source = TupleKey::new(
            ObjectRef::new("photos/asset", *id),
            "source",
            SubjectRef::new("files/file", *file),
        );
        let view = TupleKey::new(
            ObjectRef::new("files/file", *file),
            "viewer",
            SubjectRef::new("core/account", viewer.uuid()),
        );
        add.extend([TupleWrite::permanent(source), TupleWrite::permanent(view)]);
    }
    let actor = actor(member, f.home);
    for chunk in add.chunks(100) {
        engine().write(&mut tx, &actor, chunk, &[]).await.unwrap();
    }
    tx.commit().await.unwrap();
    Tied {
        eligible: ids[0],
        shared_file: files[200],
    }
}

/// How many `photos/asset` objects the member's `library` listing names, as explicit items:
/// the prefilter path, never `all_objects`.
async fn listed_assets(f: &Fixture, member: AccountId) -> usize {
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    let listed = engine()
        .list_objects(
            &mut tx,
            &actor(member, f.home),
            "library",
            "photos/asset",
            None,
            stube_authz::MAX_LIST_LIMIT,
        )
        .await
        .unwrap();
    assert!(
        !listed.all_objects,
        "an explicit listing, so the prefilter path"
    );
    assert!(listed.next_cursor.is_none());
    listed.items.len()
}

/// Waits until the reindex has indexed `count` photo documents.
async fn wait_indexed(f: &Fixture, count: i64) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let mut tx = ModuleTxSource::core(f.db().clone())
            .begin(&TxScope::for_job(f.home, "search.test"))
            .await
            .unwrap();
        let indexed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.search_documents WHERE kind = 'photos/asset'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        drop(tx);
        if indexed == count {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "indexed {indexed}");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_hundred_hidden_matches_hide_an_eligible_201st_until_core_refill() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (member, other) = (f.new_member().await, f.new_member().await);
    let tied = seed_tied(&f, member, other).await;
    reindex(&f);
    wait_indexed(&f, 201).await;
    let token = user_token(&f, member);
    let eligible = vec![global(tied.eligible)];

    // Control: with the 200th out of the member's candidates the eligible asset is rank 200.
    assert_eq!(listed_assets(&f, member).await, 200);
    assert_eq!(search(&f, &token, TIED), eligible, "rank 200");

    // With all 200 others present and hidden it is rank 201: core refills past them.
    share_file(&f, other, tied.shared_file, member, true).await;
    assert_eq!(listed_assets(&f, member).await, 201);
    assert_eq!(search(&f, &token, TIED), eligible, "rank 201");
    f.stop().await;
}

/// Hides the asset from `account`'s own views, as the hider's `hidden` state does.
async fn hide(f: &Fixture, asset: Uuid, account: AccountId) {
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
         VALUES (core.current_household(), $1, $2, true)",
    )
    .bind(asset)
    .bind(account.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

const PHOTO_SEARCH: &str = "/api/v1/search?type=photos/asset&mode=lexical";

#[tokio::test(flavor = "multi_thread")]
async fn missing_core_read_is_403_forbidden_problem() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;

    let token = f.token_for(owner, "user", "photos:read", "/api");
    let denied = f.rest(
        &token,
        "GET",
        &format!("{PHOTO_SEARCH}&query=Marienplatz"),
        None,
    );
    assert_eq!(denied.status, 403, "{}", denied.text);
    assert_eq!(denied.problem(), "urn:stube:problem:forbidden");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_photos_read_scope_gets_empty_result() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;

    let token = f.token_for(owner, "user", "core:read", "/api");
    assert_eq!(search(&f, &token, FIELDS[0]), Vec::<String>::new());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_photo_is_omitted_only_for_its_hider() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, friend) = (f.new_member().await, f.new_member().await);
    let (id, file) = seed_photo(&f, owner).await;
    share_file(&f, owner, file, friend, true).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;
    wait_for_hit(&f, &user_token(&f, friend), FIELDS[0], id).await;

    hide(&f, id, owner).await;

    assert_eq!(
        search(&f, &user_token(&f, owner), FIELDS[0]),
        Vec::<String>::new()
    );
    assert_eq!(search(&f, &user_token(&f, friend), FIELDS[0]), [global(id)]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_and_coordinates_are_not_searchable() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &token, FIELDS[0], id).await;

    // The asset's folder and coordinates are stored but never indexed.
    for word in ["Trips", "48.1374", "11.5755"] {
        assert_eq!(search(&f, &token, word), Vec::<String>::new(), "{word}");
    }
    f.stop().await;
}

/// The words of the place of the seeded photo, which the asset detail shows its owner.
const PLACE_WORDS: [&str; 6] = [
    "München",
    "Munich",
    "Bayern",
    "Bavaria",
    "Deutschland",
    "Germany",
];

#[tokio::test(flavor = "multi_thread")]
async fn a_member_finds_a_photo_by_its_place_in_german_and_english() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &token, FIELDS[0], id).await;

    let missing: Vec<_> = PLACE_WORDS
        .into_iter()
        .filter(|word| !search(&f, &token, word).contains(&global(id)))
        .collect();
    assert!(missing.is_empty(), "not found by: {missing:?}");
    for word in ["Rom", "Rome", "Italien", "Italy"] {
        assert_eq!(search(&f, &token, word), Vec::<String>::new(), "{word}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_does_not_find_what_the_member_may_not_see() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, friend, sharee) = (
        f.new_member().await,
        f.new_member().await,
        f.new_member().await,
    );
    let (id, file) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), "München", id).await;
    let none = Vec::<String>::new();

    // Another member, and one who reaches the photo only through an album, find nothing.
    assert_eq!(search(&f, &user_token(&f, friend), "München"), none);
    assert!(album_only_view(&f, owner, id, sharee).await);
    assert_eq!(search(&f, &user_token(&f, sharee), "München"), none);

    // The library permission, from a Files grant and back, decides.
    share_file(&f, owner, file, friend, true).await;
    assert!(search(&f, &user_token(&f, friend), "München").contains(&global(id)));
    share_file(&f, owner, file, friend, false).await;
    assert_eq!(search(&f, &user_token(&f, friend), "München"), none);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_place_words_follow_the_parts_that_are_stored_not_what_the_data_knows() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    // Both photos store the id of Munich, as the lookup does for the place that named them.
    let (beside_a_border, _) = seed_photo(&f, owner).await;
    update_asset(
        &f,
        beside_a_border,
        "place_region = NULL, place_country = NULL",
    )
    .await;
    let (out_in_the_country, _) = seed_photo(&f, owner).await;
    update_asset(&f, out_in_the_country, "place_city = NULL").await;
    reindex(&f);
    wait_for_hit(&f, &token, "München", beside_a_border).await;
    wait_for_hit(&f, &token, "Bayern", out_in_the_country).await;

    // A city without country and region is not found by the country the data would add.
    for word in ["Bayern", "Bavaria", "Deutschland", "Germany"] {
        let found = search(&f, &token, word);
        assert!(!found.contains(&global(beside_a_border)), "{word}");
        assert!(found.contains(&global(out_in_the_country)), "{word}");
    }
    // A place without a city is not found by a town the detail does not show.
    for word in ["München", "Munich"] {
        let found = search(&f, &token, word);
        assert!(found.contains(&global(beside_a_border)), "{word}");
        assert!(!found.contains(&global(out_in_the_country)), "{word}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_filled_before_the_raise_is_found_by_its_place_after_it() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    // The photo already holds its place at the current version, as filled by the update before.
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &token, "München", id).await;

    // The household as it was before: the document without place words, and no version.
    let mut core = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.search_documents \
         SET body = replace(body, 'Munich München Bavaria Bayern Germany Deutschland', ''), \
             tsv = core.search_tsv3('simple', title, \
                   replace(body, 'Munich München Bavaria Bayern Germany Deutschland', '')) \
         WHERE kind = 'photos/asset'",
    )
    .execute(core.conn())
    .await
    .unwrap();
    sqlx::query("DELETE FROM core.search_source_versions WHERE kind = 'photos/asset'")
        .execute(core.conn())
        .await
        .unwrap();
    core.commit().await.unwrap();
    assert_eq!(search(&f, &token, "München"), Vec::<String>::new());
    assert!(search(&f, &token, FIELDS[0]).contains(&global(id)));

    // The job comes due; the photo is not filled again, and nobody starts a reindex.
    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    wait_for_hit(&f, &token, "München", id).await;
    assert!(search(&f, &token, "Deutschland").contains(&global(id)));
    f.stop().await;
}

async fn enqueue_photos_job(f: &Fixture, kind: &str) -> Uuid {
    let job = Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($2, $1, 'photos', $3, 'photos', '{}', 'pending')",
    )
    .bind(f.home)
    .bind(job)
    .bind(kind)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'photos')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    job
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_filled_after_the_raise_is_found_by_its_place_without_anyone_acting() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    // A photo with coordinates whose place is not found yet, as after an upgrade.
    update_asset(
        &f,
        id,
        "place_city = NULL, place_region = NULL, place_country = NULL, \
         place_geoname = NULL, place_version = 0",
    )
    .await;
    reindex(&f);
    wait_for_hit(&f, &token, FIELDS[0], id).await;
    assert_eq!(search(&f, &token, "München"), Vec::<String>::new());

    // The backfill comes due; nobody starts a reindex.
    wait_for_job(&f, enqueue_photos_job(&f, "photos.geocode-backfill").await).await;
    wait_for_hit(&f, &token, "München", id).await;
    for word in PLACE_WORDS {
        assert!(search(&f, &token, word).contains(&global(id)), "{word}");
    }
    f.stop().await;
}

/// The ids a lexical search returns and the whole response text, to look for leaked words.
fn search_text(f: &Fixture, token: &str, query: &str) -> (Vec<String>, String) {
    let path = format!("/api/v1/search?type=photos/asset&mode=lexical&query={query}");
    let reply = f.rest(token, "GET", &path, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let ids = reply.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    (ids, reply.text)
}

/// A person's name kept only in the excluded folder path of the member's own photo finds
/// nothing and appears in no response; the same surname in an indexed field is found (the
/// control is another member's photo, so it cannot blur the negative).
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_name_in_the_folder_path_is_not_searchable_or_disclosed() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, other) = (f.new_member().await, f.new_member().await);
    let (id, _) = seed_photo(&f, owner).await;
    update_asset(&f, id, "folder_path = 'Trips/Elinor Fairbrook'").await;
    let (control, _) = seed_photo(&f, other).await;
    update_asset(&f, control, "description = 'Fairbrook picnic'").await;
    reindex(&f);
    let (token, other_token) = (user_token(&f, owner), user_token(&f, other));
    wait_for_hit(&f, &token, FIELDS[0], id).await;
    wait_for_hit(&f, &other_token, "Fairbrook", control).await;

    for query in ["Fairbrook", "Elinor", "Elinor%20Fairbrook", "Trips"] {
        let (ids, text) = search_text(&f, &token, query);
        assert_eq!(ids, Vec::<String>::new(), "{query}");
        for name in ["Elinor", "Fairbrook"] {
            assert!(!text.contains(name), "{query}: {name} in {text}");
        }
    }
    let (ids, text) = search_text(&f, &token, FIELDS[0]);
    assert_eq!(ids, [global(id)]);
    for name in ["Elinor", "Fairbrook"] {
        assert!(!text.contains(name), "{name} in {text}");
    }

    let (ids, text) = search_text(&f, &other_token, "Fairbrook");
    assert_eq!(ids, [global(control)]);
    assert!(text.contains("Fairbrook"), "{text}");
    f.stop().await;
}

/// Gives `sharee` the album-only path to an asset: the asset sits in an album that has `sharee`
/// as a viewer. Returns whether the engine grants `sharee` `view` on the asset through it.
async fn album_only_view(f: &Fixture, owner: AccountId, asset: Uuid, sharee: AccountId) -> bool {
    let album = Uuid::now_v7();
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    let tuples = [
        TupleKey::new(
            ObjectRef::new("photos/asset", asset),
            "in_album",
            SubjectRef::new("photos/album", album),
        ),
        TupleKey::new(
            ObjectRef::new("photos/album", album),
            "viewer",
            SubjectRef::new("core/account", sharee.uuid()),
        ),
    ];
    let add: Vec<_> = tuples.into_iter().map(TupleWrite::permanent).collect();
    engine()
        .write(&mut tx, &actor(owner, f.home), &add, &[])
        .await
        .unwrap();
    let object = ObjectRef::new("photos/asset", asset);
    let viewed = engine()
        .check(&mut tx, &actor(sharee, f.home), "view", &object)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    viewed
}

#[tokio::test(flavor = "multi_thread")]
async fn album_only_sharee_gets_empty_result() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, sharee) = (f.new_member().await, f.new_member().await);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;

    // The album path opens the asset itself, yet `library` (`source->view`) does not follow it.
    assert!(album_only_view(&f, owner, id, sharee).await);
    for word in FIELDS {
        let found = search(&f, &user_token(&f, sharee), word);
        assert_eq!(found, Vec::<String>::new(), "{word}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tampered_cursor_is_400_invalid_cursor_problem() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, friend) = (f.new_member().await, f.new_member().await);
    let (first, file) = seed_photo(&f, owner).await;
    let (second, second_file) = seed_photo(&f, owner).await;
    for file in [file, second_file] {
        share_file(&f, owner, file, friend, true).await;
    }
    reindex(&f);
    let token = user_token(&f, owner);
    wait_for_hit(&f, &token, FIELDS[0], first).await;
    wait_for_hit(&f, &token, FIELDS[0], second).await;

    let page = |token: &str, query: &str, cursor: Option<&str>| {
        let cursor = cursor.map(|c| format!("&cursor={c}")).unwrap_or_default();
        let path = format!("{PHOTO_SEARCH}&query={query}&limit=1{cursor}");
        f.rest(token, "GET", &path, None)
    };
    let head = page(&token, FIELDS[0], None);
    assert_eq!(head.status, 200, "{}", head.text);
    let cursor = head.body["next_cursor"].as_str().unwrap().to_owned();
    assert_eq!(
        page(&token, FIELDS[0], Some(&cursor)).status,
        200,
        "control"
    );

    let mut flipped = cursor.clone();
    let last = flipped.pop().unwrap();
    flipped.push(if last == 'A' { 'B' } else { 'A' });
    let foreign = user_token(&f, friend);
    for (label, who, query, cursor) in [
        ("flipped", &token, FIELDS[0], flipped.as_str()),
        ("other caller", &foreign, FIELDS[0], cursor.as_str()),
        ("other query", &token, FIELDS[1], cursor.as_str()),
    ] {
        let reply = page(who, query, Some(cursor));
        assert_eq!(reply.status, 400, "{label}: {}", reply.text);
        let want = "urn:stube:problem:search:invalid-cursor";
        assert_eq!(reply.problem(), want, "{label}");
    }
    f.stop().await;
}

/// Changes one asset row behind the index's back, so its document goes stale.
async fn update_asset(f: &Fixture, id: Uuid, set: &str) {
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    let sql = format!("UPDATE m_photos.assets SET {set} WHERE id = $1");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A document of `owner`'s household for an asset that exists only in the other household.
async fn plant_foreign(f: &Fixture, owner: AccountId) -> Uuid {
    let (id, file) = (Uuid::now_v7(), Uuid::now_v7());
    let mut foreign = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.other, "photos.search-test"))
        .await
        .unwrap();
    insert_asset(&mut foreign, id, file).await;
    foreign.commit().await.unwrap();
    let mut core = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.search_documents (household_id, object_id, kind, revision, title, \
         body, lang, facets, created_at, updated_at, generation, tsv, fold) \
         VALUES ($1, $2, 'photos/asset', 1, 'Marienplatz', 'Marienplatz', 'simple', '{}'::jsonb, \
         now(), now(), 1, core.search_tsv3('simple', 'Marienplatz', 'Marienplatz'), $3)",
    )
    .bind(f.home)
    .bind(id)
    .bind(stube_search::INDEX_FOLD)
    .execute(core.conn())
    .await
    .unwrap();
    core.commit().await.unwrap();
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    let key =
        |object, relation, subject| TupleWrite::permanent(TupleKey::new(object, relation, subject));
    let add = [
        key(
            ObjectRef::new("photos/asset", id),
            "source",
            SubjectRef::new("files/file", file),
        ),
        key(
            ObjectRef::new("files/file", file),
            "viewer",
            SubjectRef::new("core/account", owner.uuid()),
        ),
    ];
    let actor = actor(owner, f.home);
    engine().write(&mut tx, &actor, &add, &[]).await.unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test(flavor = "multi_thread")]
async fn ineligible_and_other_household_photos_never_match_with_stale_documents() {
    let f = fixture_env(&[
        // Off, the hourly sweep would let the pair planted below go.
        ("STUBE_MODULES__PHOTOS__LIVE_PHOTOS_PAIRING", "true"),
    ])
    .await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(seed_photo(&f, owner).await.0);
    }
    let [eligible, trashed, pending, failed, clip] = ids[..] else {
        unreachable!()
    };
    reindex(&f);
    wait_indexed(&f, 5).await;
    let foreign = plant_foreign(&f, owner).await;
    let sorted = |ids: &[Uuid]| {
        let mut ids: Vec<_> = ids.iter().copied().map(global).collect();
        ids.sort();
        ids
    };
    let found = || {
        let mut found = search(&f, &token, FIELDS[0]);
        found.sort();
        found
    };
    assert_eq!(found(), sorted(&ids), "control: all five are served");

    // The rows change without an event: every document is stale from here on.
    update_asset(&f, trashed, "trashed_at = now()").await;
    update_asset(&f, pending, "state = 'pending'").await;
    update_asset(&f, failed, "state = 'failed'").await;
    let paired =
        format!("kind = 'video', media_type = 'video/quicktime', motion_of = '{eligible}'");
    update_asset(&f, clip, &paired).await;

    assert_eq!(found(), sorted(&[eligible]));
    assert!(!found().contains(&global(foreign)));
    f.stop().await;
}

/// The `<module>/<type>` kinds the discovery document offers for search.
fn discovered_sources(f: &Fixture) -> Vec<String> {
    let reply = f.rest("invalid", "GET", "/.well-known/stube", None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["search"]["source_types"]
        .as_array()
        .map(|kinds| {
            kinds
                .iter()
                .map(|k| k.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn discovery_lists_photos_asset_only_with_the_source_registered() {
    let both = fixture().await;
    assert!(discovered_sources(&both).contains(&"photos/asset".to_owned()));
    both.stop().await;

    let files_only = Fixture::with_modules(vec![Box::new(stube_files::Files::default())]).await;
    assert!(!discovered_sources(&files_only).contains(&"photos/asset".to_owned()));
    files_only.stop().await;

    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "false".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let off = Fixture::with_modules_and_env(
        vec![
            Box::new(stube_files::Files::default()),
            Box::new(stube_photos::Photos::default()),
        ],
        &env,
    )
    .await;
    assert!(!discovered_sources(&off).contains(&"photos/asset".to_owned()));
    off.stop().await;
}

/// The household administrator's choice for the Photos module.
fn set_photos_enabled(f: &Fixture, enabled: bool) {
    let admin = f.token("user", "core:read core:write", "/api", f.home);
    let reply = f.rest_with_idempotency(
        &admin,
        "PUT",
        "/api/v1/household/modules/photos",
        Some(json!({ "enabled": enabled })),
        &format!("photos-module-{}", Uuid::now_v7()),
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_photos_module_gets_empty_result() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &token, FIELDS[0], id).await;

    set_photos_enabled(&f, false);
    assert_eq!(search(&f, &token, FIELDS[0]), Vec::<String>::new());

    set_photos_enabled(&f, true);
    assert_eq!(search(&f, &token, FIELDS[0]), [global(id)]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_and_core_search_tool_return_the_same_asset_ids() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, other) = (f.new_member().await, f.new_member().await);
    let (first, _) = seed_photo(&f, owner).await;
    let (second, _) = seed_photo(&f, owner).await;
    let (hidden, _) = seed_photo(&f, owner).await;
    let (strangers, _) = seed_photo(&f, other).await;
    hide(&f, hidden, owner).await;
    reindex(&f);
    wait_indexed(&f, 4).await;
    f.approve_account(owner).await;
    let rest = user_token(&f, owner);
    let agent = f.token_for(owner, "agent", "core:read photos:read", "/mcp");

    let mut want = vec![global(first), global(second)];
    want.sort();
    let mut by_rest = search(&f, &rest, FIELDS[0]);
    by_rest.sort();
    let args = json!({ "query": FIELDS[0], "type": ["photos/asset"], "mode": "lexical" });
    let reply = f.mcp_call(&agent, "core_search", &args);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let mut by_tool: Vec<String> = reply.structured()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    by_tool.sort();

    assert_eq!(by_rest, want);
    assert_eq!(by_tool, want);
    assert!(!by_tool.contains(&global(hidden)) && !by_tool.contains(&global(strangers)));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_word_of_the_file_name_finds_the_photo_and_the_folder_does_not() {
    let f = fixture().await;
    promote_admin(&f).await;
    let (owner, stranger) = (f.new_member().await, f.new_member().await);
    let (id, _) = seed_photo(&f, owner).await;
    reindex(&f);
    wait_for_hit(&f, &user_token(&f, owner), FIELDS[0], id).await;

    // The file is `IMG_4021.jpg` in the folder `Trips`: the name's words find it, the folder's do not.
    let (owner, stranger) = (user_token(&f, owner), user_token(&f, stranger));
    for word in ["IMG_4021", "4021", "img", "IMG_4021.jpg"] {
        assert_eq!(search(&f, &owner, word), [global(id)], "{word}");
        assert_eq!(search(&f, &stranger, word), Vec::<String>::new(), "{word}");
    }
    assert_eq!(search(&f, &owner, "Trips"), Vec::<String>::new());
    f.stop().await;
}

/// A Markdown file in the first space of `token`'s household, as the Files API creates it.
fn create_file(f: &Fixture, token: &str, name: &str, body: &str) -> Uuid {
    let spaces = f.rest(token, "GET", "/api/files/v1/spaces", None);
    assert_eq!(spaces.status, 200, "{}", spaces.text);
    let root = spaces.body["items"][0]["root"].as_str().unwrap();
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", body.len().to_string()),
        ("Content-Type", "text/markdown".to_owned()),
    ];
    let upload = f.rest_with_headers(token, "POST", "/api/v1/uploads", &headers, Some(body));
    assert_eq!(upload.status, 201, "{}", upload.text);
    let file = f.rest_with_idempotency(
        token,
        "POST",
        "/api/files/v1/files",
        Some(json!({"parent": root, "name": name, "blob": upload.body["blake3"]})),
        &format!("photos-search-{name}"),
    );
    assert_eq!(file.status, 201, "{}", file.text);
    Uuid::parse_str(
        file.body["id"]
            .as_str()
            .unwrap()
            .rsplit(':')
            .next()
            .unwrap(),
    )
    .unwrap()
}

/// Store the existing JPEG fixture as the ready asset's preview without running a decoder.
async fn seed_preview(f: &Fixture, owner: &str, photo: Uuid) {
    let jpeg = include_bytes!("../../stube-photos/testdata/derive-worker.jpg");
    let headers = [
        ("Authorization".into(), format!("Bearer {owner}")),
        ("Content-Type".into(), "image/jpeg".into()),
        ("Content-Length".into(), jpeg.len().to_string()),
        ("Upload-Length".into(), jpeg.len().to_string()),
        ("Upload-Complete".into(), "?1".into()),
    ];
    let upload = parity::request_bytes(&f.addr, "POST", "/api/v1/uploads", &headers, jpeg);
    assert_eq!(upload.status, 201, "{}", upload.text);
    let hash = upload.body["blake3"].as_str().unwrap();
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.blob_refs (household_id, hash, owner_module, owner_type, owner_id, account_id) \
         VALUES ($1, decode($2, 'hex'), 'photos', 'asset', $3, $4)",
    )
    .bind(f.home)
    .bind(hash)
    .bind(photo)
    .bind(f.account.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, blob_hash, width, height, bytes) \
         VALUES ($1, $2, 'preview', 'jpeg', $3, 32, 24, $4)",
    )
    .bind(f.home)
    .bind(photo)
    .bind(hash)
    .bind(i64::try_from(jpeg.len()).unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn trip_search(f: &Fixture, member: &Caller) -> serde_json::Value {
    let mut rest = f.rest(
        &member.rest,
        "GET",
        "/api/v1/search?query=Marienplatz&facets=kind",
        None,
    );
    assert_eq!(rest.status, 200, "{}", rest.text);
    let tool = f.mcp_call(
        &member.agent,
        "core_search",
        &json!({"query": "Marienplatz", "facets": ["kind"]}),
    );
    assert_eq!(tool.status, 200, "{}", tool.text);
    let mut mcp = tool.structured().clone();
    // The transports round f32 scores differently.
    for page in [&mut rest.body, &mut mcp] {
        for item in page["items"].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("score");
        }
    }
    assert_eq!(mcp, rest.body);
    assert_eq!(rest.body["facets_exact"], true);
    assert!(rest.body["next_cursor"].is_null());
    rest.body
}

fn assert_revoked(f: &Fixture, member: &Caller, path: &str) {
    let reply = f.rest(&member.rest, "GET", path, None);
    assert_eq!(reply.status, 404, "{path}: {}", reply.text);
    assert_eq!(reply.problem(), "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn trip_search_opens_both_results_and_rechecks_each_share() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = admin_token(&f);
    let friend = f.new_member().await;
    f.approve_account(friend).await;
    let scopes = "core:read files:read photos:read";
    let member = Caller {
        rest: f.token_for(friend, "user", scopes, "/api"),
        agent: f.token_for(friend, "agent", scopes, "/mcp"),
    };
    let itinerary = "Marienplatz at noon by the Glockenspiel";
    let document = create_file(&f, &owner, "itinerary.md", itinerary);
    let (photo, source) = seed_photo(&f, f.account).await;
    seed_preview(&f, &owner, photo).await;
    for file in [document, source] {
        share_file(&f, f.account, file, friend, true).await;
    }
    wait_for_reindex(&f, start_reindex(&f)).await;

    let page = trip_search(&f, &member);
    let file_id = format!("stube:files:file:{document}");
    let photo_id = global(photo);
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{page}");
    for (id, route) in [(&file_id, "files/file"), (&photo_id, "photos/asset")] {
        let item = items.iter().find(|item| item["id"] == *id).unwrap();
        assert_eq!(item["deep_link"], format!("/{route}/{id}"));
        if id == &file_id {
            assert!(item["snippet"].as_str().unwrap().contains("Glockenspiel"));
        }
    }
    assert_eq!(
        page["facets"],
        json!([{"key":"kind","values":[{"value":"file","count":1}]}])
    );
    let content = format!("/api/files/v1/files/{document}/content");
    let asset = format!("/api/photos/v1/assets/{photo}");
    let preview = format!("{asset}/thumbnail/preview");
    let read = |path| f.rest(&member.rest, "GET", path, None);
    assert_eq!(read(&content).text, itinerary);
    assert_eq!(read(&asset).body["id"], photo_id);
    let image = read(&preview);
    assert_eq!(image.status, 200, "{}", image.text);
    assert_eq!(image.headers["content-type"], "image/jpeg");

    share_file(&f, f.account, document, friend, false).await;
    let page = trip_search(&f, &member);
    assert_eq!(ids(&page), [photo_id]);
    assert_eq!(page["facets"], json!([{"key":"kind","values":[]}]));
    for secret in ["itinerary", "Glockenspiel", &file_id] {
        assert!(!page.to_string().contains(secret), "{page}");
    }
    assert_revoked(&f, &member, &content);
    assert_eq!(read(&preview).status, 200);

    share_file(&f, f.account, source, friend, false).await;
    let page = trip_search(&f, &member);
    assert_eq!(page["items"], json!([]));
    assert_eq!(page["facets"], json!([{"key":"kind","values":[]}]));
    assert_revoked(&f, &member, &asset);
    assert_revoked(&f, &member, &preview);
    f.stop().await;
}

/// A photo whose source is a Files file with a real share link, redeemed.
struct Linked {
    file: Uuid,
    photo: Uuid,
    link: GlobalId,
    redeemed: String,
    owner_token: String,
}

async fn linked_photo(f: &Fixture) -> Linked {
    promote_admin(f).await;
    let files = f.token(
        "user",
        "core:read core:write files:read files:write",
        "/api",
        f.home,
    );
    let file = create_file(f, &files, "IMG_4021.md", "hello");
    let (photo, _) = seed_photo_on(f, f.account, file).await;
    reindex(f);
    let owner_token = user_token(f, f.account);
    wait_for_hit(f, &owner_token, FIELDS[0], photo).await;

    let object = GlobalId::from_parts("files", "file", file)
        .unwrap()
        .to_string();
    let created = f.rest_with_idempotency(
        &files,
        "POST",
        "/api/v1/share-links",
        Some(json!({ "object": object, "role": "viewer" })),
        &format!("photos-link-{}", Uuid::now_v7()),
    );
    assert_eq!(created.status, 201, "{}", created.text);
    let link = created.body["id"].as_str().unwrap().parse().unwrap();
    let redeem = f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": created.body["token"]})),
    );
    assert_eq!(redeem.status, 200, "{}", redeem.text);
    let redeemed = redeem.body["access_token"].as_str().unwrap().to_owned();
    Linked {
        file,
        photo,
        link,
        redeemed,
        owner_token,
    }
}

/// The photo's words, ids and file name that no refusal may carry.
fn assert_refused_without_leak(f: &Fixture, token: &str, linked: &Linked, label: &str) {
    let reply = f.rest(
        token,
        "GET",
        &format!("{PHOTO_SEARCH}&query=Marienplatz"),
        None,
    );
    assert_eq!(reply.status, 403, "{label}: {}", reply.text);
    assert_eq!(reply.problem(), "urn:stube:problem:forbidden", "{label}");
    for secret in [
        &linked.photo.to_string(),
        "Marienplatz",
        "IMG_4021",
        "photos/asset",
    ] {
        assert!(!reply.text.contains(secret), "{label} leaks {secret}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn redeemed_files_source_link_token_gets_403_forbidden_problem() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    assert_refused_without_leak(&f, &linked.redeemed, &linked, "redeemed");
    assert!(search(&f, &linked.owner_token, FIELDS[0]).contains(&global(linked.photo)));
    f.stop().await;
}

/// A link token's `scope` claim is not trusted: the principal's scopes come from the persisted
/// link (`<module>:read` of its object, `stube-authz/src/links.rs:918`, minted at
/// `stube-identity/src/tokens/verify.rs:273`), so claiming `core:read photos:read` changes
/// nothing and the token is refused like the real one. The summary provider's own omission of link
/// principals is pinned at unit level by `summaries::tests::link_principal_gets_no_summary`.
#[tokio::test(flavor = "multi_thread")]
async fn files_source_link_token_with_forged_claims_is_refused_forbidden() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    let forged = f.link_token_with_scope(&linked.link, "core:read photos:read");
    assert_refused_without_leak(&f, &forged, &linked, "forged");
    assert!(search(&f, &linked.owner_token, FIELDS[0]).contains(&global(linked.photo)));
    f.stop().await;
}

const RARE: &str = "Zyxquartz";

/// One caller as REST (`/api`) and as MCP (`/mcp`).
struct Caller {
    rest: String,
    agent: String,
}

fn caller(f: &Fixture, account: AccountId) -> Caller {
    Caller {
        rest: user_token(f, account),
        agent: f.token_for(account, "agent", "core:read photos:read", "/mcp"),
    }
}

/// `hider` and `friend` both view a visible photo and a photo whose description is [`RARE`],
/// which only `hider` hides. Both are indexed.
struct Hidden {
    hider_account: AccountId,
    hider: Caller,
    friend: Caller,
    visible: Uuid,
    rare: Uuid,
}

async fn hidden_scenario(f: &Fixture) -> Hidden {
    promote_admin(f).await;
    let (hider, friend) = (f.new_member().await, f.new_member().await);
    let (visible, visible_file) = seed_photo(f, hider).await;
    let (rare, rare_file) = seed_photo(f, hider).await;
    update_asset(f, rare, &format!("description = '{RARE}'")).await;
    for file in [visible_file, rare_file] {
        share_file(f, hider, file, friend, true).await;
    }
    hide(f, rare, hider).await;
    for account in [hider, friend] {
        f.approve_account(account).await;
    }
    reindex(f);
    wait_indexed(f, 2).await;
    Hidden {
        hider_account: hider,
        hider: caller(f, hider),
        friend: caller(f, friend),
        visible,
        rare,
    }
}

/// The answers of REST and `core_search` to one lexical query (browse without one) with
/// `facets=kind,year`, as JSON.
fn ask(f: &Fixture, who: &Caller, query: Option<&str>) -> [serde_json::Value; 2] {
    let text = query.map(|q| format!("&query={q}")).unwrap_or_default();
    let rest = f.rest(
        &who.rest,
        "GET",
        &format!("{PHOTO_SEARCH}{text}&facets=kind,year"),
        None,
    );
    assert_eq!(rest.status, 200, "{}", rest.text);
    let mut args =
        json!({ "type": ["photos/asset"], "mode": "lexical", "facets": ["kind", "year"] });
    if let Some(q) = query {
        args["query"] = json!(q);
    }
    let tool = f.mcp_call(&who.agent, "core_search", &args);
    assert_eq!(tool.status, 200, "{}", tool.text);
    [rest.body, tool.structured().clone()]
}

fn ids(page: &serde_json::Value) -> Vec<String> {
    let items = page["items"].as_array().unwrap();
    items
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

/// The page names nothing, discloses no facet value and keeps no cursor.
fn assert_nothing_disclosed(page: &serde_json::Value, label: &str) {
    assert_eq!(ids(page), Vec::<String>::new(), "{label}");
    assert!(page["next_cursor"].is_null(), "{label}");
    assert!(!page.to_string().contains(RARE), "{label}");
    for facet in page["facets"].as_array().unwrap() {
        assert_eq!(facet["values"], json!([]), "{label}: {facet}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rare_term_matching_only_the_hidden_photo_returns_no_items_snippet_cursor_or_facet_values()
{
    let f = fixture().await;
    let s = hidden_scenario(&f).await;

    for (label, page) in ["rest", "core_search"]
        .into_iter()
        .zip(ask(&f, &s.hider, Some(RARE)))
    {
        assert_nothing_disclosed(&page, label);
        assert_eq!(page["facets_exact"], true, "{label}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_authorized_account_still_finds_the_hidden_photo() {
    let f = fixture().await;
    let s = hidden_scenario(&f).await;

    for page in ask(&f, &s.friend, Some(RARE)) {
        assert_eq!(ids(&page), [global(s.rare)]);
        assert!(page["items"][0]["snippet"].as_str().unwrap().contains(RARE));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn query_less_browse_with_explicit_facets_returns_no_facet_values() {
    let f = fixture().await;
    let s = hidden_scenario(&f).await;

    for (who, want) in [
        (&s.hider, vec![s.visible]),
        (&s.friend, vec![s.visible, s.rare]),
    ] {
        for page in ask(&f, who, None) {
            let mut got = ids(&page);
            got.sort();
            let mut want: Vec<_> = want.iter().copied().map(global).collect();
            want.sort();
            assert_eq!(got, want);
            for facet in page["facets"].as_array().unwrap() {
                assert_eq!(facet["values"], json!([]), "{facet}");
            }
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn facet_and_hidden_term_privacy_hold_on_the_prefilter_and_post_filter_paths() {
    // The hider views two photos: within the default limit the prefilter path answers
    // (`facets_exact`), below it the post-filter path does (`facets_exact` false).
    for (limit, exact) in [("20000", true), ("1", false)] {
        let f = fixture_env(&[("STUBE_SEARCH__PREFILTER_LIMIT", limit)]).await;
        let s = hidden_scenario(&f).await;

        for page in ask(&f, &s.hider, Some(RARE)) {
            assert_nothing_disclosed(&page, limit);
            assert_eq!(page["facets_exact"], exact, "{limit}");
        }
        for page in ask(&f, &s.hider, Some(FIELDS[0])) {
            assert_eq!(ids(&page), [global(s.visible)], "{limit}");
            assert_eq!(page["facets_exact"], exact, "{limit}");
        }
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn facets_disclose_no_hidden_stale_or_ineligible_count_over_rest_and_core_search() {
    let f = fixture().await;
    let s = hidden_scenario(&f).await;
    let (pending, _) = seed_photo(&f, s.hider_account).await;
    let (trashed, _) = seed_photo(&f, s.hider_account).await;
    reindex(&f);
    wait_indexed(&f, 4).await;
    update_asset(&f, pending, "state = 'pending'").await;
    update_asset(&f, trashed, "trashed_at = now()").await;

    // Hidden (the rare one), pending and trashed photos are all indexed; none is counted.
    for query in [Some(FIELDS[0]), None] {
        for page in ask(&f, &s.hider, query) {
            assert_eq!(ids(&page), [global(s.visible)], "{query:?}");
            assert_eq!(page["facets_exact"], true, "{query:?}");
            for facet in page["facets"].as_array().unwrap() {
                assert_eq!(facet["values"], json!([]), "{query:?}: {facet}");
            }
        }
    }
    f.stop().await;
}

fn admin_token(f: &Fixture) -> String {
    let scopes = "core:read core:write core:admin files:read files:write photos:read";
    f.token("user", scopes, "/api", f.home)
}

fn resolve_args(linked: &Linked) -> serde_json::Value {
    let file = GlobalId::from_parts("files", "file", linked.file).unwrap();
    json!({ "ids": [global(linked.photo), file.to_string()] })
}

/// The title anyone but a link gets: the capture time, never the file name.
const PHOTO_TITLE: &str = "2026-07-12_100000.jpg";

/// The resolved photo of [`resolve_args`], which carries the title, the type and where to
/// open it, and nothing of the photo's place, camera or file name.
fn assert_photo_resolved(body: &serde_json::Value, linked: &Linked) {
    assert_eq!(body["not_found"], json!([]), "{body}");
    let items = body["items"].as_array().unwrap();
    let photo = items
        .iter()
        .find(|item| item["type"] == "photos/asset")
        .unwrap();
    let mut keys: Vec<_> = photo.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "deep_link",
            "icon",
            "id",
            "mime",
            "title",
            "type",
            "updated_at"
        ],
        "{photo}"
    );
    assert_eq!(photo["id"], global(linked.photo), "{photo}");
    assert_eq!(photo["title"], PHOTO_TITLE, "{photo}");
    let text = photo.to_string();
    for secret in ["IMG_4021", "Marienplatz", "Munich", "Tensorcam", "Trips"] {
        assert!(!text.contains(secret), "{photo} tells {secret}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn objects_resolve_names_a_viewable_photo_by_its_capture_time() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    let path = "/api/v1/objects/resolve";
    let reply = f.rest(&admin_token(&f), "POST", path, Some(resolve_args(&linked)));
    assert_eq!(reply.status, 200, "{}", reply.text);
    assert_photo_resolved(&reply.body, &linked);
    // Search still finds it once, with its own title.
    let found = search(&f, &linked.owner_token, FIELDS[0]);
    assert_eq!(found, [global(linked.photo)]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_resolve_tool_names_a_viewable_photo() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    let agent = f.token("agent", "core:read photos:read files:read", "/mcp", f.home);
    let reply = f.mcp_call(&agent, "core_resolve", &resolve_args(&linked));
    assert_eq!(reply.status, 200, "{}", reply.text);
    assert_photo_resolved(reply.structured(), &linked);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_the_caller_may_not_view_does_not_resolve() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;
    let foreign = plant_foreign(&f, f.account).await;
    let stranger = user_token(&f, f.new_member().await);

    let ids = json!({ "ids": [global(linked.photo), global(foreign), global(Uuid::now_v7())] });
    let reply = f.rest(
        &stranger,
        "POST",
        "/api/v1/objects/resolve",
        Some(ids.clone()),
    );

    assert_eq!(reply.status, 200, "{}", reply.text);
    assert_eq!(reply.body["items"], json!([]), "{}", reply.text);
    assert_eq!(reply.body["not_found"], ids["ids"], "{}", reply.text);
    f.stop().await;
}

/// Hiding is per account and keeps `view`: the hider still finds their link and its photo.
#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_photo_still_resolves_and_keeps_its_link_listed() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;
    let owner = admin_token(&f);
    create_asset_link(&f, linked.photo, "hidden");
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.search-test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
         VALUES (core.current_household(), $1, $2, true)",
    )
    .bind(linked.photo)
    .bind(f.account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let path = "/api/v1/objects/resolve";
    let reply = f.rest(&owner, "POST", path, Some(resolve_args(&linked)));
    assert_photo_resolved(&reply.body, &linked);
    assert_eq!(my_link_to(&f, linked.photo)["object"]["title"], PHOTO_TITLE);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_share_of_a_photo_is_refused() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;
    let friend = format!("stube:core:account:{}", f.new_member().await.uuid());
    let create = |object: String, key: &str| {
        let body = json!({ "object": object, "subject": friend, "role": "viewer" });
        f.rest_with_idempotency(&admin_token(&f), "POST", "/api/v1/shares", Some(body), key)
    };

    let file = GlobalId::from_parts("files", "file", linked.file).unwrap();
    assert_eq!(
        create(file.to_string(), "file").status,
        201,
        "control: the Files file"
    );
    let asset = create(global(linked.photo), "asset");
    assert_eq!(asset.status, 400, "{}", asset.text);
    assert_eq!(asset.problem(), "urn:stube:problem:validation");
    assert_eq!(
        asset.body["errors"][0]["pointer"], "/role",
        "{}",
        asset.text
    );
    f.stop().await;
}

/// A link to `photo`, made by the household's admin, who holds its file.
fn create_asset_link(f: &Fixture, photo: Uuid, key: &str) -> serde_json::Value {
    let body = json!({ "object": global(photo), "role": "viewer" });
    let path = "/api/v1/share-links";
    let reply = f.rest_with_idempotency(&admin_token(f), "POST", path, Some(body), key);
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

/// The maker's own listing of the link to `photo`.
fn my_link_to(f: &Fixture, photo: Uuid) -> serde_json::Value {
    let reply = f.rest(
        &admin_token(f),
        "GET",
        "/api/v1/share-links?mine=true",
        None,
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|link| link["object"]["id"] == global(photo))
        .unwrap()
        .clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_link_opens_that_photo_and_nothing_more() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;
    let created = create_asset_link(&f, linked.photo, "open");
    assert_eq!(created["object"]["title"], PHOTO_TITLE, "{created}");
    let redeem = f.rest_anonymous(
        "POST",
        "/api/v1/share-links/redeem",
        Some(json!({"token": created["token"]})),
    );
    assert_eq!(redeem.status, 200, "{}", redeem.text);
    let visitor = redeem.body["access_token"].as_str().unwrap().to_owned();
    let asset = format!("/api/photos/v1/assets/{}", linked.photo);

    let read = f.rest(&visitor, "GET", &asset, None);
    assert_eq!(read.status, 200, "{}", read.text);
    let mut keys: Vec<_> = read.body.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["height", "id", "kind", "state", "width"]);
    let original = f.rest(&visitor, "GET", &format!("{asset}/original"), None);
    assert_eq!(original.status, 403, "{}", original.text);
    // Resolving, which would name the capture time, is not open to a link.
    let path = "/api/v1/objects/resolve";
    let resolved = f.rest(&visitor, "POST", path, Some(resolve_args(&linked)));
    assert_eq!(resolved.status, 403, "{}", resolved.text);
    assert!(!resolved.text.contains(PHOTO_TITLE), "{}", resolved.text);
    // Making the link put no entry about the photo into the activity feed.
    let feed = f.rest(&admin_token(&f), "GET", "/api/v1/activity", None);
    assert_eq!(feed.status, 200, "{}", feed.text);
    assert!(!feed.text.contains(&global(linked.photo)), "{}", feed.text);

    // In the trash the visitor gets nothing, and the maker can still end the link.
    update_asset(&f, linked.photo, "trashed_at = now()").await;
    let gone = f.rest(&visitor, "GET", &asset, None);
    assert_eq!(gone.status, 404, "{}", gone.text);
    let preview = f.rest(&visitor, "GET", &format!("{asset}/thumbnail/preview"), None);
    assert_eq!(preview.status, 404, "{}", preview.text);
    let listed = my_link_to(&f, linked.photo);
    assert_eq!(listed["object"]["title"], "Unavailable item", "{listed}");
    let path = format!("/api/v1/share-links/{}", listed["id"].as_str().unwrap());
    let ended = f.rest(&admin_token(&f), "DELETE", &path, None);
    assert_eq!(ended.status, 204, "{}", ended.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_takes_no_link() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;
    update_asset(&f, linked.photo, "kind = 'video'").await;

    let body = json!({ "object": global(linked.photo), "role": "viewer" });
    let path = "/api/v1/share-links";
    let reply = f.rest_with_idempotency(&admin_token(&f), "POST", path, Some(body), "video");

    assert_eq!(reply.status, 404, "{}", reply.text);
    assert_eq!(reply.problem(), "urn:stube:problem:not-found");
    f.stop().await;
}

/// The household's share and link listings, as JSON.
fn listings(f: &Fixture) -> [serde_json::Value; 2] {
    let admin = admin_token(f);
    ["/api/v1/shares?subject=me", "/api/v1/share-links"].map(|path| {
        let reply = f.rest(&admin, "GET", path, None);
        assert_eq!(reply.status, 200, "{path}: {}", reply.text);
        reply.body
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn share_and_link_listings_unchanged() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    // The Files file's share and link are listed; the photo it feeds adds no row.
    for body in listings(&f) {
        let items = body["items"].as_array().unwrap();
        assert!(!items.is_empty(), "{body}");
        for item in items {
            assert_eq!(item["object"]["type"], "files/file", "{item}");
        }
        assert!(
            !body.to_string().contains(&linked.photo.to_string()),
            "{body}"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hiding_an_asset_does_not_change_link_listing_or_revocation() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;
    let before = listings(&f);

    hide(&f, linked.photo, f.account).await;

    assert_eq!(listings(&f), before);
    let path = format!("/api/v1/share-links/{}", linked.link);
    let revoked = f.rest_with_idempotency(&admin_token(&f), "DELETE", &path, None, "revoke");
    assert_eq!(revoked.status, 204, "{}", revoked.text);
    assert_eq!(listings(&f)[1]["items"], json!([]));
    f.stop().await;
}

/// Seeds one `Create` activity for the photo and returns what REST and `core_activity` render.
async fn photo_activity(f: &Fixture, linked: &Linked) -> [serde_json::Value; 2] {
    let object = GlobalId::from_parts("photos", "asset", linked.photo).unwrap();
    f.seed_activity("Create", &object, time::OffsetDateTime::now_utc())
        .await;
    let rest = f.rest(&admin_token(f), "GET", "/api/v1/activity", None);
    assert_eq!(rest.status, 200, "{}", rest.text);
    let agent = f.token("agent", "core:read photos:read files:read", "/mcp", f.home);
    let tool = f.mcp_call(&agent, "core_activity", &json!({}));
    assert_eq!(tool.status, 200, "{}", tool.text);
    [rest.body, tool.structured().clone()]
}

#[tokio::test(flavor = "multi_thread")]
async fn activity_names_a_photo_to_its_viewers_only() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    // An entry about a photo now renders, with the title a viewer gets.
    let [rest, _] = photo_activity(&f, &linked).await;
    let item = &rest["orderedItems"][0];
    assert_eq!(item["type"], "Create", "{rest}");
    assert_eq!(item["object"]["id"], global(linked.photo), "{rest}");
    assert_eq!(item["object"]["name"], PHOTO_TITLE, "{rest}");
    assert!(!rest.to_string().contains("IMG_4021.jpg"), "{rest}");
    // Somebody who may not view the photo gets no entry that names it.
    let stranger = user_token(&f, f.new_member().await);
    let other = f.rest(&stranger, "GET", "/api/v1/activity", None);
    assert_eq!(other.status, 200, "{}", other.text);
    assert!(
        !other.text.contains(&global(linked.photo)),
        "{}",
        other.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn core_activity_tool_matches_rest_for_a_photo() {
    let f = fixture().await;
    let linked = linked_photo(&f).await;

    let [mut rest, mut tool] = photo_activity(&f, &linked).await;
    for page in [&mut rest, &mut tool] {
        page.as_object_mut().unwrap().remove("id");
    }
    assert_eq!(tool, rest);
    assert_eq!(tool["orderedItems"][0]["object"]["name"], PHOTO_TITLE);
    f.stop().await;
}

fn browse(f: &Fixture, token: &str, cursor: Option<&str>) -> serde_json::Value {
    let cursor = cursor.map(|c| format!("&cursor={c}")).unwrap_or_default();
    let path = format!("{PHOTO_SEARCH}&limit=1&facets=kind,year{cursor}");
    let reply = f.rest(token, "GET", &path, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body
}

#[tokio::test(flavor = "multi_thread")]
async fn browse_full_page_then_empty_last_page_pins_the_open_omitted_tail_signal() {
    // Fixed form (#825 is on `main`): a full page whose only remaining documents are omitted
    // proves its end with a null cursor. 199 hidden rows follow the one visible photo, more
    // than the first scan batch on either path (prefilter: `scan_window` 100; post-filter:
    // batches of `4 * limit`), so only the look-ahead past that batch can find the end.
    for (prefilter_limit, window, exact) in [("20000", "100", true), ("1", "500", false)] {
        let f = fixture_env(&[
            ("STUBE_SEARCH__PREFILTER_LIMIT", prefilter_limit),
            ("STUBE_SEARCH__SCAN_WINDOW", window),
        ])
        .await;
        promote_admin(&f).await;
        let (member, other) = (f.new_member().await, f.new_member().await);
        let tied = seed_tied(&f, member, other).await;
        update_asset(&f, tied.eligible, "updated_at = now() + interval '1 hour'").await;
        reindex(&f);
        wait_indexed(&f, 201).await;
        assert_eq!(listed_assets(&f, member).await, 200, "{prefilter_limit}");
        let token = user_token(&f, member);

        let page = browse(&f, &token, None);
        assert_eq!(ids(&page), [global(tied.eligible)], "{prefilter_limit}");
        assert_eq!(page["facets_exact"], exact, "{prefilter_limit}");
        assert!(page["next_cursor"].is_null(), "{prefilter_limit}: {page}");
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn browse_exhausted_budget_keeps_a_cursor_and_next_may_open_empty_or_partial_pins_the_residual_c2_case()
 {
    // Both limits sit below the data: a visible set larger than the prefilter limit and an
    // omitted run longer than the check budget. The page still returns what it proved, keeps
    // its cursor and says its facets are not exact; the next page can come back empty and the
    // oldest eligible photo is not reached. This pins today's behavior, not a promise.
    let f = fixture_env(&[
        ("STUBE_SEARCH__PREFILTER_LIMIT", "1"),
        ("STUBE_SEARCH__CHECK_BUDGET", "100"),
    ])
    .await;
    promote_admin(&f).await;
    let (member, other) = (f.new_member().await, f.new_member().await);
    let tied = seed_tied(&f, member, other).await;
    let (newest, _) = seed_photo(&f, member).await;
    update_asset(&f, newest, "updated_at = now() + interval '1 hour'").await;
    reindex(&f);
    wait_indexed(&f, 202).await;
    let token = user_token(&f, member);

    let first = browse(&f, &token, None);
    assert_eq!(ids(&first), [global(newest)], "{first}");
    assert_eq!(first["facets_exact"], false, "{first}");
    let cursor = first["next_cursor"].as_str().expect("cursor kept");

    let second = browse(&f, &token, Some(cursor));
    assert_eq!(ids(&second), Vec::<String>::new(), "{second}");
    assert!(second["next_cursor"].is_null(), "{second}");
    assert!(!ids(&second).contains(&global(tied.eligible)));
    f.stop().await;
}

const REINDEX: &str = "/api/v1/search/reindex";

fn start_photos_reindex(f: &Fixture, scopes: &str, key: &str) -> parity::Reply {
    let token = f.token("user", scopes, "/api", f.home);
    let body = Some(json!({ "type": "photos/asset" }));
    f.rest_with_idempotency(&token, "POST", REINDEX, body, key)
}

fn reindex_status(f: &Fixture, scopes: &str, run: &str) -> parity::Reply {
    let token = f.token("user", scopes, "/api", f.home);
    f.rest(&token, "GET", &format!("{REINDEX}/{run}"), None)
}

fn assert_forbidden(reply: &parity::Reply, label: &str) {
    assert_eq!(reply.status, 403, "{label}: {}", reply.text);
    assert_eq!(reply.problem(), "urn:stube:problem:forbidden", "{label}");
}

#[tokio::test(flavor = "multi_thread")]
async fn reindex_requires_household_manager_with_core_write_and_core_admin() {
    let f = fixture().await;

    // A plain member who claims `core:admin` is not a manager.
    let claimed = start_photos_reindex(&f, "core:write core:admin", "member-claims-admin");
    assert_forbidden(&claimed, "member with claimed core:admin");

    // A manager still needs both scopes to start a run.
    promote_admin(&f).await;
    let read_only = start_photos_reindex(&f, "core:write", "manager-without-admin");
    assert_forbidden(&read_only, "manager without core:admin");
    let no_write = start_photos_reindex(&f, "core:admin", "manager-without-write");
    assert_forbidden(&no_write, "manager without core:write");

    // Control: the same manager with both scopes starts the run.
    let started = start_photos_reindex(&f, "core:write core:admin", "manager-with-both");
    assert_eq!(started.status, 202, "{}", started.text);
    let run = started.body["id"].as_str().expect("run id").to_owned();

    // The run status needs `core:admin` as well, and a manager role.
    let no_admin = reindex_status(&f, "core:read", &run);
    assert_forbidden(&no_admin, "status without core:admin");
    let seen = reindex_status(&f, "core:read core:admin", &run);
    assert_eq!(seen.status, 200, "{}", seen.text);
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'member' WHERE household_id = $1")
        .bind(f.home)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let demoted = reindex_status(&f, "core:read core:admin", &run);
    assert_forbidden(&demoted, "status for a demoted member");
    f.stop().await;
}

/// Photos rows that no hook submitted reach the index through the reindex run alone.
#[tokio::test(flavor = "multi_thread")]
async fn reindex_run_indexes_existing_assets_without_submission() {
    let f = fixture().await;
    promote_admin(&f).await;
    let owner = f.new_member().await;
    let token = user_token(&f, owner);
    let (first, _) = seed_photo(&f, owner).await;
    let (second, _) = seed_photo(&f, owner).await;

    // Control: seeded rows have no documents yet, so nothing is found.
    assert_eq!(indexed_documents(&f).await, 0);
    assert_eq!(search(&f, &token, FIELDS[0]), Vec::<String>::new());

    let started = start_photos_reindex(&f, "core:write core:admin", "existing-assets");
    wait_for_reindex(&f, started).await;

    assert_eq!(indexed_documents(&f).await, 2);
    let found = search(&f, &token, FIELDS[0]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.contains(&global(first)) && found.contains(&global(second)));
    f.stop().await;
}

async fn wait_for_reindex(f: &Fixture, started: parity::Reply) {
    assert_eq!(started.status, 202, "{}", started.text);
    let run = started.body["id"].as_str().unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let seen = reindex_status(f, "core:read core:admin", run);
        assert_eq!(seen.status, 200, "{}", seen.text);
        let state = seen.body["state"].as_str();
        if state == Some("completed") {
            break;
        }
        assert!(matches!(state, Some("queued" | "running")), "{}", seen.text);
        assert!(tokio::time::Instant::now() < deadline, "run did not finish");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

async fn indexed_documents(f: &Fixture) -> i64 {
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query_scalar("SELECT count(*) FROM core.search_documents WHERE kind = 'photos/asset'")
        .fetch_one(tx.conn())
        .await
        .unwrap()
}

/// Waits until Files published a `file.deleted` and all its events so far passed Photos by.
async fn wait_until_photos_missed_a_deletion(f: &Fixture) {
    let mut db = <sqlx::PgConnection as sqlx::Connection>::connect(f.admin_url())
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let missed: Option<bool> = sqlx::query_scalar(
            "SELECT bool_or(e.type = 'dev.stube.files.file.deleted') \
                    AND bool_and(coalesce(e.position <= l.position, false)) \
             FROM core.events e JOIN core.event_lanes l USING (household_id) \
             WHERE l.subscriber = 'photos.files.live' AND e.module = 'files'",
        )
        .fetch_one(&mut db)
        .await
        .unwrap();
        if missed == Some(true) {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "{missed:?}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Gives the seeded photos the space, name and folder Photos would have stored for their files.
/// It reads a photo without them again when its file is restored.
async fn place_like_their_files(f: &Fixture) {
    let mut db = <sqlx::PgConnection as sqlx::Connection>::connect(f.admin_url())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE m_photos.assets a SET space_id = n.space_id, file_name = n.name, \
           folder_path = CASE n.name WHEN 'inside.pdf' THEN 'Old' ELSE '' END \
         FROM m_files.nodes n WHERE n.id = a.file_id",
    )
    .execute(&mut db)
    .await
    .unwrap();
}

/// Puts `photos` into an album of `owner` that `viewer` may view; returns the path of its list.
fn share_in_album(f: &Fixture, owner: &str, photos: &[Uuid], viewer: AccountId) -> String {
    let album = f.rest(
        owner,
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "T"})),
    );
    assert_eq!(album.status, 201, "{}", album.text);
    let album = album.body["id"].as_str().unwrap().to_owned();
    let items = format!(
        "/api/photos/v1/albums/{}/assets",
        album.rsplit(':').next().unwrap()
    );
    let all: Vec<String> = photos.iter().map(|id| global(*id)).collect();
    let added = f.rest(owner, "POST", &items, Some(json!({"assets": all})));
    assert!(added.status < 300, "{}", added.text);
    let share = json!({"object": album, "role": "viewer",
        "subject": format!("stube:core:account:{}", viewer.uuid())});
    let made = f.rest_with_idempotency(owner, "POST", "/api/v1/shares", Some(share), "s");
    assert_eq!(made.status, 201, "{}", made.text);
    items
}

/// Photos SA-12: files deleted or moved to the trash while Photos was off.
#[tokio::test(flavor = "multi_thread")]
async fn photos_catches_up_with_files_changed_while_it_was_off() {
    let f = fixture().await;
    promote_admin(&f).await;
    let scopes = "core:read core:write files:read files:write photos:read photos:write";
    let owner = f.token("user", scopes, "/api", f.home);
    let viewer = f.new_member().await;
    let viewer_token = f.token_for(viewer, "user", scopes, "/api");
    let root = files_search::root_of(&f, &owner);
    let folder = json!({"parent": root, "name": "Old"});
    let folder =
        f.rest_with_idempotency(&owner, "POST", "/api/files/v1/folders", Some(folder), "f");
    assert_eq!(folder.status, 201, "{}", folder.text);
    let folder = folder.body["id"].as_str().unwrap().to_owned();
    let files = [
        files_search::upload_pdf(&f, &owner, &root, "deleted.pdf"),
        files_search::upload_pdf(&f, &owner, &root, "trashed.pdf"),
        files_search::upload_pdf(&f, &owner, &folder, "inside.pdf"),
        files_search::upload_pdf(&f, &owner, &root, "kept.pdf"),
    ];
    let mut photos = Vec::new();
    for file in files {
        photos.push(seed_photo_on(&f, f.account, file).await.0);
    }
    place_like_their_files(&f).await;
    let items = share_in_album(&f, &owner, &photos, viewer);
    reindex(&f);

    // Which photos a person can open, sees in the album and finds.
    let seen = |who: &str| {
        let list = f.rest(who, "GET", &items, None).body["items"].clone();
        let listed = list.as_array().map_or(0, Vec::len);
        let found = search(&f, who, FIELDS[0]).len();
        let open = photos.iter().map(|id| {
            let path = format!("/api/photos/v1/assets/{id}");
            f.rest(who, "GET", &path, None).status == 200
        });
        (open.collect::<Vec<bool>>(), listed, found)
    };
    // An album opens a photo and lists it, but nobody finds a photo through one.
    let until = async |open: Vec<bool>, count: usize| {
        let expected = ((open.clone(), count, count), (open, count, 0));
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let now = (seen(&owner), seen(&viewer_token));
            if now == expected {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{now:?}, not {expected:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    until(vec![true; 4], 4).await;

    set_photos_enabled(&f, false);
    let folder = folder.rsplit(':').next().unwrap().to_owned();
    for node in [files[0].to_string(), files[1].to_string(), folder.clone()] {
        let trashed = f.rest(
            &owner,
            "DELETE",
            &format!("/api/files/v1/nodes/{node}"),
            None,
        );
        assert_eq!(trashed.status, 204, "{}", trashed.text);
    }
    let purged = f.rest(
        &owner,
        "DELETE",
        &format!("/api/files/v1/trash/{}", files[0]),
        None,
    );
    assert!(matches!(purged.status, 202 | 204), "{}", purged.text);
    wait_until_photos_missed_a_deletion(&f).await;
    set_photos_enabled(&f, true);
    until(vec![false, false, false, true], 1).await;

    for node in [files[1].to_string(), folder] {
        let path = format!("/api/files/v1/trash/{node}/restore");
        let restored = f.rest_with_idempotency(&owner, "POST", &path, Some(json!({})), &node);
        assert!(restored.status < 300, "{}", restored.text);
    }
    until(vec![false, true, true, true], 3).await;
    f.stop().await;
}
