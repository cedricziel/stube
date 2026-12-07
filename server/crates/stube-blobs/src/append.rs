//! `PATCH /api/v1/uploads/{upload_id}`: append and complete (design decision 7).
//!
//! The body streams straight to the staging file outside any transaction, and only the
//! short offset update after `fsync` touches the database. One append runs per upload at
//! a time through an in-process lock keyed by household and id, so a second concurrent
//! append answers 409 instead of interleaving bytes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use axum::body::Body;
use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::{Extension, Json};
use base64::Engine as _;
use futures_util::StreamExt;
use http::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use http::{Method, StatusCode};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::{
    AccountId, BlobError, CoreProblem, HouseholdId, Problem, RouteMeta, RouteSpec, ScopeLevel,
    TxScope,
};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::store::{BlobStore, Commit};
use crate::upload::{
    INCONSISTENT_UPLOAD_LENGTH, INTEROP, INTEROP_VERSION, UPLOAD_COMPLETE, UPLOAD_LIMIT,
    UPLOAD_OFFSET,
};

/// The media type an append must carry.
pub const PARTIAL_UPLOAD: &str = "application/partial-upload";
/// The draft's problem type for a `PATCH` whose offset is not the current one.
pub const MISMATCHING_OFFSET: &str =
    "https://iana.org/assignments/http-problem-types#mismatching-upload-offset";
/// How much more an unknown-length upload reserves at once.
const STEP: u64 = 8 * 1024 * 1024;

/// The upload append route.
#[must_use]
pub fn routes(handle: &BlobsApiHandle) -> Vec<RouteSpec> {
    let operation = OperationBuilder::new()
        .operation_id(Some("appendUpload"))
        .tag("uploads")
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::PATCH,
            "/uploads/{upload_id}",
            any(append).layer(Extension(handle.clone())),
            operation,
        )
        .with_meta(
            RouteMeta::rest(&Method::PATCH)
                .with_scope(ScopeLevel::ExtraOnly)
                .streaming(),
        ),
    ]
}

/// One upload's append lock.
type UploadLock = Arc<AsyncMutex<()>>;
/// Every upload being appended to, by household and id.
type Locks = Mutex<HashMap<(HouseholdId, Uuid), UploadLock>>;

/// The in-process lock of each upload being appended to.
fn locks() -> &'static Locks {
    static LOCKS: OnceLock<Locks> = OnceLock::new();
    LOCKS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The lock of one upload.
fn lock(household: HouseholdId, id: Uuid) -> Arc<AsyncMutex<()>> {
    let mut locks = locks()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(locks.entry((household, id)).or_default())
}

/// Drops the lock of an upload nobody else is appending to, so the registry does not grow
/// with every upload the server has ever seen.
fn forget(household: HouseholdId, id: Uuid, held: &Arc<AsyncMutex<()>>) {
    let mut locks = locks()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // The map and this request are the only holders: nobody is waiting on it.
    if Arc::strong_count(held) <= 2 {
        locks.remove(&(household, id));
    }
}

/// Appends the body, and completes the upload when `Upload-Complete: ?1`.
async fn append(
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Path(upload_id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    if !principal.scopes().has("core:write") {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if !is_partial_upload(&headers) {
        return Err(Problem::module(
            "blobs",
            "unsupported-media-type",
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Unsupported media type",
        ));
    }
    let store = handle.get()?;
    let id: Uuid = upload_id.parse().map_err(|_| not_found())?;
    let scope = TxScope::from_principal(&principal)?;
    let account = principal.account_id().ok_or_else(not_found)?;
    let complete = complete_requested(&headers)?;
    let provided: i64 = header(&headers, &UPLOAD_OFFSET)
        .ok_or_else(|| {
            Problem::standard(
                MISMATCHING_OFFSET,
                StatusCode::CONFLICT,
                "Mismatching upload offset",
            )
        })?
        .parse()
        .map_err(|_| {
            Problem::standard(
                MISMATCHING_OFFSET,
                StatusCode::CONFLICT,
                "Mismatching upload offset",
            )
        })?;

    // One append per upload at a time; a second one answers 409 instead of interleaving.
    let held = lock(scope.household(), id);
    let Some(guard) = held.clone().try_lock_owned().ok() else {
        return Err(Problem::core(CoreProblem::Conflict));
    };

    let Some(upload) = store
        .upload(&scope, account, id)
        .await
        .map_err(Problem::from)?
    else {
        return Err(not_found());
    };
    if upload.state != "open" {
        return Err(not_found());
    }
    if upload.offset != provided {
        return Err(Problem::standard(
            MISMATCHING_OFFSET,
            StatusCode::CONFLICT,
            "Mismatching upload offset",
        )
        .with_extension("expected-offset", upload.offset)
        .with_extension("provided-offset", provided));
    }

    let household = scope.household();
    let path = crate::staging::staging_path(store.backend().staging_dir(), household, id);
    let result = append_locked(
        store, &scope, account, &upload, &path, provided, complete, body,
    )
    .await;
    drop(guard);
    forget(scope.household(), id, &held);
    result
}

/// The body of an append, run while this request holds the upload's lock.
#[expect(clippy::too_many_arguments, reason = "the pieces of one request")]
async fn append_locked(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    upload: &crate::upload::Upload,
    path: &std::path::Path,
    provided: i64,
    complete: bool,
    body: Body,
) -> Result<Response, Problem> {
    let appended = append_body(store, scope, account, upload, path, provided, body).await?;
    let offset = provided + i64::try_from(appended).unwrap_or(i64::MAX);

    if !complete {
        return Ok((
            StatusCode::NO_CONTENT,
            [
                (UPLOAD_OFFSET, number(offset)),
                (UPLOAD_COMPLETE, HeaderValue::from_static("?0")),
                (UPLOAD_LIMIT, crate::upload::remaining(store, upload)),
                (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
            ],
        )
            .into_response());
    }
    complete_upload(store, scope, account, upload.id, path, offset, upload).await
}

/// Writes the body after `offset`, enforcing the declared length, the size limit and the
/// quota, and moves the recorded offset once the bytes are durable.
async fn append_body(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    upload: &crate::upload::Upload,
    path: &std::path::Path,
    offset: i64,
    body: Body,
) -> Result<u64, Problem> {
    let start = u64::try_from(offset).unwrap_or(0);
    let start_i64 = offset;
    let max = store.settings().max_size;
    let mut file = open_staged(path, start).await?;
    let mut quota = Quota::new(
        store.clone(),
        scope.household(),
        account,
        upload.length.is_none(),
    );
    let mut written = 0u64;
    let mut body = body.into_data_stream();
    while let Some(chunk) = body.next().await {
        let chunk = match chunk {
            Ok(chunk) if chunk.is_empty() => continue,
            Ok(chunk) => chunk,
            Err(error) => {
                truncate(path, start).await;
                quota.release().await;
                return Err(Problem::internal(&error));
            }
        };
        let total = start
            .saturating_add(written)
            .saturating_add(chunk.len() as u64);
        if total > max {
            truncate(path, start).await;
            quota.release().await;
            return Err(Problem::core(CoreProblem::PayloadTooLarge));
        }
        if upload
            .length
            .is_some_and(|length| total > length.unsigned_abs())
        {
            truncate(path, start).await;
            quota.release().await;
            return Err(Problem::standard(
                INCONSISTENT_UPLOAD_LENGTH,
                StatusCode::BAD_REQUEST,
                "Inconsistent upload length",
            )
            .with_header(UPLOAD_COMPLETE, HeaderValue::from_static("?0")));
        }
        if let Err(error) = quota.grow_to(total).await {
            truncate(path, start).await;
            quota.release().await;
            return Err(Problem::from(error));
        }
        if let Err(error) = file.write_all(&chunk).await {
            truncate(path, start).await;
            quota.release().await;
            return Err(Problem::internal(&error));
        }
        written = written.saturating_add(chunk.len() as u64);
    }
    if let Err(error) = file.sync_data().await {
        truncate(path, start).await;
        quota.release().await;
        return Err(Problem::internal(&error));
    }
    drop(file);
    let end = start_i64.saturating_add(i64::try_from(written).unwrap_or(i64::MAX));
    if !store
        .set_offset(scope, account, upload.id, start_i64, end, quota.reserved())
        .await
        .map_err(Problem::from)?
    {
        truncate(path, start).await;
        quota.release().await;
        return Err(Problem::core(CoreProblem::Conflict));
    }
    // The reservation is now part of the row's; this request must not give it back.
    quota.keep();
    Ok(written)
}

/// Completes the upload from its staged file: publishes the blob, then records the
/// result. The reservation the row holds is released with that record.
async fn complete_upload(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    id: Uuid,
    path: &std::path::Path,
    offset: i64,
    upload: &crate::upload::Upload,
) -> Result<Response, Problem> {
    if !store
        .begin_commit(scope, account, id)
        .await
        .map_err(Problem::from)?
    {
        return Err(not_found());
    }
    let staged = crate::staging::staged_file(path.to_path_buf())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let size = staged.len;
    let meta = store
        .commit(Commit {
            household: scope.household(),
            account: Some(account),
            staged: &staged,
            media_type: upload.media_type.as_deref(),
            // The row's reservation is released by `mark_complete`, not twice here.
            reserved: 0,
        })
        .await
        .map_err(Problem::from)?;
    let completion = serde_json::json!({
        "upload_id": id.to_string(),
        "blake3": meta.hash.to_string(),
        "sha256": base64::engine::general_purpose::STANDARD.encode(meta.sha256),
        "size": size,
        "media_type": upload.media_type,
        "claim_expires_at": store
            .claim_expiry(scope, account, &meta.hash)
            .await
            .map_err(Problem::from)?,
    });
    store
        .mark_complete(scope, account, id, &meta.hash, size, &completion)
        .await
        .map_err(Problem::from)?;
    Ok((
        StatusCode::CREATED,
        [
            (UPLOAD_OFFSET, number(offset)),
            (UPLOAD_COMPLETE, HeaderValue::from_static("?1")),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        ],
        Json(completion),
    )
        .into_response())
}

/// Quota held while an unknown-length append writes; a named length was reserved at
/// creation.
struct Quota {
    store: BlobStore,
    household: HouseholdId,
    account: AccountId,
    active: bool,
    bytes: u64,
}

impl Quota {
    fn new(store: BlobStore, household: HouseholdId, account: AccountId, active: bool) -> Self {
        Self {
            store,
            household,
            account,
            active,
            bytes: 0,
        }
    }

    const fn reserved(&self) -> u64 {
        if self.active { self.bytes } else { 0 }
    }

    async fn grow_to(&mut self, total: u64) -> Result<(), BlobError> {
        if !self.active {
            return Ok(());
        }
        let Some(missing) = total.checked_sub(self.bytes).filter(|&n| n > 0) else {
            return Ok(());
        };
        let step = missing.max(STEP);
        match self.reserve(step).await {
            Err(BlobError::InsufficientStorage { .. }) if step > missing => {
                self.reserve(missing).await
            }
            other => other,
        }
    }

    async fn reserve(&mut self, bytes: u64) -> Result<(), BlobError> {
        let scope = TxScope::for_job(self.household, "core.blobs.append");
        let quotas = self.store.settings().quotas;
        let mut tx = self.store.begin(&scope).await?;
        crate::usage::reserve(tx.conn(), self.household, Some(self.account), bytes, quotas).await?;
        tx.commit().await.map_err(crate::store::problem)?;
        self.bytes = self.bytes.saturating_add(bytes);
        Ok(())
    }

    /// Gives back what this request reserved; the row's own reservation is untouched.
    async fn release(&mut self) {
        self.active = false;
        if self.bytes == 0 {
            return;
        }
        let scope = TxScope::for_job(self.household, "core.blobs.append");
        let result = async {
            let mut tx = self.store.begin(&scope).await?;
            crate::usage::unreserve(tx.conn(), self.household, Some(self.account), self.bytes)
                .await?;
            tx.commit().await.map_err(crate::store::problem)
        };
        if let Err(error) = result.await {
            tracing::warn!(%self.household, bytes = self.bytes, %error, "could not give back an append's reservation");
        }
        self.bytes = 0;
    }

    /// Hands the reservation to the row, which now owns it.
    const fn keep(&mut self) {
        self.active = false;
    }
}

impl Drop for Quota {
    fn drop(&mut self) {
        if !self.active || self.bytes == 0 {
            return;
        }
        // A request that fails outside the explicit paths still gives its bytes back.
        let store = self.store.clone();
        let household = self.household;
        let account = self.account;
        let bytes = self.bytes;
        let cleanup = async move {
            let scope = TxScope::for_job(household, "core.blobs.append");
            if let Ok(mut tx) = store.begin(&scope).await
                && crate::usage::unreserve(tx.conn(), household, Some(account), bytes)
                    .await
                    .is_ok()
            {
                let _ = tx.commit().await;
            }
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            drop(runtime.spawn(cleanup));
        }
    }
}

/// Opens (or creates) the staging file at `start` bytes, discarding anything a crash left
/// beyond the recorded offset.
async fn open_staged(path: &std::path::Path, start: u64) -> Result<tokio::fs::File, Problem> {
    if let Some(dir) = path.parent()
        && let Err(error) = tokio::fs::create_dir_all(dir).await
    {
        return Err(Problem::internal(&error));
    }
    let file = match tokio::fs::OpenOptions::new().write(true).open(path).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
            .await
            .map_err(|error| Problem::internal(&error))?,
        Err(error) => return Err(Problem::internal(&error)),
    };
    file.set_len(start)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let mut file = file;
    tokio::io::AsyncSeekExt::seek(&mut file, std::io::SeekFrom::Start(start))
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(file)
}

/// Cuts the staging file back to `offset`, so bytes this request did not acknowledge do
/// not count.
async fn truncate(path: &std::path::Path, offset: u64) {
    match tokio::fs::OpenOptions::new().write(true).open(path).await {
        Ok(file) => {
            if let Err(error) = file.set_len(offset).await {
                tracing::warn!(path = %path.display(), %error, "could not truncate a staging file");
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not open a staging file");
        }
    }
}

/// Whether the request carries the append media type.
fn is_partial_upload(headers: &HeaderMap) -> bool {
    header(headers, &CONTENT_TYPE).is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|essence| essence.trim().eq_ignore_ascii_case(PARTIAL_UPLOAD))
    })
}

/// Whether the request asks to complete the upload.
fn complete_requested(headers: &HeaderMap) -> Result<bool, Problem> {
    match header(headers, &UPLOAD_COMPLETE).as_deref() {
        None | Some("?0") => Ok(false),
        Some("?1") => Ok(true),
        Some(other) => Err(Problem::validation([stube_sdk::problem::FieldError::new(
            "/upload-complete",
            format!("expected `?0` or `?1`, got `{other}`"),
        )])),
    }
}

fn header(headers: &HeaderMap, name: &http::header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_owned())
}

fn number(value: i64) -> HeaderValue {
    HeaderValue::from_str(&value.to_string()).unwrap_or_else(|_| HeaderValue::from_static("0"))
}

fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

impl BlobStore {
    /// Moves `upload` from `offset` to `offset + appended` and adds `reserved` to its
    /// reservation, if it is still open at `offset`; `false` otherwise.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn set_offset(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
        from: i64,
        to: i64,
        appended_reserved: u64,
    ) -> Result<bool, BlobError> {
        let mut tx = self.begin(scope).await?;
        let moved = sqlx::query(
            "UPDATE core.uploads \
             SET \"offset\" = $4, reserved = reserved + $5, last_activity_at = now() \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 \
               AND state = 'open' AND \"offset\" = $6",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .bind(to)
        .bind(i64::try_from(appended_reserved).unwrap_or(i64::MAX))
        .bind(from)
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(moved.rows_affected() == 1)
    }
}
