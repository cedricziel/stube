//! Resumable uploads (design decision 7): creation, and the idempotency upload routes
//! implement themselves rather than through the gateway.
//!
//! An upload belongs to the account that created it in its household. Creation reserves
//! the declared length, or nothing when the length is unknown, and either leaves the
//! upload `open` for appends or stores the whole body in one request and answers with
//! the completion result.

use std::collections::BTreeMap;

use futures_util::StreamExt;

use axum::body::Body;
use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::{Extension, Json};
use base64::Engine as _;
use http::header::{
    ALLOW, CACHE_CONTROL, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, LOCATION,
};
use http::{Method, StatusCode};
use serde::Serialize;
use sha2::Digest as _;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::ToSchema;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::problem::FieldError;
use stube_sdk::{
    AccountId, BlobHash, CoreProblem, HouseholdId, Problem, RouteMeta, RouteSpec, ScopeLevel,
    TxScope, UPLOAD_SCOPE,
};
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::declare::{
    header_parameter, problem_response, response_with_headers, upload_id_parameter,
};
use crate::reservation::Reservation;
use crate::staging::staging_path;
use crate::store::BlobStore;

/// The draft's interop version this server implements.
pub const INTEROP_VERSION: &str = "11";
/// The IANA problem type the draft gives a body that contradicts `Upload-Length`.
pub const INCONSISTENT_UPLOAD_LENGTH: &str =
    "https://iana.org/assignments/http-problem-types#inconsistent-upload-length";
/// `Upload-Draft-Interop-Version`.
pub const INTEROP: HeaderName = HeaderName::from_static("upload-draft-interop-version");
/// `Upload-Complete`: `?1` once the upload holds its whole content.
pub const UPLOAD_COMPLETE: HeaderName = HeaderName::from_static("upload-complete");
/// `Upload-Length`: the declared total, when the client knows it.
pub const UPLOAD_LENGTH: HeaderName = HeaderName::from_static("upload-length");
/// `Upload-Offset`: the bytes durably stored.
pub const UPLOAD_OFFSET: HeaderName = HeaderName::from_static("upload-offset");
/// `Upload-Limit`: what the server accepts.
pub const UPLOAD_LIMIT: HeaderName = HeaderName::from_static("upload-limit");
/// `Idempotency-Key`, which upload routes handle themselves.
pub const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");
/// `Stube-Blake3`, the content hash a client expects the upload to produce.
pub const STUBE_BLAKE3: HeaderName = HeaderName::from_static("stube-blake3");
/// `Repr-Digest`, the representation digests the client expects.
pub const REPR_DIGEST: HeaderName = HeaderName::from_static("repr-digest");
/// `Content-Digest`, the digest of this request's body.
pub const CONTENT_DIGEST: HeaderName = HeaderName::from_static("content-digest");

/// The upload creation routes, and the `OPTIONS` that advertises them.
#[must_use]
pub fn routes(handle: &BlobsApiHandle, max_size: u64) -> Vec<RouteSpec> {
    let create_op = create_operation();
    let options_op = options_operation();
    let head_op = head_operation();
    let cancel_op = cancel_operation();
    vec![
        RouteSpec::new(
            1,
            Method::HEAD,
            "/uploads/{upload_id}",
            any(head).layer(Extension(handle.clone())),
            head_op,
        )
        .with_meta(
            RouteMeta::rest(&Method::HEAD)
                .with_scope(ScopeLevel::ExtraOnly)
                .streaming(),
        ),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/uploads/{upload_id}",
            any(cancel).layer(Extension(handle.clone())),
            cancel_op,
        )
        .with_meta(
            RouteMeta::rest(&Method::DELETE)
                .with_scope(ScopeLevel::ExtraOnly)
                .streaming(),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/uploads",
            any(create).layer(Extension(handle.clone())),
            create_op,
        )
        // The scope is checked in the handler, after the household extractor: a token
        // bound to no household is `household-required`, not `forbidden`.
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_body_limit(usize::try_from(max_size).unwrap_or(usize::MAX))
                .streaming(),
        ),
        RouteSpec::new(
            1,
            Method::OPTIONS,
            "/uploads",
            any(options).layer(Extension(handle.clone())),
            options_op,
        )
        // A capability advertisement: no credential and no household is needed.
        .with_meta(
            RouteMeta::rest(&Method::OPTIONS)
                .with_scope(ScopeLevel::ExtraOnly)
                .streaming(),
        ),
    ]
}

const INTEROP_DESCRIPTION: &str = "The upload draft's interop version this server implements";

/// `POST /uploads`: what the handler reads and answers.
fn create_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut operation = OperationBuilder::new()
        .operation_id(Some("createUpload"))
        .tag("uploads")
        .description(Some(
            "Creates a resumable upload. The request body is empty and the upload stays open for \
             appends; a client that sends the whole content here with `Upload-Complete: ?1` gets \
             `201` with the completion as `application/json` (see `appendUpload`), and the \
             `Content-Type` header names the media type. The Dart client always creates with an \
             empty body. `Stube-Blake3` alone is enough to verify the content; `Repr-Digest` \
             (`sha-256=:<base64>:`) adds the draft's digest.",
        ));
    for (name, description) in [
        (
            "Upload-Length",
            "The total byte length, when known; at most the server's maximum size",
        ),
        (
            "Upload-Complete",
            "`?1` when the request carries the whole content, else `?0` (default)",
        ),
        (
            "Stube-Blake3",
            "The content's BLAKE3 hash (64 lowercase hex characters) the upload must produce",
        ),
        (
            "Repr-Digest",
            "Optional expected digests (`sha-256=:<base64>:`); BLAKE3 alone is enough",
        ),
        (
            "Idempotency-Key",
            "Replays the stored creation of an earlier request with the same key; a different request with the key is `422`",
        ),
        ("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION),
    ] {
        operation = operation.parameter(header_parameter(name, description));
    }
    operation
        .response(
            "201",
            response_with_headers(
                "The upload exists; `Location` names it. Without `Upload-Complete: ?1` the body is \
                 empty; a single-request creation answers with the completion JSON",
                &[
                    ("Location", "The upload's path, `/api/v1/uploads/{upload_id}`"),
                    ("Upload-Offset", "The bytes stored so far, `0` for a new upload"),
                    ("Upload-Complete", "`?0` while the upload is open, `?1` once it holds its content"),
                    ("Upload-Limit", "`max-size=<bytes>, max-age=<seconds>`"),
                    ("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION),
                ],
            ),
        )
        .response(
            "400",
            problem_response(
                "`validation`: a malformed `Upload-Complete` or `Upload-Length`; `digest-mismatch`: \
                 a malformed `Stube-Blake3` or content that contradicts a digest; \
                 `inconsistent-upload-length`: a body that is not `Upload-Length` bytes long",
            ),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: the token lacks `core:upload` or the principal has no account",
            ),
        )
        .response(
            "404",
            problem_response("`not-found`: a cancel won the race against a single-request upload"),
        )
        .response(
            "413",
            problem_response("`payload-too-large`: the length or the body exceeds the maximum size"),
        )
        .response(
            "422",
            problem_response("`idempotency-key-reused`: the key belongs to a different creation"),
        )
        .response(
            "507",
            problem_response("`insufficient-storage`: a quota level has no room for the upload"),
        )
        .build()
}

/// `OPTIONS /uploads`: the capability advertisement.
fn options_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("uploadOptions"))
        .tag("uploads")
        .response(
            "200",
            response_with_headers(
                "What a client may create; no credential is needed",
                &[
                    ("Allow", "`POST, OPTIONS`"),
                    ("Upload-Limit", "`max-size=<bytes>, max-age=<seconds>`"),
                    ("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION),
                ],
            ),
        )
        .build()
}

/// `HEAD /uploads/{upload_id}`: the durable offset.
fn head_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("headUpload"))
        .tag("uploads")
        .parameter(upload_id_parameter())
        .response(
            "204",
            response_with_headers(
                "The upload's state, to resume from `Upload-Offset`",
                &[
                    ("Upload-Offset", "The bytes durably stored"),
                    ("Upload-Complete", "`?1` once the upload holds its whole content, else `?0`"),
                    ("Upload-Limit", "`max-size=<bytes>, max-age=<seconds>`; the age counts down"),
                    ("Upload-Length", "The declared total, or the final size of a complete upload; absent when unknown"),
                    ("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION),
                    ("Cache-Control", "`no-store`"),
                ],
            ),
        )
        .response(
            "403",
            problem_response("`forbidden`: the token lacks `core:read`"),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: an unknown, foreign, cancelled, failed or expired upload",
            ),
        )
        .build()
}

/// `DELETE /uploads/{upload_id}`: drops the staged bytes.
fn cancel_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("cancelUpload"))
        .tag("uploads")
        .parameter(upload_id_parameter())
        .response(
            "204",
            response_with_headers(
                "The upload is cancelled and its reservation released",
                &[("Upload-Draft-Interop-Version", INTEROP_DESCRIPTION)],
            ),
        )
        .response(
            "403",
            problem_response("`forbidden`: the token lacks `core:upload`"),
        )
        .response(
            "404",
            problem_response("`not-found`: an unknown or foreign upload, or one already finished"),
        )
        .build()
}

/// The `OPTIONS /uploads` answer: what a client may create.
async fn options(Extension(handle): Extension<BlobsApiHandle>) -> Response {
    let store = match handle.get() {
        Ok(store) => store,
        Err(problem) => return problem.into_response(),
    };
    (
        StatusCode::OK,
        [
            (UPLOAD_LIMIT, limit(store, None)),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
            (ALLOW, HeaderValue::from_static("POST, OPTIONS")),
        ],
    )
        .into_response()
}

/// One upload, as the routes read it from `core.uploads`.
#[derive(Debug, Clone)]
pub struct Upload {
    /// The upload's UUID, also in its `Location`.
    pub id: Uuid,
    /// `open`, `committing`, `complete`, `failed`, `cancelled` or `expired`.
    pub state: String,
    /// The declared total, when the client gave one.
    pub length: Option<i64>,
    /// The bytes durably stored.
    pub offset: i64,
    /// The bytes reserved for it at the quota levels.
    pub reserved: i64,
    /// The client's media type.
    pub media_type: Option<String>,
    /// The blob it completed to.
    pub result: Option<BlobHash>,
    /// The stored answer, for an idempotent retry.
    pub last_response: Option<serde_json::Value>,
    /// When the upload last moved; its expiry counts from here.
    pub last_activity_at: time::OffsetDateTime,
    /// The last append's `Idempotency-Key`, for a replay.
    pub last_idem_key: Option<String>,
    /// The last append's fingerprint.
    pub last_fp: Option<Vec<u8>>,
}

/// An upload's expected digests: BLAKE3 and SHA-256.
type ExpectRow = (Option<Vec<u8>>, Option<Vec<u8>>);

/// An upload row with its creation fingerprint.
type KeyedRow = (
    Uuid,
    String,
    Option<i64>,
    i64,
    i64,
    Option<String>,
    Option<Vec<u8>>,
    Option<serde_json::Value>,
    time::OffsetDateTime,
    Option<String>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
);

/// One upload row, by the fields the routes read.
type UploadRow = (
    Uuid,
    String,
    Option<i64>,
    i64,
    i64,
    Option<String>,
    Option<Vec<u8>>,
    Option<serde_json::Value>,
    time::OffsetDateTime,
    Option<String>,
    Option<Vec<u8>>,
);

impl BlobStore {
    /// The upload `id` of `account` in `scope`'s household, if there is one.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub async fn upload(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
    ) -> Result<Option<Upload>, stube_sdk::BlobError> {
        let mut tx = self.begin(scope).await?;
        let row: Option<UploadRow> = sqlx::query_as(
            "SELECT id, state, length, \"offset\", reserved, media_type, result_hash, \
                    last_response, last_activity_at, last_idem_key, last_fp \
             FROM core.uploads \
             WHERE household_id = $1 AND id = $2 AND account_id = $3",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(row.map(Upload::from))
    }
}

impl From<UploadRow> for Upload {
    fn from(
        (
            id,
            state,
            length,
            offset,
            reserved,
            media_type,
            result,
            last_response,
            last_activity_at,
            last_idem_key,
            last_fp,
        ): UploadRow,
    ) -> Self {
        Self {
            id,
            state,
            length,
            offset,
            reserved,
            media_type,
            result: result
                .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
                .map(BlobHash::from_bytes),
            last_response,
            last_activity_at,
            last_idem_key,
            last_fp,
        }
    }
}

/// The client's creation request.
pub(crate) struct Creation {
    pub(crate) complete: bool,
    pub(crate) length: Option<u64>,
    pub(crate) media_type: Option<String>,
    pub(crate) idempotency: Option<String>,
}

/// Creates an upload, or completes a single-request one.
pub(crate) async fn create(
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    if !principal.scopes().has(UPLOAD_SCOPE) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let store = handle.get()?;
    let account = principal.account_id().ok_or_else(|| {
        Problem::core(CoreProblem::Forbidden).with_detail("an upload belongs to an account")
    })?;
    let scope = TxScope::from_principal(&principal)?;
    let creation = Creation::parse(&headers)?;
    let (want_blake3, want_sha256) = expectations(&headers)?;
    let max = store.settings().max_size;
    if creation.length.is_some_and(|length| length > max) {
        return Err(Problem::core(CoreProblem::PayloadTooLarge));
    }
    let client = principal
        .client_id()
        .map_or("", stube_sdk::ClientId::as_str);
    let fingerprint = fingerprint(&headers, &creation);
    if let Some(key) = &creation.idempotency
        && let Some((upload, stored)) = store
            .upload_by_key(&scope, account, client, key)
            .await
            .map_err(Problem::from)?
    {
        if stored != fingerprint {
            return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
        }
        return Ok(existing(store, &upload));
    }
    // Before any bytes are sent that could not be stored.
    store.check_storage().await.map_err(Problem::from)?;

    // A single-request upload never persists between requests, so its staging
    // reservation is the one that counts; a resumable one holds its declared length.
    let reserved = if creation.complete {
        0
    } else {
        creation.length.unwrap_or(0)
    };
    let upload = match store
        .insert_upload(&scope, account, client, &creation, reserved, &fingerprint)
        .await
        .map_err(Problem::from)?
    {
        Inserted::Fresh(upload) => upload,
        Inserted::Existing(upload, stored) => {
            if stored != fingerprint {
                return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
            }
            return Ok(existing(store, &upload));
        }
    };

    if let Err(error) = store
        .remember_expectations(&scope, account, upload.id, want_blake3, want_sha256)
        .await
    {
        return match error {
            stube_sdk::BlobError::DigestMismatch => Err(digest_mismatch()),
            other => Err(Problem::from(other)),
        };
    }

    if creation.complete {
        return complete_single(
            store,
            &scope,
            account,
            upload,
            creation.length,
            want_blake3,
            want_sha256,
            body,
            creation.media_type,
        )
        .await;
    }
    Ok((
        StatusCode::CREATED,
        [
            (LOCATION, location(upload.id)),
            (UPLOAD_COMPLETE, HeaderValue::from_static("?0")),
            (UPLOAD_OFFSET, HeaderValue::from_static("0")),
            (UPLOAD_LIMIT, limit(store, creation.length)),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        ],
    )
        .into_response())
}

/// The stored answer to a creation that already happened.
fn existing(store: &BlobStore, upload: &Upload) -> Response {
    if upload.state == "failed" {
        // The retry gets the failure the first attempt caused, also when it was a quota
        // refusal rather than a length mismatch.
        let stored = upload.last_response.clone().unwrap_or_default();
        let status = stored["status"]
            .as_u64()
            .and_then(|status| u16::try_from(status).ok())
            .and_then(|status| StatusCode::from_u16(status).ok())
            .unwrap_or(StatusCode::BAD_REQUEST);
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Some(complete) = stored["upload_complete"].as_str()
            && let Ok(value) = HeaderValue::from_str(complete)
        {
            headers.insert(UPLOAD_COMPLETE, value);
        }
        let body = stored
            .get("problem")
            .cloned()
            .unwrap_or(serde_json::Value::Null)
            .to_string();
        return (status, headers, body).into_response();
    }
    if upload.state == "complete" {
        let stored = legacy_claim_normalized(
            upload
                .last_response
                .clone()
                .unwrap_or(serde_json::Value::Null),
        );
        return (
            StatusCode::CREATED,
            [
                (LOCATION, location(upload.id)),
                (UPLOAD_COMPLETE, HeaderValue::from_static("?1")),
                (
                    UPLOAD_OFFSET,
                    HeaderValue::from_str(&upload.offset.to_string())
                        .unwrap_or_else(|_| HeaderValue::from_static("0")),
                ),
                (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
            ],
            Json(stored),
        )
            .into_response();
    }
    (
        StatusCode::CREATED,
        [
            (LOCATION, location(upload.id)),
            (UPLOAD_COMPLETE, HeaderValue::from_static("?0")),
            (
                UPLOAD_OFFSET,
                HeaderValue::from_str(&upload.offset.to_string())
                    .unwrap_or_else(|_| HeaderValue::from_static("0")),
            ),
            (
                UPLOAD_LIMIT,
                limit(store, upload.length.map(i64::unsigned_abs)),
            ),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        ],
    )
        .into_response()
}

/// `HEAD /uploads/{upload_id}`: the durable offset and what is still allowed.
pub(crate) async fn head(
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Path(upload_id): Path<String>,
) -> Result<Response, Problem> {
    if !principal.scopes().has("core:read") {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let store = handle.get()?;
    let id: Uuid = upload_id.parse().map_err(|_| not_found())?;
    let scope = TxScope::from_principal(&principal)?;
    let account = principal.account_id().ok_or_else(not_found)?;
    let Some(upload) = store
        .upload(&scope, account, id)
        .await
        .map_err(Problem::from)?
    else {
        return Err(not_found());
    };
    if !matches!(upload.state.as_str(), "open" | "committing" | "complete") {
        return Err(not_found());
    }
    // An upload idle past `upload_expiry` is gone even before the expiry job runs.
    let expired = upload.state != "complete"
        && time::OffsetDateTime::now_utc() - upload.last_activity_at
            >= time::Duration::try_from(store.settings().upload_expiry)
                .unwrap_or(time::Duration::MAX);
    if expired
        || store
            .drop_if_staging_lost(&scope, account, &upload)
            .await
            .map_err(Problem::from)?
    {
        return Err(not_found());
    }
    let mut headers = vec![
        (
            UPLOAD_OFFSET,
            HeaderValue::from_str(&upload.offset.to_string())
                .unwrap_or_else(|_| HeaderValue::from_static("0")),
        ),
        (
            UPLOAD_COMPLETE,
            HeaderValue::from_static(if upload.state == "complete" {
                "?1"
            } else {
                "?0"
            }),
        ),
        (UPLOAD_LIMIT, remaining(store, &upload)),
        (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        (CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    // A completed upload's length is its final size, declared or not.
    let length = upload.length.map(i64::unsigned_abs).or_else(|| {
        (upload.state == "complete").then(|| u64::try_from(upload.offset).unwrap_or(0))
    });
    if let Some(length) = length {
        headers.push((
            UPLOAD_LENGTH,
            HeaderValue::from_str(&length.to_string())
                .unwrap_or_else(|_| HeaderValue::from_static("0")),
        ));
    }
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        map.insert(name, value);
    }
    Ok((StatusCode::NO_CONTENT, map).into_response())
}

/// `DELETE /uploads/{upload_id}`: drops the staged bytes and the reservation.
async fn cancel(
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Path(upload_id): Path<String>,
) -> Result<Response, Problem> {
    if !principal.scopes().has(UPLOAD_SCOPE) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let store = handle.get()?;
    let id: Uuid = upload_id.parse().map_err(|_| not_found())?;
    let scope = TxScope::from_principal(&principal)?;
    let account = principal.account_id().ok_or_else(not_found)?;
    if !store
        .cancel_upload(&scope, account, id)
        .await
        .map_err(Problem::from)?
    {
        return Err(not_found());
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(INTEROP, HeaderValue::from_static(INTEROP_VERSION))],
    )
        .into_response())
}

/// The same 404 an unknown upload gets.
fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// The problem for any append to a finished upload other than replaying its completion.
pub(crate) fn upload_completed() -> Problem {
    Problem::module(
        "blobs",
        "upload-completed",
        StatusCode::CONFLICT,
        "Upload completed",
    )
}

/// The digest problem the draft gives a value that contradicts an earlier one.
pub(crate) fn digest_mismatch() -> Problem {
    Problem::module(
        "blobs",
        "digest-mismatch",
        StatusCode::BAD_REQUEST,
        "Digest mismatch",
    )
}

/// The content the client says this upload must produce: `Stube-Blake3` and the sha-256
/// member of `Repr-Digest`, if the request carries them.
pub(crate) fn expectations(
    headers: &HeaderMap,
) -> Result<(Option<BlobHash>, Option<[u8; 32]>), Problem> {
    let blake3 = match header(headers, &STUBE_BLAKE3) {
        None => None,
        Some(value) => Some(value.parse::<BlobHash>().map_err(|_| digest_mismatch())?),
    };
    Ok((blake3, sha256_member(headers.get(REPR_DIGEST))))
}

/// The sha-256 digest of this request's body from `Content-Digest`, if it carries one;
/// other algorithms are ignored.
pub(crate) fn content_digest(headers: &HeaderMap) -> Option<[u8; 32]> {
    sha256_member(headers.get(CONTENT_DIGEST))
}

/// The `sha-256` member of a structured digest field (`sha-256=:<base64>:`).
fn sha256_member(value: Option<&HeaderValue>) -> Option<[u8; 32]> {
    let value = value?.to_str().ok()?;
    for item in value.split(',') {
        let Some((algorithm, digest)) = item.trim().split_once('=') else {
            continue;
        };
        if !algorithm.trim().eq_ignore_ascii_case("sha-256") {
            continue;
        }
        let digest = digest.trim().trim_matches(':');
        return base64::engine::general_purpose::STANDARD
            .decode(digest)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok());
    }
    None
}

impl Creation {
    fn parse(headers: &HeaderMap) -> Result<Self, Problem> {
        let complete = match header(headers, &UPLOAD_COMPLETE).as_deref() {
            None | Some("?0") => false,
            Some("?1") => true,
            Some(other) => {
                return Err(Problem::validation([FieldError::new(
                    "/upload-complete",
                    format!("expected `?0` or `?1`, got `{other}`"),
                )]));
            }
        };
        let length = match header(headers, &UPLOAD_LENGTH) {
            None => None,
            Some(value) => Some(value.parse::<u64>().map_err(|_| {
                Problem::validation([FieldError::new(
                    "/upload-length",
                    "a byte length is a non-negative integer",
                )])
            })?),
        };
        let media_type = header(headers, &CONTENT_TYPE).filter(|value| !value.is_empty());
        let idempotency = header(headers, &IDEMPOTENCY_KEY);
        Ok(Self {
            complete,
            length,
            media_type,
            idempotency,
        })
    }
}

/// A header's trimmed value.
fn header(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_owned())
}

/// `Upload-Limit: max-size=<bytes>, max-age=<seconds>` for a creation.
fn limit(store: &BlobStore, length: Option<u64>) -> HeaderValue {
    let ttl = store.settings().upload_expiry.as_secs();
    let max = length.unwrap_or_else(|| store.settings().max_size);
    HeaderValue::from_str(&format!("max-size={max}, max-age={ttl}"))
        .unwrap_or_else(|_| HeaderValue::from_static("max-size=0, max-age=0"))
}

/// `Upload-Limit` for a running upload: its `max-age` counts down from its last activity.
pub(crate) fn remaining(store: &BlobStore, upload: &Upload) -> HeaderValue {
    let age = (time::OffsetDateTime::now_utc() - upload.last_activity_at).unsigned_abs();
    let left = store.settings().upload_expiry.saturating_sub(age).as_secs();
    let max = upload
        .length
        .map_or(store.settings().max_size, i64::unsigned_abs);
    HeaderValue::from_str(&format!("max-size={max}, max-age={left}"))
        .unwrap_or_else(|_| HeaderValue::from_static("max-size=0, max-age=0"))
}

/// Where an upload lives.
fn location(id: Uuid) -> HeaderValue {
    HeaderValue::from_str(&format!("/api/v1/uploads/{id}"))
        .unwrap_or_else(|_| HeaderValue::from_static("/api/v1/uploads"))
}

/// The creation fingerprint: what must match for an `Idempotency-Key` retry, without the
/// body (the digests protect that).
fn fingerprint(headers: &HeaderMap, creation: &Creation) -> Vec<u8> {
    let mut parts: BTreeMap<&str, String> = BTreeMap::new();
    parts.insert("method", "POST".to_owned());
    parts.insert("path", "/uploads".to_owned());
    parts.insert("complete", creation.complete.to_string());
    parts.insert(
        "length",
        creation.length.map(|l| l.to_string()).unwrap_or_default(),
    );
    parts.insert(
        "content-type",
        creation.media_type.clone().unwrap_or_default(),
    );
    parts.insert(
        "upload-offset",
        header(headers, &UPLOAD_OFFSET).unwrap_or_default(),
    );
    let canonical = parts
        .iter()
        .map(|(key, value)| format!("{key}:{value}"))
        .collect::<Vec<_>>()
        .join("\n");
    sha2::Sha256::digest(canonical.as_bytes()).to_vec()
}

impl BlobStore {
    /// The upload `account` created with `key`, and whether its fingerprint is `fp`.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub async fn upload_by_key(
        &self,
        scope: &TxScope,
        account: AccountId,
        client: &str,
        key: &str,
    ) -> Result<Option<(Upload, Vec<u8>)>, stube_sdk::BlobError> {
        let mut tx = self.begin(scope).await?;
        let row: Option<KeyedRow> = sqlx::query_as(
            "SELECT id, state, length, \"offset\", reserved, media_type, result_hash, \
                    last_response, last_activity_at, last_idem_key, last_fp, create_fp \
             FROM core.uploads \
             WHERE household_id = $1 AND account_id = $2 AND client_id = $3 \
               AND create_idem_key = $4",
        )
        .bind(scope.household().uuid())
        .bind(account.uuid())
        .bind(client)
        .bind(key.trim_matches('"'))
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(row.map(
            |(
                id,
                state,
                length,
                offset,
                reserved,
                media_type,
                result,
                last_response,
                last_activity_at,
                last_idem_key,
                last_fp,
                fp,
            )| {
                (
                    Upload::from((
                        id,
                        state,
                        length,
                        offset,
                        reserved,
                        media_type,
                        result,
                        last_response,
                        last_activity_at,
                        last_idem_key,
                        last_fp,
                    )),
                    fp.unwrap_or_default(),
                )
            },
        ))
    }

    /// Inserts the open upload of `account`, reserving `reserved` bytes for it.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::InsufficientStorage`] when a quota has no room;
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub(crate) async fn insert_upload(
        &self,
        scope: &TxScope,
        account: AccountId,
        client: &str,
        creation: &Creation,
        reserved: u64,
        fingerprint: &[u8],
    ) -> Result<Inserted, stube_sdk::BlobError> {
        let household = scope.household();
        if reserved > self.backend().staging_available() {
            return Err(stube_sdk::BlobError::InsufficientStorage {
                scope: stube_sdk::QuotaScope::Instance,
            });
        }
        let mut tx = self.begin(scope).await?;
        let conn = tx.conn();
        if reserved > 0 {
            crate::usage::reserve(
                conn,
                household,
                Some(account),
                reserved,
                self.settings().quotas,
            )
            .await?;
        }
        let inserted: Option<UploadRow> = sqlx::query_as(
            "INSERT INTO core.uploads \
             (household_id, id, account_id, client_id, state, length, \"offset\", reserved, \
              media_type, create_idem_key, create_fp) \
             VALUES ($1, $2, $3, $4, 'open', $5, 0, $6, $7, $8, $9) \
             ON CONFLICT (household_id, account_id, client_id, create_idem_key) DO NOTHING \
             RETURNING id, state, length, \"offset\", reserved, media_type, result_hash, \
                       last_response, last_activity_at, last_idem_key, last_fp",
        )
        .bind(household.uuid())
        .bind(Uuid::now_v7())
        .bind(account.uuid())
        .bind(client)
        .bind(
            creation
                .length
                .map(|l| i64::try_from(l).unwrap_or(i64::MAX)),
        )
        .bind(i64::try_from(reserved).unwrap_or(i64::MAX))
        .bind(creation.media_type.as_deref())
        .bind(creation.idempotency.as_deref().map(|k| k.trim_matches('"')))
        .bind(fingerprint)
        .fetch_optional(&mut *conn)
        .await
        .map_err(crate::usage::backend)?;
        let Some(row) = inserted else {
            // Another request created the keyed upload first; its reservation, and its
            // fingerprint, are the ones that count.
            tx.rollback().await.map_err(crate::store::problem)?;
            let key = creation
                .idempotency
                .as_deref()
                .ok_or_else(|| stube_sdk::BlobError::Backend("upload insert conflicted".into()))?;
            let (upload, stored) = self
                .upload_by_key(scope, account, client, key)
                .await?
                .ok_or_else(|| {
                    stube_sdk::BlobError::Backend("upload disappeared after a conflict".into())
                })?;
            return Ok(Inserted::Existing(upload, stored));
        };
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(Inserted::Fresh(Upload::from(row)))
    }
}

/// What [`BlobStore::insert_upload`] found: this request's new upload, or the one another
/// request created first.
#[derive(Debug)]
pub(crate) enum Inserted {
    /// The upload this request created.
    Fresh(Upload),
    /// The upload another request created with the same key, and its fingerprint.
    Existing(Upload, Vec<u8>),
}

/// Stages and commits the whole body of a single-request upload.
#[expect(clippy::too_many_arguments, reason = "the pieces of one creation")]
async fn complete_single(
    store: &BlobStore,
    scope: &TxScope,
    account: AccountId,
    upload: Upload,
    declared: Option<u64>,
    want_blake3: Option<BlobHash>,
    want_sha256: Option<[u8; 32]>,
    body: Body,
    media_type: Option<String>,
) -> Result<Response, Problem> {
    let household = scope.household();
    // The body arrives while the upload is `committing`; the lock tells the expiry job
    // that somebody is still at it.
    let Some(_held) = crate::append::Held::try_take(household, upload.id) else {
        return Err(Problem::core(CoreProblem::Conflict));
    };
    // Claim the row before any bytes are published: a cancel that wins keeps it, and
    // this completion answers 404 instead.
    if !store
        .begin_commit(scope, account, upload.id)
        .await
        .map_err(Problem::from)?
    {
        return Err(not_found());
    }
    let path = staging_path(store.backend().staging_dir(), household, upload.id);
    let mut reservation =
        Reservation::for_upload(store.clone(), household, account, upload.id, path.clone());
    let staged = crate::handle::stage_body(
        &path,
        body_stream(body),
        store.settings().max_size,
        None,
        &mut reservation,
    )
    .await;
    let staged = match staged {
        Ok(staged) => staged,
        Err(error) => {
            reservation.abort().await;
            let problem = Problem::from(error);
            store
                .mark_failed(scope, account, upload.id, &failure(&problem, None))
                .await
                .map_err(Problem::from)?;
            return Err(problem);
        }
    };
    let size = staged.len;
    let digest_matches = want_blake3.is_none_or(|hash| hash == staged.digests.blake3)
        && want_sha256.is_none_or(|sha| sha == staged.digests.sha256);
    if !digest_matches {
        reservation.abort().await;
        let problem = digest_mismatch();
        store
            .mark_failed(scope, account, upload.id, &failure(&problem, None))
            .await
            .map_err(Problem::from)?;
        return Err(problem);
    }
    if declared.is_some_and(|declared| declared != size) {
        reservation.abort().await;
        let problem = Problem::standard(
            INCONSISTENT_UPLOAD_LENGTH,
            StatusCode::BAD_REQUEST,
            "Inconsistent upload length",
        );
        store
            .mark_failed(scope, account, upload.id, &failure(&problem, Some("?0")))
            .await
            .map_err(Problem::from)?;
        return Err(problem.with_header(UPLOAD_COMPLETE, HeaderValue::from_static("?0")));
    }
    let completion = reservation
        .complete(&staged, account, media_type.as_deref(), upload.id)
        .await
        .map_err(Problem::from)?;
    Ok((
        StatusCode::CREATED,
        [
            (LOCATION, location(upload.id)),
            (UPLOAD_COMPLETE, HeaderValue::from_static("?1")),
            (
                UPLOAD_OFFSET,
                HeaderValue::from_str(&size.to_string())
                    .unwrap_or_else(|_| HeaderValue::from_static("0")),
            ),
            (INTEROP, HeaderValue::from_static(INTEROP_VERSION)),
        ],
        Json(completion),
    )
        .into_response())
}

impl BlobStore {
    /// Cancels `id` if `account` owns it and it has not finished; `false` when there is
    /// nothing to cancel, which is what an unknown or foreign upload answers too.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub async fn cancel_upload(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
    ) -> Result<bool, stube_sdk::BlobError> {
        let household = scope.household();
        let mut tx = self.begin(scope).await?;
        let reserved: Option<i64> = sqlx::query_scalar(
            "SELECT reserved FROM core.uploads \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 \
               AND state = 'open' FOR UPDATE",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        let Some(reserved) = reserved else {
            tx.rollback().await.map_err(crate::store::problem)?;
            return Ok(false);
        };
        sqlx::query(
            "UPDATE core.uploads \
             SET state = 'cancelled', reserved = 0, last_activity_at = now() \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(household.uuid())
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        if reserved > 0 {
            crate::usage::unreserve(
                tx.conn(),
                household,
                Some(account),
                u64::try_from(reserved).unwrap_or(0),
            )
            .await?;
        }
        tx.commit().await.map_err(crate::store::problem)?;
        let staging = staging_path(self.backend().staging_dir(), household, id);
        match tokio::fs::remove_file(&staging).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(path = %staging.display(), error = %e, "could not remove an upload's staging file");
            }
            _ => {}
        }
        Ok(true)
    }

    /// Ends an open upload whose staged bytes are gone or shorter than its offset, as after
    /// a restore, which brings back the row without them. No append could succeed again, so
    /// the client has to start over. `true` when the upload was ended here.
    pub(crate) async fn drop_if_staging_lost(
        &self,
        scope: &TxScope,
        account: AccountId,
        upload: &Upload,
    ) -> Result<bool, stube_sdk::BlobError> {
        if upload.state != "open" || upload.offset == 0 {
            return Ok(false);
        }
        let staging = staging_path(self.backend().staging_dir(), scope.household(), upload.id);
        let staged = match tokio::fs::metadata(&staging).await {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            // An unreadable volume says nothing about the bytes.
            Err(_) => return Ok(false),
        };
        if staged >= upload.offset.unsigned_abs() {
            return Ok(false);
        }
        self.cancel_upload(scope, account, upload.id).await
    }

    /// Records the content the client expects, refusing a value that contradicts one
    /// recorded earlier for this upload.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::DigestMismatch`] when a recorded value differs;
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub(crate) async fn remember_expectations(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
        blake3: Option<BlobHash>,
        sha256: Option<[u8; 32]>,
    ) -> Result<(), stube_sdk::BlobError> {
        if blake3.is_none() && sha256.is_none() {
            return Ok(());
        }
        let mut tx = self.begin(scope).await?;
        let row: Option<ExpectRow> = sqlx::query_as(
            "SELECT expect_blake3, expect_sha256 FROM core.uploads \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 FOR UPDATE",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        let Some((current_blake3, current_sha256)) = row else {
            tx.rollback().await.map_err(crate::store::problem)?;
            return Ok(());
        };
        let conflict = |current: Option<Vec<u8>>, wanted: Option<[u8; 32]>| match (current, wanted)
        {
            (Some(current), Some(wanted)) => current.as_slice() != wanted,
            _ => false,
        };
        if conflict(current_blake3, blake3.map(|hash| *hash.as_bytes()))
            || conflict(current_sha256, sha256)
        {
            tx.rollback().await.map_err(crate::store::problem)?;
            return Err(stube_sdk::BlobError::DigestMismatch);
        }
        sqlx::query(
            "UPDATE core.uploads \
             SET expect_blake3 = coalesce(expect_blake3, $4), \
                 expect_sha256 = coalesce(expect_sha256, $5) \
             WHERE household_id = $1 AND id = $2 AND account_id = $3",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .bind(blake3.map(|hash| hash.as_bytes().to_vec()))
        .bind(sha256.map(|sha| sha.to_vec()))
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)
    }

    /// What the client said this upload must produce.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub async fn expectations_of(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
    ) -> Result<(Option<BlobHash>, Option<[u8; 32]>), stube_sdk::BlobError> {
        let mut tx = self.begin(scope).await?;
        let row: Option<ExpectRow> = sqlx::query_as(
            "SELECT expect_blake3, expect_sha256 FROM core.uploads \
             WHERE household_id = $1 AND id = $2 AND account_id = $3",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        let (blake3, sha256) = row.unwrap_or_default();
        Ok((
            blake3
                .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
                .map(BlobHash::from_bytes),
            sha256.and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok()),
        ))
    }

    /// Moves `id` from `open` to `committing`, so no cancel can win while its bytes are
    /// published; `false` when the row is no longer open.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub(crate) async fn begin_commit(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
    ) -> Result<bool, stube_sdk::BlobError> {
        let mut tx = self.begin(scope).await?;
        let marked = sqlx::query(
            "UPDATE core.uploads SET state = 'committing', last_activity_at = now() \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 AND state = 'open'",
        )
        .bind(scope.household().uuid())
        .bind(id)
        .bind(account.uuid())
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(marked.rows_affected() == 1)
    }

    /// Marks `upload` failed, releasing whatever it still reserved.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub async fn mark_failed(
        &self,
        scope: &TxScope,
        account: AccountId,
        id: Uuid,
        failure: &serde_json::Value,
    ) -> Result<(), stube_sdk::BlobError> {
        let household = scope.household();
        let mut tx = self.begin(scope).await?;
        let reserved: Option<i64> = sqlx::query_scalar(
            "SELECT reserved FROM core.uploads \
             WHERE household_id = $1 AND id = $2 AND account_id = $3 FOR UPDATE",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        if let Some(reserved) = reserved.filter(|reserved| *reserved > 0) {
            crate::usage::unreserve(
                tx.conn(),
                household,
                Some(account),
                u64::try_from(reserved).unwrap_or(0),
            )
            .await?;
        }
        sqlx::query(
            "UPDATE core.uploads \
             SET state = 'failed', reserved = 0, last_response = $4, last_activity_at = now() \
             WHERE household_id = $1 AND id = $2 AND account_id = $3",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(account.uuid())
        .bind(failure)
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)
    }
}

/// A stored failure, so an idempotent retry repeats the answer instead of a different one.
pub(crate) fn failure(problem: &Problem, upload_complete: Option<&str>) -> serde_json::Value {
    let mut stored = serde_json::json!({
        "status": problem.status().as_u16(),
        "problem": problem,
    });
    if let Some(complete) = upload_complete {
        stored["upload_complete"] = serde_json::json!(complete);
    }
    stored
}

/// The completion result of an upload.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct BlobUploadCompletion {
    /// The upload, as in its `Location`.
    pub(crate) upload_id: String,
    /// The stored content's BLAKE3 hash.
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub(crate) blake3: String,
    /// The content's SHA-256 digest, base64.
    pub(crate) sha256: String,
    /// The content's size in bytes.
    pub(crate) size: u64,
    /// The media type the client declared, if any.
    pub(crate) media_type: Option<String>,
    /// When the account's claim on the blob lapses; attach it before then.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub(crate) claim_expires_at: time::OffsetDateTime,
}

/// `completion` with a `claim_expires_at` that an earlier server stored as time's compact
/// tuple (`[year, ordinal, hour, minute, second, nanosecond, offset…]`) rewritten as RFC 3339.
/// Anything else, including a tuple that does not parse, is returned as it is.
pub(crate) fn legacy_claim_normalized(mut completion: serde_json::Value) -> serde_json::Value {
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

impl BlobStore {
    /// Reserves `bytes` more for the unfinished upload `id`, on its row and at both quota
    /// levels in one transaction, so whoever ends the upload releases all it holds, also
    /// after a crash.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::InsufficientStorage`] when a quota has no room;
    /// [`stube_sdk::BlobError::NotFound`] when the upload ended meanwhile;
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub(crate) async fn reserve_for_upload(
        &self,
        household: HouseholdId,
        account: AccountId,
        id: Uuid,
        bytes: u64,
    ) -> Result<(), stube_sdk::BlobError> {
        let scope = TxScope::for_job(household, "core.blobs.reserve");
        let mut tx = self.begin(&scope).await?;
        let held = sqlx::query(
            "UPDATE core.uploads SET reserved = reserved + $3 \
             WHERE household_id = $1 AND id = $2 AND state IN ('open', 'committing')",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(i64::try_from(bytes).unwrap_or(i64::MAX))
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        if held.rows_affected() != 1 {
            return Err(stube_sdk::BlobError::NotFound);
        }
        let quotas = self.settings().quotas;
        crate::usage::reserve(tx.conn(), household, Some(account), bytes, quotas).await?;
        tx.commit().await.map_err(crate::store::problem)
    }

    /// Gives back `bytes` that [`BlobStore::reserve_for_upload`] reserved. An upload that
    /// ended meanwhile already gave them back, so nothing changes then.
    ///
    /// # Errors
    ///
    /// [`stube_sdk::BlobError::Backend`] when the database fails.
    pub(crate) async fn release_for_upload(
        &self,
        household: HouseholdId,
        account: AccountId,
        id: Uuid,
        bytes: u64,
    ) -> Result<(), stube_sdk::BlobError> {
        let scope = TxScope::for_job(household, "core.blobs.reserve");
        let mut tx = self.begin(&scope).await?;
        let held = sqlx::query(
            "UPDATE core.uploads SET reserved = reserved - $3 \
             WHERE household_id = $1 AND id = $2 AND state IN ('open', 'committing') \
               AND reserved >= $3",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(i64::try_from(bytes).unwrap_or(i64::MAX))
        .execute(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        if held.rows_affected() == 1 {
            crate::usage::unreserve(tx.conn(), household, Some(account), bytes).await?;
        }
        tx.commit().await.map_err(crate::store::problem)
    }
}

/// The completion of upload `id`, which both ways of completing answer with.
pub(crate) fn completion(
    id: Uuid,
    staged: &crate::staging::Staged,
    media_type: Option<&str>,
    claim_expires_at: time::OffsetDateTime,
) -> Result<serde_json::Value, stube_sdk::BlobError> {
    serde_json::to_value(BlobUploadCompletion {
        upload_id: id.to_string(),
        blake3: staged.digests.blake3.to_string(),
        sha256: base64::engine::general_purpose::STANDARD.encode(staged.digests.sha256),
        size: staged.len,
        media_type: media_type.map(ToOwned::to_owned),
        claim_expires_at,
    })
    .map_err(|error| stube_sdk::BlobError::Backend(error.to_string()))
}

/// The request body as bytes, with its errors as I/O ones.
fn body_stream(body: Body) -> stube_sdk::ByteStream {
    Box::pin(
        body.into_data_stream()
            .map(|chunk| chunk.map_err(std::io::Error::other)),
    )
}

#[cfg(test)]
mod tests {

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
        assert_eq!(legacy_claim_normalized(Value::Null), Value::Null);
    }
    use serde_json::Value;

    use super::*;

    fn operation(method: &Method, path: &str) -> Value {
        let route = routes(&BlobsApiHandle::default(), 1 << 20)
            .into_iter()
            .find(|route| route.method == *method && route.path == path)
            .unwrap();
        serde_json::to_value(&route.op).unwrap()
    }

    fn parameters(op: &Value) -> Vec<(String, String, bool)> {
        op["parameters"]
            .as_array()
            .map(|parameters| {
                parameters
                    .iter()
                    .map(|parameter| {
                        (
                            parameter["in"].as_str().unwrap().to_owned(),
                            parameter["name"].as_str().unwrap().to_owned(),
                            parameter["required"].as_bool().unwrap_or(false),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn header_names(response: &Value) -> Vec<&str> {
        let mut names: Vec<_> = response["headers"]
            .as_object()
            .map(|headers| headers.keys().map(String::as_str).collect())
            .unwrap_or_default();
        names.sort_unstable();
        names
    }

    fn is_problem(response: &Value) -> bool {
        response["content"]["application/problem+json"]["schema"]["$ref"]
            == "#/components/schemas/Problem"
    }

    #[test]
    fn upload_operations_declare_path_parameter_headers_and_statuses() {
        let create = operation(&Method::POST, "/uploads");
        let declared = parameters(&create);
        for name in [
            "Upload-Length",
            "Upload-Complete",
            "Stube-Blake3",
            "Repr-Digest",
            "Idempotency-Key",
            "Upload-Draft-Interop-Version",
        ] {
            assert!(
                declared.contains(&("header".to_owned(), name.to_owned(), false)),
                "{name}: {declared:?}"
            );
        }
        assert!(create.get("requestBody").is_none(), "{create}");
        let created = &create["responses"]["201"];
        assert!(created.get("content").is_none(), "{created}");
        assert_eq!(
            header_names(created),
            [
                "Location",
                "Upload-Complete",
                "Upload-Draft-Interop-Version",
                "Upload-Limit",
                "Upload-Offset",
            ]
        );
        for status in ["400", "403", "404", "413", "422", "507"] {
            assert!(is_problem(&create["responses"][status]), "{status}");
        }

        let options = operation(&Method::OPTIONS, "/uploads");
        assert_eq!(
            header_names(&options["responses"]["200"]),
            ["Allow", "Upload-Draft-Interop-Version", "Upload-Limit"]
        );
        assert!(options["responses"]["200"].get("content").is_none());

        let upload_id = ("path".to_owned(), "upload_id".to_owned(), true);
        let head = operation(&Method::HEAD, "/uploads/{upload_id}");
        assert_eq!(parameters(&head), std::slice::from_ref(&upload_id));
        assert_eq!(
            header_names(&head["responses"]["204"]),
            [
                "Cache-Control",
                "Upload-Complete",
                "Upload-Draft-Interop-Version",
                "Upload-Length",
                "Upload-Limit",
                "Upload-Offset",
            ]
        );
        assert!(is_problem(&head["responses"]["404"]));
        assert!(is_problem(&head["responses"]["403"]));

        let cancel = operation(&Method::DELETE, "/uploads/{upload_id}");
        assert_eq!(parameters(&cancel), std::slice::from_ref(&upload_id));
        assert_eq!(
            header_names(&cancel["responses"]["204"]),
            ["Upload-Draft-Interop-Version"]
        );
        assert!(is_problem(&cancel["responses"]["404"]));
        assert!(is_problem(&cancel["responses"]["403"]));
    }
}
