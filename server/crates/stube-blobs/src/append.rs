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
use sha2::Digest as _;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::{
    AccountId, BlobError, CoreProblem, HouseholdId, Problem, RouteMeta, RouteSpec, ScopeLevel,
    TxScope,
};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::declare::{
    header_parameter, problem_response, required_header_parameter, response_with_headers,
    upload_id_parameter,
};
use crate::store::{BlobStore, Commit};
use crate::upload::{
    BlobUploadCompletion, IDEMPOTENCY_KEY, INCONSISTENT_UPLOAD_LENGTH, INTEROP, INTEROP_VERSION,
    UPLOAD_COMPLETE, UPLOAD_LIMIT, UPLOAD_OFFSET,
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
pub fn routes(handle: &BlobsApiHandle, max_size: u64) -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::PATCH,
            "/uploads/{upload_id}",
            any(append).layer(Extension(handle.clone())),
            append_operation(),
        )
        .with_components(components())
        .with_meta(
            RouteMeta::rest(&Method::PATCH)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_body_limit(usize::try_from(max_size).unwrap_or(usize::MAX))
                .streaming(),
        ),
    ]
}

/// The `OpenAPI` components of the append route.
fn components() -> Components {
    let mut components = Components::new();
    components.schemas.insert(
        "BlobUploadCompletion".to_owned(),
        BlobUploadCompletion::schema(),
    );
    components
}

const INTEROP_DESCRIPTION: &str = "The upload draft's interop version this server implements";

/// `PATCH /uploads/{upload_id}`: what the handler reads and answers.
fn append_operation() -> Operation {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.description = Some("The next bytes of the upload, starting at `Upload-Offset`".to_owned());
    body.content.insert(
        PARTIAL_UPLOAD.to_owned(),
        Content::new(Some(RefOr::T(Schema::Object(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
                .build(),
        ))))
        .into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("appendUpload"))
        .tag("uploads")
        .description(Some(
            "Appends bytes to an open upload at `Upload-Offset`, and completes it when the \
             request carries `Upload-Complete: ?1`. The content type must be \
             `application/partial-upload`. Completing answers `201` with the completion; \
             repeating a completion (same offset, `Upload-Complete: ?1`) replays it.",
        ))
        .parameter(upload_id_parameter())
        .parameter(required_header_parameter(
            "Upload-Offset",
            "The bytes the client believes are stored; a different value is `409`",
        ))
        .parameter(header_parameter(
            "Upload-Complete",
            "`?1` when this request carries the last bytes, else `?0` (default)",
        ))
        .parameter(header_parameter(
            "Stube-Blake3",
            "The content's BLAKE3 hash (64 lowercase hex characters) the upload must produce",
        ))
        .parameter(header_parameter(
            "Repr-Digest",
            "Optional expected digests of the whole content (`sha-256=:<base64>:`)",
        ))
        .parameter(header_parameter(
            "Content-Digest",
            "The SHA-256 digest of this request's body (`sha-256=:<base64>:`)",
        ))
        .parameter(header_parameter(
            "Idempotency-Key",
            "Replays the stored answer of an earlier append with the same key; a different request with the key is `422`",
        ))
        .parameter(header_parameter(
            "Upload-Draft-Interop-Version",
            INTEROP_DESCRIPTION,
        ))
        .request_body(Some(body))
        .response(
            "201",
            completion_response(),
        )
        .response(
            "204",
            response_with_headers(
                "The bytes are stored and the upload stays open",
                &[
                    ("Upload-Offset", "The bytes durably stored after this append"),
                    ("Upload-Complete", "`?0`"),
                    ("Upload-Limit", "`max-size=<bytes>, max-age=<seconds>`"),
                    ("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION),
                ],
            ),
        );
    append_problems(operation).build()
}

/// The problem responses of the append.
fn append_problems(operation: OperationBuilder) -> OperationBuilder {
    operation
        .response(
            "400",
            problem_response(
                "`validation`: a malformed `Upload-Complete`; `digest-mismatch`: a malformed or \
                 contradicted digest; `inconsistent-upload-length`: the body would pass \
                 `Upload-Length` or ends short of it (sent with `Upload-Complete: ?0`)",
            ),
        )
        .response(
            "403",
            problem_response("`forbidden`: the token lacks `core:write`"),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: an unknown, foreign, cancelled, failed or expired upload",
            ),
        )
        .response(
            "409",
            problem_response(
                "`mismatching-upload-offset`: `Upload-Offset` is missing or not the stored offset \
                 (the problem carries `expected-offset` and `provided-offset`); `conflict`: \
                 another append to the upload is running; `upload-completed`: the upload is \
                 finished and the request is not a replay of its completion",
            ),
        )
        .response(
            "413",
            problem_response("`payload-too-large`: the content would exceed the maximum size"),
        )
        .response(
            "415",
            problem_response(
                "`unsupported-media-type`: the content type is not `application/partial-upload`",
            ),
        )
        .response(
            "422",
            problem_response("`idempotency-key-reused`: the key belongs to a different append"),
        )
        .response(
            "507",
            problem_response("`insufficient-storage`: a quota level has no room for the bytes"),
        )
}

/// The `201` of a completing append: the completion JSON.
fn completion_response() -> stube_sdk::openapi::openapi::response::Response {
    let mut response = response_with_headers(
        "The upload is complete and its blob stored",
        &[
            ("Upload-Offset", "The upload's final size"),
            ("Upload-Complete", "`?1`"),
            ("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION),
        ],
    );
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "BlobUploadCompletion",
        ))))
        .into(),
    );
    response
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

/// The lock of one upload, released and forgotten however the request ends.
struct Held {
    household: HouseholdId,
    id: Uuid,
    lock: UploadLock,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Held {
    /// Takes the upload's lock without waiting, or `None` when another append holds it.
    fn try_take(household: HouseholdId, id: Uuid) -> Option<Self> {
        let lock = {
            let mut locks = locks()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(locks.entry((household, id)).or_default())
        };
        let guard = Arc::clone(&lock).try_lock_owned().ok()?;
        Some(Self {
            household,
            id,
            lock,
            guard: Some(guard),
        })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        drop(self.guard.take());
        // The map and this request are the only holders: nobody waits on it, so the
        // registry does not grow with every upload the server has ever seen.
        let mut locks = locks()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if Arc::strong_count(&self.lock) <= 2 {
            locks.remove(&(self.household, self.id));
        }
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
    let provided = provided_offset(&headers)?;
    let (want_blake3, want_sha256) = crate::upload::expectations(&headers)?;
    let content = crate::upload::content_digest(&headers);
    let replay = header(&headers, &IDEMPOTENCY_KEY).map(|key| Idem {
        fingerprint: fingerprint(&headers, id, provided, complete),
        key,
    });

    // One append per upload at a time; a second one answers 409 instead of interleaving.
    let Some(_held) = Held::try_take(scope.household(), id) else {
        return Err(Problem::core(CoreProblem::Conflict));
    };

    let Some(upload) = store
        .upload(&scope, account, id)
        .await
        .map_err(Problem::from)?
    else {
        return Err(not_found());
    };
    // A finished upload replays its completion response, or refuses anything else.
    if upload.state == "complete" {
        if complete && provided == upload.offset {
            return Ok(replay_completion(&upload));
        }
        return Err(crate::upload::upload_completed());
    }
    if expired(store, &upload) {
        return Err(not_found());
    }
    if upload.state != "open" {
        return Err(not_found());
    }
    if let Some(idem) = &replay
        && upload.last_idem_key.as_deref() == Some(idem.key.as_str())
    {
        if upload.last_fp.as_deref() != Some(idem.fingerprint.as_slice()) {
            return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
        }
        return Ok(replay_response(&upload));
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

    store
        .remember_expectations(&scope, account, upload.id, want_blake3, want_sha256)
        .await
        .map_err(|error| match error {
            BlobError::DigestMismatch => crate::upload::digest_mismatch(),
            other => Problem::from(other),
        })?;
    let household = scope.household();
    let path = crate::staging::staging_path(store.backend().staging_dir(), household, id);
    append_locked(
        store, &scope, account, &upload, &path, provided, complete, content, replay, body,
    )
    .await
}

/// Whether an incomplete upload has been idle past its expiry.
fn expired(store: &BlobStore, upload: &crate::upload::Upload) -> bool {
    upload.state != "complete"
        && time::OffsetDateTime::now_utc() - upload.last_activity_at
            >= time::Duration::try_from(store.settings().upload_expiry)
                .unwrap_or(time::Duration::MAX)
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
    content: Option<[u8; 32]>,
    replay: Option<Idem>,
    body: Body,
) -> Result<Response, Problem> {
    let appended = append_body(
        store,
        scope,
        account,
        upload,
        path,
        provided,
        complete,
        content,
        replay.as_ref(),
        body,
    )
    .await?;
    let offset = provided.saturating_add(i64::try_from(appended).unwrap_or(i64::MAX));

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
    complete_upload(
        store,
        scope,
        account,
        upload.id,
        path,
        offset,
        upload,
        replay.as_ref(),
    )
    .await
}

/// Writes the body after `offset`, enforces the declared length, the size limit and the
/// quota, and moves the recorded offset once the bytes are durable.
#[expect(clippy::too_many_arguments, reason = "the pieces of one request")]
async fn append_body(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    upload: &crate::upload::Upload,
    path: &std::path::Path,
    offset: i64,
    complete: bool,
    content: Option<[u8; 32]>,
    replay: Option<&Idem>,
    body: Body,
) -> Result<u64, Problem> {
    let start = u64::try_from(offset).unwrap_or(0);
    let mut body_digest = sha2::Sha256::new();
    let max = store.settings().max_size;
    let mut file = open_staged(path, start).await?;
    // Only an unknown length reserves per append; a declared one was reserved at creation.
    let mut quota = Quota::new(
        store.clone(),
        scope.household(),
        account,
        start,
        upload.length.is_none(),
    );
    let mut written = 0u64;
    let mut body = body.into_data_stream();
    while let Some(chunk) = body.next().await {
        let chunk = match chunk {
            Ok(chunk) if chunk.is_empty() => continue,
            Ok(chunk) => chunk,
            Err(error) => {
                rollback(&mut file, path, start, &mut quota).await;
                return Err(Problem::internal(&error));
            }
        };
        let total = start
            .saturating_add(written)
            .saturating_add(chunk.len() as u64);
        if total > max {
            rollback(&mut file, path, start, &mut quota).await;
            return Err(Problem::core(CoreProblem::PayloadTooLarge));
        }
        if upload
            .length
            .is_some_and(|length| total > length.unsigned_abs())
        {
            rollback(&mut file, path, start, &mut quota).await;
            return Err(inconsistent());
        }
        // The reservation is this request's own, not the upload's running offset.
        let request_total = written.saturating_add(chunk.len() as u64);
        if let Err(error) = quota.grow_to(request_total).await {
            rollback(&mut file, path, start, &mut quota).await;
            return Err(Problem::from(error));
        }
        body_digest.update(&chunk);
        if let Err(error) = file.write_all(&chunk).await {
            rollback(&mut file, path, start, &mut quota).await;
            return Err(Problem::internal(&error));
        }
        written = written.saturating_add(chunk.len() as u64);
    }
    // `Content-Digest` protects this request's body; a mismatch never advances the offset.
    let body_digest: [u8; 32] = body_digest.finalize().into();
    if content.is_some_and(|digest| digest != body_digest) {
        rollback(&mut file, path, start, &mut quota).await;
        return Err(crate::upload::digest_mismatch());
    }
    // A short body may not complete an upload whose length it declared.
    let end = start.saturating_add(written);
    if complete
        && upload
            .length
            .is_some_and(|length| end != length.unsigned_abs())
    {
        rollback(&mut file, path, start, &mut quota).await;
        return Err(inconsistent());
    }
    // `flush` is what surfaces a write Tokio accepted but the OS refused; `sync_data`
    // then makes the acknowledged bytes durable.
    if let Err(error) = file.flush().await {
        rollback(&mut file, path, start, &mut quota).await;
        return Err(Problem::internal(&error));
    }
    if let Err(error) = file.sync_data().await {
        rollback(&mut file, path, start, &mut quota).await;
        return Err(Problem::internal(&error));
    }
    if let Some(dir) = path.parent() {
        match tokio::fs::File::open(dir).await {
            Ok(dir) => {
                if let Err(error) = dir.sync_all().await {
                    tracing::warn!(path = %path.display(), %error, "could not sync a staging directory");
                }
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "could not open a staging directory");
            }
        }
    }
    drop(file);
    commit_offset(
        store, scope, account, upload.id, offset, end, written, &mut quota, replay,
    )
    .await?;
    Ok(written)
}

/// Transfers the bytes written to the row and records the new offset.
///
/// The reservation is disarmed first: if the update's outcome is unknown, releasing could
/// subtract bytes the row already holds, and scrub reconciles what nobody owns.
#[expect(clippy::too_many_arguments, reason = "the pieces of one append")]
async fn commit_offset(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    id: Uuid,
    from: i64,
    to: u64,
    written: u64,
    quota: &mut Quota,
    replay: Option<&Idem>,
) -> Result<(), Problem> {
    // Only the bytes written are transferred; the step's spare capacity goes back before
    // another write could see it as taken.
    quota.shrink_to(written).await;
    let held = quota.reserved();
    quota.keep();
    match store
        .set_offset(
            scope,
            account,
            id,
            from,
            i64::try_from(to).unwrap_or(i64::MAX),
            held,
            replay,
        )
        .await
    {
        Ok(true) => Ok(()),
        Ok(false) => {
            rollback_quota(held, store, scope, account).await;
            Err(Problem::core(CoreProblem::Conflict))
        }
        Err(error) => {
            tracing::error!(%error, "could not record an append's offset");
            Err(Problem::from(error))
        }
    }
}

/// Cuts the staging file back to `start` through the open handle (draining pending writes
/// first) and gives this request's reservation back.
async fn rollback(
    file: &mut tokio::fs::File,
    path: &std::path::Path,
    start: u64,
    quota: &mut Quota,
) {
    let _ = file.flush().await;
    if let Err(error) = file.set_len(start).await {
        tracing::warn!(path = %path.display(), %error, "could not truncate a staging file");
    }
    quota.release().await;
}

/// Gives back `bytes` in a fresh transaction, logging a failure scrub will reconcile.
async fn rollback_quota(bytes: u64, store: &BlobStore, scope: &TxScope, account: AccountId) {
    let result = async {
        let mut tx = store.begin(scope).await?;
        crate::usage::unreserve(tx.conn(), scope.household(), Some(account), bytes).await?;
        tx.commit().await.map_err(crate::store::problem)
    };
    if let Err(error) = result.await {
        tracing::warn!(bytes, %error, "could not give back an append's reservation");
    }
}

/// Completes the upload from its staged file: publishes the blob, then records the
/// result. The reservation the row holds is released with that record.
#[expect(clippy::too_many_arguments, reason = "the pieces of one completion")]
async fn complete_upload(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    id: Uuid,
    path: &std::path::Path,
    offset: i64,
    upload: &crate::upload::Upload,
    replay: Option<&Idem>,
) -> Result<Response, Problem> {
    if !store
        .begin_commit(scope, account, id)
        .await
        .map_err(Problem::from)?
    {
        return Err(not_found());
    }
    let staged = match crate::staging::staged_file(path.to_path_buf()).await {
        Ok(staged) => staged,
        Err(error) => {
            // Nothing was published yet, so the upload can be completed again once the
            // staging file is readable; the row stays `committing` until then.
            return Err(Problem::internal(&error));
        }
    };
    let (want_blake3, want_sha256) = store
        .expectations_of(scope, account, id)
        .await
        .map_err(Problem::from)?;
    let digest_matches = want_blake3.is_none_or(|hash| hash == staged.digests.blake3)
        && want_sha256.is_none_or(|sha| sha == staged.digests.sha256);
    if !digest_matches {
        let problem = crate::upload::digest_mismatch();
        // The bytes go with the reservation: a failed upload never publishes, and a
        // staging file left behind would let a caller exceed the quota it was admitted
        // under. A delete that fails keeps the reservation, so the bytes stay accounted.
        match tokio::fs::remove_file(path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(Problem::internal(&error));
            }
            _ => {}
        }
        store
            .mark_failed(scope, account, id, &crate::upload::failure(&problem, None))
            .await
            .map_err(Problem::from)?;
        return Err(problem);
    }
    let size = staged.len;
    let meta = store
        .commit(Commit {
            household: scope.household(),
            account: Some(account),
            staged: &staged,
            media_type: upload.media_type.as_deref(),
            // The row's reservation is released by `mark_complete`, not twice here.
            reserved: 0,
            upload: Some(id),
        })
        .await
        .map_err(Problem::from)?;
    // The same struct the single-request creation answers with, so both paths emit the
    // declared completion contract (an RFC 3339 `claim_expires_at`).
    let completion = BlobUploadCompletion {
        upload_id: id.to_string(),
        blake3: meta.hash.to_string(),
        sha256: base64::engine::general_purpose::STANDARD.encode(meta.sha256),
        size,
        media_type: upload.media_type.clone(),
        claim_expires_at: store
            .claim_expiry(scope, account, &meta.hash)
            .await
            .map_err(Problem::from)?
            .unwrap_or_else(time::OffsetDateTime::now_utc),
    };
    let completion =
        serde_json::to_value(&completion).map_err(|error| Problem::internal(&error))?;
    store
        .mark_complete(scope, account, id, &meta.hash, size, &completion, replay)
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

/// Quota held while an unknown-length append writes; a declared length was reserved at
/// creation.
struct Quota {
    store: BlobStore,
    household: HouseholdId,
    account: AccountId,
    /// Where the upload already is: the volume holds these bytes for it too.
    floor: u64,
    /// Still owned by this request; cleared once the row owns the reservation.
    active: bool,
    bytes: u64,
}

impl Quota {
    const fn new(
        store: BlobStore,
        household: HouseholdId,
        account: AccountId,
        floor: u64,
        active: bool,
    ) -> Self {
        Self {
            store,
            household,
            account,
            floor,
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
            // A smaller step is no help when the volume itself is the limit.
            Err(BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance,
            }) => Err(BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance,
            }),
            Err(BlobError::InsufficientStorage { .. }) if step > missing => {
                self.reserve(missing).await
            }
            other => other,
        }
    }

    async fn reserve(&mut self, bytes: u64) -> Result<(), BlobError> {
        // The upload's staged bytes plus this request's reservation must fit the volume.
        if self.floor.saturating_add(self.bytes).saturating_add(bytes)
            > self.store.settings().staging_available
        {
            return Err(BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance,
            });
        }
        let scope = TxScope::for_job(self.household, "core.blobs.append");
        let quotas = self.store.settings().quotas;
        let mut tx = self.store.begin(&scope).await?;
        crate::usage::reserve(tx.conn(), self.household, Some(self.account), bytes, quotas).await?;
        tx.commit().await.map_err(crate::store::problem)?;
        self.bytes = self.bytes.saturating_add(bytes);
        Ok(())
    }

    /// Gives back `bytes - keep`, so only what the body wrote moves to the row.
    async fn shrink_to(&mut self, keep: u64) {
        let Some(extra) = self.bytes.checked_sub(keep).filter(|&n| n > 0) else {
            return;
        };
        let scope = TxScope::for_job(self.household, "core.blobs.append");
        let result = async {
            let mut tx = self.store.begin(&scope).await?;
            crate::usage::unreserve(tx.conn(), self.household, Some(self.account), extra).await?;
            tx.commit().await.map_err(crate::store::problem)
        };
        match result.await {
            Ok(()) => self.bytes = keep,
            Err(error) => {
                tracing::warn!(%self.household, extra, %error, "could not shrink an append's reservation");
            }
        }
    }

    /// Gives back what this request reserved; the row's own reservation is untouched.
    async fn release(&mut self) {
        if self.bytes == 0 {
            self.active = false;
            return;
        }
        let scope = TxScope::for_job(self.household, "core.blobs.append");
        let result = async {
            let mut tx = self.store.begin(&scope).await?;
            crate::usage::unreserve(tx.conn(), self.household, Some(self.account), self.bytes)
                .await?;
            tx.commit().await.map_err(crate::store::problem)
        };
        // Only after the transaction committed does this request stop owning the bytes;
        // a failure stays in `bytes` so `Drop` retries it.
        if result.await.is_ok() {
            self.bytes = 0;
            self.active = false;
        }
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
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let len = file
        .metadata()
        .await
        .map_err(|error| Problem::internal(&error))?
        .len();
    // A shorter file than the acknowledged offset means the bytes are gone; refusing is
    // safer than zero-filling them.
    if len < start {
        return Err(Problem::internal(&std::io::Error::other(
            "the staging file is shorter than the recorded offset",
        )));
    }
    file.set_len(start)
        .await
        .map_err(|error| Problem::internal(&error))?;
    tokio::io::AsyncSeekExt::seek(&mut file, std::io::SeekFrom::Start(start))
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(file)
}

/// The `inconsistent-upload-length` answer the draft prescribes.
fn inconsistent() -> Problem {
    Problem::standard(
        INCONSISTENT_UPLOAD_LENGTH,
        StatusCode::BAD_REQUEST,
        "Inconsistent upload length",
    )
    .with_header(UPLOAD_COMPLETE, HeaderValue::from_static("?0"))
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

/// The request's `Upload-Offset`, which the draft requires.
fn provided_offset(headers: &HeaderMap) -> Result<i64, Problem> {
    let mismatching = || {
        Problem::standard(
            MISMATCHING_OFFSET,
            StatusCode::CONFLICT,
            "Mismatching upload offset",
        )
    };
    header(headers, &UPLOAD_OFFSET)
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(mismatching)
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
    /// Moves `upload` from `from` to `to` and adds `reserved` to its reservation, if it is
    /// still open at `from`; `false` otherwise.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails; the update may still have
    /// committed, so a caller must not release what it reserved on this error.
    #[expect(clippy::too_many_arguments, reason = "the pieces of one append")]
    pub(crate) async fn set_offset(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
        from: i64,
        to: i64,
        reserved: u64,
        replay: Option<&Idem>,
    ) -> Result<bool, BlobError> {
        let mut tx = self.begin(scope).await?;
        let moved = sqlx::query(
            "UPDATE core.uploads \
             SET \"offset\" = $4, reserved = reserved + $5, last_activity_at = now(), \
                 last_idem_key = coalesce($7, last_idem_key), last_fp = coalesce($8, last_fp), \
                 last_response = coalesce(jsonb_build_object('offset', $4), last_response) \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 \
               AND state = 'open' AND \"offset\" = $6",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .bind(to)
        .bind(i64::try_from(reserved).unwrap_or(i64::MAX))
        .bind(from)
        .bind(replay.map(|idem| idem.key.as_str()))
        .bind(replay.map(|idem| idem.fingerprint.as_slice()))
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(moved.rows_affected() == 1)
    }
}

/// A replayable append: its key and the fingerprint of the request that took it.
pub(crate) struct Idem {
    pub(crate) key: String,
    pub(crate) fingerprint: Vec<u8>,
}

/// The fingerprint of an append: what a retry must repeat, without the body (the digests
/// protect that).
fn fingerprint(headers: &HeaderMap, id: Uuid, offset: i64, complete: bool) -> Vec<u8> {
    let media_type = header(headers, &CONTENT_TYPE).unwrap_or_default();
    let canonical = format!(
        "PATCH\n/uploads/{id}\noffset={offset}\ncomplete={complete}\ncontent-type={media_type}"
    );
    let mut hasher = sha2::Sha256::new();
    hasher.update(canonical.as_bytes());
    hasher.finalize().to_vec()
}

/// The completion body of a finished upload.
fn replay_completion(upload: &crate::upload::Upload) -> Response {
    (
        StatusCode::CREATED,
        [
            (UPLOAD_OFFSET, number(upload.offset)),
            (UPLOAD_COMPLETE, HeaderValue::from_static("?1")),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        ],
        Json(legacy_claim_normalized(
            upload
                .last_response
                .clone()
                .unwrap_or(serde_json::Value::Null),
        )),
    )
        .into_response()
}

/// `completion` with a `claim_expires_at` that an earlier server stored as time's compact
/// tuple (`[year, ordinal, hour, minute, second, nanosecond, offset…]`) rewritten as RFC 3339.
/// Anything else, including a tuple that does not parse, is returned as it is.
fn legacy_claim_normalized(mut completion: serde_json::Value) -> serde_json::Value {
    let Some(claim) = completion.get_mut("claim_expires_at") else {
        return completion;
    };
    if !claim.is_array() {
        return completion;
    }
    if let Ok(parsed) = serde_json::from_value::<time::OffsetDateTime>(claim.clone())
        && let Ok(text) = parsed.format(&time::format_description::well_known::Rfc3339)
    {
        *claim = serde_json::Value::String(text);
    }
    completion
}

/// The stored answer to an append that already happened.
fn replay_response(upload: &crate::upload::Upload) -> Response {
    let stored = upload.last_response.clone().unwrap_or_default();
    if upload.state == "complete" {
        return (
            StatusCode::CREATED,
            [
                (UPLOAD_COMPLETE, HeaderValue::from_static("?1")),
                (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
            ],
            Json(stored),
        )
            .into_response();
    }
    let offset = stored["offset"].as_i64().unwrap_or(upload.offset);
    (
        StatusCode::NO_CONTENT,
        [
            (UPLOAD_OFFSET, number(offset)),
            (UPLOAD_COMPLETE, HeaderValue::from_static("?0")),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        ],
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use object_store::memory::InMemory;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;

    use super::*;
    use crate::backend::Backend;
    use crate::store::StoreSettings;
    use crate::usage::DefaultQuotas;

    /// A store whose staging volume reports `available` free bytes.
    async fn store(available: u64) -> (TestDb, BlobStore, HouseholdId, tempfile::TempDir) {
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[stube_db::core_migrations(), crate::migrations()],
        )
        .await
        .unwrap();
        let household = Households::new(test_db.db().clone())
            .create("H")
            .await
            .unwrap()
            .id;
        let staging = tempfile::tempdir().unwrap();
        let store = BlobStore::new(
            test_db.db().clone(),
            Backend::from_parts(Arc::new(InMemory::new()), staging.path().to_owned())
                .with_available_space(available),
            StoreSettings {
                max_size: 1 << 30,
                claim_ttl: std::time::Duration::from_secs(86_400),
                upload_expiry: std::time::Duration::from_secs(86_400),
                staging_available: u64::MAX,
                quotas: DefaultQuotas {
                    household: crate::config::Quota::Unlimited,
                    account: crate::config::Quota::Unlimited,
                },
            },
        );
        (test_db, store, household, staging)
    }

    #[tokio::test]
    async fn an_append_past_the_staging_volume_keeps_the_step_from_masking_it() {
        let (_db, store, household, _staging) = store(150).await;
        // The upload already holds 100 bytes; 60 more would not fit.
        let mut quota = Quota::new(store, household, AccountId::new(), 100, true);

        let error = quota.grow_to(60).await.unwrap_err();

        assert_eq!(
            error,
            BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance
            }
        );
    }

    #[test]
    fn a_legacy_tuple_claim_is_rewritten_as_rfc_3339_and_anything_else_is_kept() {
        let legacy = serde_json::json!({
            "size": 5,
            "claim_expires_at": [2026, 348, 14, 51, 15, 481_361_000, 0, 0, 0],
        });
        let current = serde_json::json!({"claim_expires_at": "2026-12-14T14:51:15.481361Z"});
        let unparsable = serde_json::json!({"claim_expires_at": [1, 2]});

        assert_eq!(
            legacy_claim_normalized(legacy)["claim_expires_at"],
            "2026-12-14T14:51:15.481361Z"
        );
        assert_eq!(legacy_claim_normalized(current.clone()), current);
        assert_eq!(legacy_claim_normalized(unparsable.clone()), unparsable);
        assert_eq!(
            legacy_claim_normalized(serde_json::Value::Null),
            serde_json::Value::Null
        );
    }

    fn append_route() -> RouteSpec {
        routes(&BlobsApiHandle::default(), 1 << 20).remove(0)
    }

    fn is_problem(response: &serde_json::Value) -> bool {
        response["content"]["application/problem+json"]["schema"]["$ref"]
            == "#/components/schemas/Problem"
    }

    #[test]
    fn append_operation_declares_partial_upload_body_and_completion() {
        let route = append_route();
        let op = serde_json::to_value(&route.op).unwrap();
        let schemas = serde_json::to_value(&route.components.schemas).unwrap();

        let parameters = op["parameters"].as_array().unwrap();
        let find = |name: &str| parameters.iter().find(|p| p["name"] == name).unwrap();
        assert_eq!(find("upload_id")["in"], "path");
        assert_eq!(find("upload_id")["required"], true);
        assert_eq!(find("Upload-Offset")["required"], true);
        for name in [
            "Upload-Complete",
            "Stube-Blake3",
            "Repr-Digest",
            "Content-Digest",
            "Idempotency-Key",
            "Upload-Draft-Interop-Version",
        ] {
            assert_eq!(find(name)["in"], "header", "{name}");
            assert_eq!(find(name)["required"], false, "{name}");
        }

        let body = &op["requestBody"];
        assert_eq!(body["required"], true);
        let media = body["content"].as_object().unwrap();
        assert_eq!(
            media.keys().collect::<Vec<_>>(),
            ["application/partial-upload"]
        );
        assert_eq!(
            media["application/partial-upload"]["schema"],
            serde_json::json!({"type": "string", "format": "binary"})
        );

        let created = &op["responses"]["201"];
        assert_eq!(
            created["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/BlobUploadCompletion"
        );
        let no_content = &op["responses"]["204"];
        assert!(no_content.get("content").is_none(), "{no_content}");
        let mut names: Vec<_> = no_content["headers"].as_object().unwrap().keys().collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "Upload-Complete",
                "Upload-Draft-Interop-Version",
                "Upload-Limit",
                "Upload-Offset"
            ]
        );
        for status in ["400", "403", "404", "409", "413", "415", "422", "507"] {
            assert!(is_problem(&op["responses"][status]), "{status}");
        }

        let completion = &schemas["BlobUploadCompletion"];
        let mut required: Vec<_> = completion["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        required.sort_unstable();
        assert_eq!(
            required,
            ["blake3", "claim_expires_at", "sha256", "size", "upload_id"]
        );
        let properties = &completion["properties"];
        assert_eq!(properties["blake3"]["pattern"], "^[0-9a-f]{64}$");
        assert_eq!(properties["claim_expires_at"]["format"], "date-time");
        assert_eq!(properties["size"]["type"], "integer");
        assert_eq!(
            properties["media_type"]["type"],
            serde_json::json!(["string", "null"])
        );
        assert_eq!(properties["sha256"]["type"], "string");
        assert_eq!(properties["upload_id"]["type"], "string");
    }
}
