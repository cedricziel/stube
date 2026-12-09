//! Content reads (music task 6.1, design D3): every track's bytes come from Files through
//! the core's object content service, by global id, whether Files stores them or they sit
//! on an external mount.

#[expect(clippy::unwrap_used, reason = "shared fixtures fail by panicking")]
pub mod common;

use axum::response::IntoResponse as _;
use common::{Files, body, grant, household, member, migrated, world};
use http::StatusCode;
use stube_sdk::CoreProblem;
use stube_sdk::blobs::ByteRange;
use stube_sdk::scope::TxScope;

#[tokio::test]
async fn managed_and_external_both_read_by_file_id() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let files = Files::default();
    let managed = files.managed(h, b"managed-bytes");
    let external = files.external(h, b"external-bytes");
    let world = world(db, &files);
    let scope = TxScope::from_principal(&alice).unwrap();
    for file in [&managed, &external] {
        grant(db, h, &alice, file).await;
    }

    for (id, expected) in [
        (&managed, &b"managed-bytes"[..]),
        (&external, &b"external-bytes"[..]),
    ] {
        let read = stube_music::content::read(&world.music, &scope, id, ByteRange::Full)
            .await
            .unwrap();
        assert_eq!(read.meta.size, expected.len() as u64);
        assert_eq!(read.meta.media_type.as_deref(), Some("audio/flac"));
        assert_eq!(body(read).await, expected);
    }
}

#[tokio::test]
async fn offline_mount_is_source_unavailable() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let files = Files::default();
    let offline = files.offline(h);
    let world = world(db, &files);
    let scope = TxScope::from_principal(&alice).unwrap();
    grant(db, h, &alice, &offline).await;

    let problem = stube_music::content::read(&world.music, &scope, &offline, ByteRange::Full)
        .await
        .unwrap_err();

    assert_eq!(
        problem.type_uri(),
        "urn:stube:problem:music:source-unavailable"
    );
    assert_eq!(problem.status(), StatusCode::SERVICE_UNAVAILABLE);
    let response = problem.into_response();
    assert_eq!(response.headers()["retry-after"], "30");
}

#[tokio::test]
async fn foreign_household_file_is_not_found() {
    let test_db = migrated().await;
    let db = test_db.db();
    let (a, b) = (household(db, "A").await, household(db, "B").await);
    let alice = member(db, a, "owner").await;
    let files = Files::default();
    let theirs = files.managed(b, b"theirs");
    let world = world(db, &files);
    let scope = TxScope::from_principal(&alice).unwrap();

    // Alice may view that uuid in her own household; only the household binding stops
    // the read, and no bytes are fetched.
    grant(db, a, &alice, &theirs).await;
    let problem = stube_music::content::read(&world.music, &scope, &theirs, ByteRange::Full)
        .await
        .unwrap_err();

    assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
    assert_eq!(files.served(), 0);
}

#[tokio::test]
async fn request_scope_checks_callers_view() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let bob = member(db, h, "member").await;
    let files = Files::default();
    let shared = files.managed(h, b"shared");
    let world = world(db, &files);
    grant(db, h, &alice, &shared).await;

    let problem = stube_music::content::read(
        &world.music,
        &TxScope::from_principal(&bob).unwrap(),
        &shared,
        ByteRange::Full,
    )
    .await
    .unwrap_err();
    assert_eq!(
        problem.type_uri(),
        CoreProblem::NotFound.type_uri(),
        "a caller without view reads no bytes"
    );
    assert_eq!(files.served(), 0);

    let read = stube_music::content::read(
        &world.music,
        &TxScope::from_principal(&alice).unwrap(),
        &shared,
        ByteRange::Full,
    )
    .await
    .unwrap();
    assert_eq!(body(read).await, b"shared");
}
