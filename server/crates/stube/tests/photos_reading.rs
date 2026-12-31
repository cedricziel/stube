//! An uploaded photo gets a vector in the search index: through the real server, its jobs and
//! its database, with a stand-in for `vips` and a fake photo worker.
//!
//! `STUBE_TEST_ML_URL` and `STUBE_TEST_ML_TOKEN` name a real worker with the model
//! `clip-xlmr-b32@1` instead. Then the vector must be the one the model's authors' own library
//! makes of the photo.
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
mod photo_worker;

use photo_worker::{
    MODEL, PHOTO, VECTORS, fake_worker, fixtures, photo_of, server, upload, wait_for, worker,
};
use serde_json::json;
use stube_ml_proto::testing::{TOKEN, concept_vector, with_faces};
use stube_photos::{Photos, reading::Reading};
use stube_sdk::{Module as _, QueryEmbedder};

/// The vector of [`PHOTO`] that `stube-ml/tests/fixtures/README.md` describes.
fn reference() -> Vec<f32> {
    let golden = std::fs::read(fixtures().join("golden-vectors.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&golden).unwrap();
    let vector = golden[MODEL]["images"][PHOTO].as_str().unwrap();
    vector
        .split(',')
        .map(|part| part.parse().unwrap())
        .collect()
}

/// The spaces that a server with this configuration of Photos can search by content.
fn searchable(section: &serde_json::Value) -> Vec<String> {
    let photos = Photos::with_intelligence(Reading::build);
    photos.validate_config(section).unwrap();
    let modules: Vec<Box<dyn stube_sdk::Module>> =
        vec![Box::new(stube_files::Files::default()), Box::new(photos)];
    stube::server::contributions_for(modules)
        .unwrap()
        .get::<Box<dyn QueryEmbedder>>()
        .map(|(_, embedder)| embedder.space().name)
        .collect()
}

#[test]
fn embedder_registered_for_active_space() {
    let section = json!({"ml_url": "http://ml:8091", "ml_token": TOKEN});
    assert_eq!(searchable(&section), ["photos-clip-xlmr-b32-v1"]);
}

#[test]
fn no_embedder_without_a_worker() {
    let none = json!({"ml_url": "http://ml:8091", "ml_token": TOKEN, "clip_model": "none"});
    for section in [json!({}), none] {
        assert!(searchable(&section).is_empty(), "{section}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uploaded_photo_is_in_the_search_index_with_its_vector() {
    let worker = worker().await;
    let expected = match worker.fake {
        Some(_) => concept_vector("Hund", 512),
        None => reference(),
    };
    let f = server(&worker.url, &worker.token).await;
    let admin = f.admin_pool().await;

    upload(&f, photo_of("Hund")).await;

    let vector = wait_for(
        &admin,
        "SELECT embedding::text FROM core.search_embeddings \
         WHERE space = 'photos-clip-xlmr-b32-v1'",
    )
    .await;
    let vector: Vec<f32> = serde_json::from_str(&vector).unwrap();
    let same: f32 = vector.iter().zip(&expected).map(|(a, b)| a * b).sum();
    let distance = 1.0 - same;
    assert!(distance <= 0.01, "{distance}");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_and_no_member_takes_the_vectors_out_of_the_index() {
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    upload(&f, photo_of("Hund")).await;
    wait_for(&admin, VECTORS).await;
    let switch_off = || {
        let token = f.token("user", "core:read core:write", "/api", f.home);
        let off = json!({"semantic_search": false});
        let path = "/api/v1/settings/photos/household";
        f.rest(&token, "PATCH", path, Some(off))
    };

    let refused = switch_off();
    let forbidden = "urn:stube:problem:forbidden";
    assert_eq!((refused.status, refused.problem()), (403, forbidden));
    assert_eq!(wait_for(&admin, VECTORS).await, "1");

    f.own_home().await;
    let reply = switch_off();
    assert_eq!(reply.status, 200, "{}", reply.text);
    // The fixture's other household has no photo, and keeps the search.
    wait_for(
        &admin,
        "SELECT 'gone' WHERE NOT EXISTS (SELECT FROM core.search_embeddings) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_asset_embeddings) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_asset_state) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_household_state \
                           JOIN m_photos.assets USING (household_id))",
    )
    .await;
    let documents = "SELECT count(*)::text FROM core.search_documents WHERE kind = 'photos/asset'";
    assert_eq!(
        wait_for(&admin, documents).await,
        "1",
        "words still find it"
    );
    f.stop().await;
}

/// Faces are looked for only after somebody who manages the household said so.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_and_no_member_lets_faces_be_found() {
    const FACES: &str = "/v1/faces";
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    let photo = std::fs::read(fixtures().join("golden").join(PHOTO)).unwrap();
    let (left, right) = ([0.1, 0.2, 0.2, 0.3], [0.6, 0.2, 0.2, 0.3]);
    let photo = with_faces(&photo, &[("Anna", left), ("Ben", right)]);
    upload(&f, photo).await;
    let switch = |on: bool| {
        let token = f.token("user", "core:read core:write", "/api", f.home);
        let faces = json!({"face_recognition": on});
        f.rest(
            &token,
            "PATCH",
            "/api/v1/settings/photos/household",
            Some(faces),
        )
    };

    let refused = switch(true);
    let forbidden = "urn:stube:problem:forbidden";
    assert_eq!((refused.status, refused.problem()), (403, forbidden));
    // The search has read the photo, so the job that starts both has run since.
    assert_eq!(wait_for(&admin, VECTORS).await, "1");
    assert_eq!(fake.requests(FACES), 0);

    f.own_home().await;
    let reply = switch(true);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let found = "SELECT string_agg(assignment, ' ') FROM m_photos.ml_faces HAVING count(*) > 0";
    assert_eq!(wait_for(&admin, found).await, "pending pending");
    assert_eq!(fake.requests(FACES), 1);
    f.stop().await;
}
