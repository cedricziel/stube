//! Appends to a declared-length upload while the disk runs out: the reservation was
//! made when the upload was created, so the free space is checked apart from it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Extension;
use axum::body::Body;
use axum::extract::Path;
use bytes::Bytes;
use http::StatusCode;
use object_store::memory::InMemory;
use uuid::Uuid;

use crate::backend::Backend;
use crate::testing::{Fixture, append_headers};

const MIB: usize = 1 << 20;

async fn fixture(configure: impl FnOnce(Backend) -> Backend) -> Fixture {
    Fixture::with_backend(Arc::new(InMemory::new()), configure).await
}

/// Appends `body` at `offset`; the answer's status.
async fn append(fx: &Fixture, id: Uuid, offset: usize, complete: bool, body: Body) -> StatusCode {
    crate::append::append(
        Extension(fx.handle.clone()),
        fx.principal().await,
        Path(id.to_string()),
        append_headers(offset as u64, complete),
        body,
    )
    .await
    .map_or_else(|problem| problem.status(), |response| response.status())
}

/// The upload is still open at `offset`, with just those bytes staged.
async fn assert_kept(fx: &Fixture, id: Uuid, offset: usize) {
    assert_eq!(fx.state(fx.household, id).await, "open");
    let mut tx = fx.tx(fx.household).await;
    let recorded: i64 = sqlx::query_scalar("SELECT \"offset\" FROM core.uploads WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(usize::try_from(recorded).unwrap(), offset);
    let staged = std::fs::metadata(fx.staged(fx.household, id)).unwrap();
    assert_eq!(usize::try_from(staged.len()).unwrap(), offset);
}

#[tokio::test]
async fn space_that_runs_out_between_appends_refuses_the_next_one() {
    let free = Arc::new(AtomicU64::new(u64::MAX));
    let shared = Arc::clone(&free);
    let fx = fixture(|backend| backend.with_free_space(shared)).await;
    let id = fx.open(fx.household, 6, b"").await;
    let status = append(&fx, id, 0, false, Body::from("pho")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    free.store(0, Ordering::Relaxed);
    let status = append(&fx, id, 3, true, Body::from("to!")).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_kept(&fx, id, 3).await;

    free.store(u64::MAX, Ordering::Relaxed);
    let status = append(&fx, id, 3, true, Body::from("to!")).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn space_that_runs_out_during_an_append_keeps_the_offset() {
    let free = Arc::new(AtomicU64::new(u64::MAX));
    let shared = Arc::clone(&free);
    let fx = fixture(|backend| backend.with_free_space(shared)).await;
    let id = fx.open(fx.household, 20 * MIB as u64, b"").await;
    let status = append(&fx, id, 0, false, Body::from(vec![1; MIB])).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let chunks = (0..19).map(move |i| {
        if i == 12 {
            free.store(0, Ordering::Relaxed);
        }
        Ok::<_, std::io::Error>(Bytes::from(vec![2; MIB]))
    });
    let body = Body::from_stream(futures_util::stream::iter(chunks));

    let status = append(&fx, id, MIB, false, body).await;

    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_kept(&fx, id, MIB).await;
}

#[tokio::test]
async fn two_uploads_that_fit_only_alone_do_not_both_get_in() {
    let fx = fixture(|backend| backend.with_capacity(30 * MIB as u64)).await;
    let first = fx.open(fx.household, 20 * MIB as u64, b"").await;
    let second = fx.open(fx.household, 20 * MIB as u64, b"").await;

    let status = append(&fx, first, 0, false, Body::from(vec![1; 20 * MIB])).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let status = append(&fx, second, 0, false, Body::from(vec![2; 20 * MIB])).await;

    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_kept(&fx, second, 0).await;
}

#[tokio::test]
async fn a_last_append_that_could_not_be_published_is_refused_before_completing() {
    let fx = fixture(|backend| backend.with_capacity(30 * MIB as u64).with_local_copies()).await;
    let id = fx.open(fx.household, 20 * MIB as u64, b"").await;
    let status = append(&fx, id, 0, false, Body::from(vec![1; 10 * MIB])).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The file fits in staging, but not beside its published copy.
    let status = append(&fx, id, 10 * MIB, true, Body::from(vec![1; 10 * MIB])).await;

    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_kept(&fx, id, 10 * MIB).await;
}
