//! The photos of a person (photo-intelligence spec, "Person filter for Photos"): the real
//! server finds the same face in some photos, makes a person of it, and shows each member
//! only the photos of that person which they may see.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/dav.rs"]
mod dav;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photo_worker.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod photo_worker;

use parity::{Fixture, Reply};
use photo_worker::{fake_worker, photo_of, server, upload_as, wait_for};
use serde_json::json;
use stube_ml_proto::testing::{TOKEN, with_faces};
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

const SCOPES: &str = "core:read core:write photos:read photos:write";

/// The months of `person` as `account` sees them.
fn months(f: &Fixture, account: AccountId, person: &str) -> Reply {
    let token = f.token_for(account, "user", SCOPES, "/api");
    let path = format!("/api/photos/v1/timeline/buckets?person={person}");
    f.rest(&token, "GET", &path, None)
}

fn photos(f: &Fixture, account: AccountId, person: &str) -> Vec<String> {
    let token = f.token_for(account, "user", SCOPES, "/api");
    let mut ids = Vec::new();
    let months = months(f, account, person);
    assert_eq!(months.status, 200, "{}", months.text);
    for month in months.body["buckets"].as_array().unwrap() {
        let key = month["key"].as_str().unwrap();
        let path = format!("/api/photos/v1/timeline/buckets/{key}?person={person}");
        let reply = f.rest(&token, "GET", &path, None);
        let items = reply.body["items"].as_array().unwrap().iter();
        ids.extend(items.map(|item| item["id"].as_str().unwrap().to_owned()));
    }
    ids.sort_unstable();
    ids
}

/// The people that `account` gets listed.
fn people(f: &Fixture, account: AccountId) -> Vec<String> {
    let token = f.token_for(account, "user", SCOPES, "/api");
    let reply = f.rest(&token, "GET", "/api/photos/v1/persons", None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let items = reply.body["items"].as_array().unwrap().iter();
    items
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn members_open_a_persons_photos_and_see_only_their_own_and_shared_ones() {
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    f.own_home().await;
    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let settings = "/api/v1/settings/photos/household";
    let switch = |on: bool| {
        let faces = json!({"face_recognition": on});
        let reply = f.rest(&owner, "PATCH", settings, Some(faces));
        assert_eq!(reply.status, 200, "{}", reply.text);
    };
    switch(true);
    for number in 1..=3_u8 {
        // Each a photo of its own, or it would be a copy.
        let photo = photo_of(&format!("photo {number}"));
        let photo = with_faces(&photo, &[("Anna", [0.2, 0.2, 0.4, 0.4])]);
        upload_as(&f, &format!("{number}.jpg"), photo).await;
    }
    let found = "SELECT 'stube:photos:person:' || person_id FROM m_photos.ml_faces \
                 WHERE person_id IS NOT NULL GROUP BY person_id HAVING count(*) = 3";
    let anna = wait_for(&admin, found).await;
    assert_eq!(people(&f, f.account), std::slice::from_ref(&anna));
    assert_eq!(people(&f, bob), Vec::<String>::new());

    let all = photos(&f, f.account, &anna);
    assert_eq!(all.len(), 3);
    let refused = months(&f, bob, &anna);
    let not_found = "urn:stube:problem:not-found";
    assert_eq!((refused.status, refused.problem()), (404, not_found));

    let albums = "/api/photos/v1/albums";
    let album = f.rest(&owner, "POST", albums, Some(json!({"title": "Anna"})));
    let album = album.body["id"].as_str().unwrap().to_owned();
    let items = format!("{albums}/{}/assets", album.rsplit(':').next().unwrap());
    let added = f.rest(&owner, "POST", &items, Some(json!({"assets": [&all[0]]})));
    assert_eq!(added.status, 200, "{}", added.text);
    let subject = format!("stube:core:account:{}", bob.uuid());
    let share = json!({"object": album, "subject": subject, "role": "viewer"});
    let shared = f.rest(&owner, "POST", "/api/v1/shares", Some(share));
    assert_eq!(shared.status, 201, "{}", shared.text);

    // A job passes the photos of an album on.
    let passed_on = "SELECT asset_id::text FROM m_photos.album_grants";
    wait_for(&admin, passed_on).await;
    assert_eq!(photos(&f, bob, &anna), all[..1]);
    assert_eq!(people(&f, bob), std::slice::from_ref(&anna));
    let photo = all[0].rsplit(':').next().unwrap();
    let as_bob = f.token_for(bob, "user", SCOPES, "/api");
    let path = format!("/api/photos/v1/assets/{photo}/faces");
    let faces = f.rest(&as_bob, "GET", &path, None);
    assert_eq!(faces.body["items"][0]["person"]["id"], anna);
    let found = faces.body["items"][0]["id"].as_str().unwrap();
    let found = found.rsplit(':').next().unwrap();
    let path = format!("/api/photos/v1/faces/{found}/thumbnail");
    assert_eq!(f.rest(&as_bob, "GET", &path, None).status, 200);

    // Bob names her for everybody, and a retry does not name her twice.
    let path = format!(
        "/api/photos/v1/persons/{}",
        anna.rsplit(':').next().unwrap()
    );
    let read = f.rest(&as_bob, "GET", &path, None);
    let revision = format!("\"{}\"", read.body["revision"]);
    let headers = [
        ("If-Match", revision),
        ("Idempotency-Key", "\"name\"".to_owned()),
    ];
    let name = json!({"name": "Anna"}).to_string();
    let named = f.rest_with_headers(&as_bob, "PATCH", &path, &headers, Some(&name));
    assert_eq!(named.status, 200, "{}", named.text);
    let again = f.rest_with_headers(&as_bob, "PATCH", &path, &headers, Some(&name));
    assert_eq!((again.status, &again.body), (200, &named.body));
    assert_eq!(again.headers["idempotency-replayed"], "true");
    let read = f.rest(&owner, "GET", &path, None);
    assert_eq!(read.body["name"], "Anna");
    assert_eq!(read.body["revision"], named.body["revision"]);

    let updated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.events WHERE type = 'dev.stube.photos.person.updated'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(updated, 1);

    // Whoever does not see her any more does not get the earlier answer either.
    let share = shared.body["id"].as_str().unwrap();
    let ended = f.rest(&owner, "DELETE", &format!("/api/v1/shares/{share}"), None);
    assert_eq!(ended.status, 204, "{}", ended.text);
    let gone = "SELECT 'gone' WHERE NOT EXISTS (SELECT FROM m_photos.album_grants)";
    wait_for(&admin, gone).await;
    let again = f.rest_with_headers(&as_bob, "PATCH", &path, &headers, Some(&name));
    assert_eq!((again.status, again.problem()), (404, not_found));

    switch(false);
    assert_eq!(f.rest(&owner, "GET", &path, None).status, 404);
    assert_eq!(people(&f, f.account), Vec::<String>::new());
    assert_eq!(months(&f, f.account, &anna).status, 404);
    f.stop().await;
}
