//! Finding albums by their title through the real server (`photos-search-albums`): a member
//! finds the albums they may view and nobody else's, sharing and unsharing show at once, and
//! albums that existed before the source did are found without anyone acting.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::time::Duration;

use parity::Fixture;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, GlobalId};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write photos:read photos:write";

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let f = Fixture::with_modules_and_env(
        vec![
            Box::new(stube_files::Files::default()),
            Box::new(stube_photos::Photos::default()),
        ],
        &env,
    )
    .await;
    stop_polling_versions(&f).await;
    f
}

/// Turns the `core.search-versions` schedule off, so only the polls a test enqueues run. A
/// scheduled one that falls between creating albums and [`forget_the_albums`] starts a run
/// of its own, which the test then counts.
async fn stop_polling_versions(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.job_schedules SET enabled = false WHERE kind = 'core.search-versions'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn token(f: &Fixture, account: AccountId) -> String {
    f.token_for(account, "user", SCOPES, "/api")
}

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

fn account_gid(account: AccountId) -> String {
    format!("stube:core:account:{}", account.uuid())
}

fn create(f: &Fixture, token: &str, title: &str, description: &str) -> Value {
    let made = f.rest(
        token,
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": title, "description": description})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    made.body
}

fn path(album: &Value) -> String {
    let uuid = album["id"].as_str().unwrap().rsplit(':').next().unwrap();
    format!("/api/photos/v1/albums/{uuid}")
}

fn found(f: &Fixture, token: &str, query: &str) -> Value {
    let reply = f.rest(
        token,
        "GET",
        &format!("/api/v1/search?type=photos/album&mode=lexical&query={query}"),
        None,
    );
    assert_eq!(reply.status, 200, "{}", reply.text);
    reply.body
}

fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Waits until `token` finds `album` for `query`: the index drains in a job.
async fn wait_for_hit(f: &Fixture, token: &str, query: &str, album: &Value) {
    let want = album["id"].as_str().unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !ids(&found(f, token, query)).iter().any(|id| id == want) {
        assert!(tokio::time::Instant::now() < deadline, "no hit for {query}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Waits until `token` no longer finds `album` for `query`.
async fn wait_for_miss(f: &Fixture, token: &str, query: &str, album: &Value) {
    let want = album["id"].as_str().unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while ids(&found(f, token, query)).iter().any(|id| id == want) {
        assert!(tokio::time::Instant::now() < deadline, "still {query}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn share(f: &Fixture, owner: &str, album: &Value, with: AccountId) -> String {
    let made = f.rest(
        owner,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": album["id"], "subject": account_gid(with), "role": "viewer",
        })),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn patch(f: &Fixture, token: &str, album: &Value, revision: i64, body: &Value) -> parity::Reply {
    f.rest_with_headers(
        token,
        "PATCH",
        &path(album),
        &[
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", format!("\"{revision}\"")),
        ],
        Some(&body.to_string()),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_finds_their_album_by_title_and_description_and_nobody_else_does() {
    let f = fixture().await;
    let (owner, other) = (member(&f, "member").await, member(&f, "member").await);
    let (guest, own) = (member(&f, "guest").await, token(&f, owner));
    let album = create(&f, &own, "Urlaub in Ligurien", "Cinque Terre mit Oma");

    wait_for_hit(&f, &own, "Urlaub", &album).await;
    wait_for_hit(&f, &own, "Terre", &album).await;
    assert_eq!(
        found(&f, &own, "Urlaub")["items"][0]["title"],
        "Urlaub in Ligurien"
    );

    for (who, label) in [(other, "member"), (guest, "guest")] {
        let page = found(&f, &token(&f, who), "Urlaub");
        assert_eq!(ids(&page), Vec::<String>::new(), "{label}");
        assert!(!page.to_string().contains("Ligurien"), "{label}: {page}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sharing_and_unsharing_show_at_once_without_a_reindex() {
    let f = fixture().await;
    let (owner, viewer) = (member(&f, "member").await, member(&f, "member").await);
    let (own, theirs) = (token(&f, owner), token(&f, viewer));
    let album = create(&f, &own, "Sommerfest", "");
    wait_for_hit(&f, &own, "Sommerfest", &album).await;
    assert_eq!(ids(&found(&f, &theirs, "Sommerfest")), Vec::<String>::new());

    let share_id = share(&f, &own, &album, viewer);
    assert_eq!(
        ids(&found(&f, &theirs, "Sommerfest")),
        [album["id"].as_str().unwrap()],
        "the share shows in the very next search"
    );

    let ended = f.rest(&own, "DELETE", &format!("/api/v1/shares/{share_id}"), None);
    assert_eq!(ended.status, 204, "{}", ended.text);
    let page = found(&f, &theirs, "Sommerfest");
    assert_eq!(ids(&page), Vec::<String>::new());
    assert!(!page.to_string().contains("Sommerfest"), "{page}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_album_shared_with_the_household_is_found_by_every_member() {
    let f = fixture().await;
    let owner = token(&f, member(&f, "member").await);
    let album = create(&f, &owner, "Familienalbum", "");
    let everyone = f.rest(
        &owner,
        "POST",
        "/api/v1/shares",
        Some(json!({
            "object": album["id"],
            "subject": format!("stube:core:household:{}", f.home.uuid()),
            "audience": "members",
            "role": "viewer",
        })),
    );
    assert_eq!(everyone.status, 201, "{}", everyone.text);

    let later = token(&f, member(&f, "member").await);
    wait_for_hit(&f, &later, "Familienalbum", &album).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rename_moves_the_hit_and_a_delete_ends_it() {
    let f = fixture().await;
    let owner = token(&f, member(&f, "member").await);
    let album = create(&f, &owner, "Skitour", "");
    wait_for_hit(&f, &owner, "Skitour", &album).await;

    let renamed = patch(&f, &owner, &album, 1, &json!({"title": "Wanderung"}));
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    wait_for_hit(&f, &owner, "Wanderung", &album).await;
    wait_for_miss(&f, &owner, "Skitour", &album).await;

    let deleted = f.rest(&owner, "DELETE", &path(&album), None);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    wait_for_miss(&f, &owner, "Wanderung", &album).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_still_finds_an_album_its_owner_left_behind() {
    let f = fixture().await;
    let (owner, viewer) = (member(&f, "member").await, member(&f, "member").await);
    let (own, theirs) = (token(&f, owner), token(&f, viewer));
    let album = create(&f, &own, "Herbstwald", "");
    share(&f, &own, &album, viewer);
    wait_for_hit(&f, &theirs, "Herbstwald", &album).await;

    let accounts = stube_identity::accounts::Accounts::new(f.db().clone());
    accounts.remove_member(f.home, owner, owner).await.unwrap();
    assert_eq!(
        ids(&found(&f, &theirs, "Herbstwald")),
        [album["id"].as_str().unwrap()]
    );
    f.stop().await;
}

/// The household as it was before the upgrade: no album document, and no version recorded.
async fn forget_the_albums(f: &Fixture) {
    let mut core = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .unwrap();
    sqlx::query("DELETE FROM core.search_documents WHERE kind = 'photos/album'")
        .execute(core.conn())
        .await
        .unwrap();
    sqlx::query("DELETE FROM core.search_source_versions WHERE kind = 'photos/album'")
        .execute(core.conn())
        .await
        .unwrap();
    core.commit().await.unwrap();
}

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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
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
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The reindexes nobody asked for, by the type they rebuilt.
async fn automatic_runs(f: &Fixture) -> Vec<String> {
    let mut tx = f.db().instance_tx().await.unwrap();
    let runs = sqlx::query_scalar(
        "SELECT coalesce(kind, '*') FROM core.search_reindex_runs \
         WHERE household_id = $1 AND kind = 'photos/album' \
           AND requested_by = '00000000-0000-0000-0000-000000000000'",
    )
    .bind(f.home)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    runs
}

#[tokio::test(flavor = "multi_thread")]
async fn albums_made_before_the_source_existed_are_found_without_anyone_acting() {
    let f = fixture().await;
    let owner = token(&f, member(&f, "member").await);
    let album = create(&f, &owner, "Bergsee", "");
    wait_for_hit(&f, &owner, "Bergsee", &album).await;
    forget_the_albums(&f).await;
    assert_eq!(ids(&found(&f, &owner, "Bergsee")), Vec::<String>::new());

    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    wait_for_hit(&f, &owner, "Bergsee", &album).await;
    assert_eq!(automatic_runs(&f).await, ["photos/album"]);

    // Coming due again, as after a restart, starts nothing.
    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    assert_eq!(automatic_runs(&f).await, ["photos/album"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_album_made_before_the_first_run_does_not_hide_the_older_ones() {
    let f = fixture().await;
    let owner = token(&f, member(&f, "member").await);
    let old: Vec<_> = ["Bergsee", "Almhütte", "Gipfelkreuz"]
        .map(|title| create(&f, &owner, title, ""))
        .into();
    for (album, title) in old.iter().zip(["Bergsee", "Almhütte", "Gipfelkreuz"]) {
        wait_for_hit(&f, &owner, title, album).await;
    }
    forget_the_albums(&f).await;

    // The phone's album backup creates one more before the job's first run: the household
    // now has a document of the type and no record.
    let fresh = create(&f, &owner, "Talstation", "");
    wait_for_hit(&f, &owner, "Talstation", &fresh).await;

    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    for (album, title) in old.iter().zip(["Bergsee", "Almhütte", "Gipfelkreuz"]) {
        wait_for_hit(&f, &owner, title, album).await;
    }
    wait_for_hit(&f, &owner, "Talstation", &fresh).await;
    assert_eq!(automatic_runs(&f).await, ["photos/album"]);

    wait_for_job(&f, enqueue_versions_job(&f).await).await;
    assert_eq!(automatic_runs(&f).await, ["photos/album"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hit_names_the_album_and_nothing_of_its_photos_or_people() {
    let f = fixture().await;
    let owner = token(&f, member(&f, "member").await);
    let album = create(&f, &owner, "Ostsee", "Strandkorb");
    wait_for_hit(&f, &owner, "Ostsee", &album).await;

    let page = found(&f, &owner, "Ostsee");
    let item = &page["items"][0];
    assert_eq!(item["type"], "photos/album", "{page}");
    assert_eq!(item["title"], "Ostsee", "{page}");
    assert!(
        item["deep_link"]
            .as_str()
            .unwrap()
            .starts_with("/photos/album/"),
        "{page}"
    );
    assert!(!page.to_string().contains("owner"), "{page}");
    let gid: GlobalId = item["id"].as_str().unwrap().parse().unwrap();
    assert_eq!((gid.module(), gid.type_name()), ("photos", "album"));
    f.stop().await;
}
