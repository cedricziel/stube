//! `POST /api/v1/blobs/check` (design decision 10, "Check"): before uploading, a client
//! asks which of its hashes the server already holds. Only the caller's own blobs count —
//! the ones its account references or holds an unexpired claim on — so a check never
//! reveals what other members or households store.
//!
//! Checking extends the claim of a blob the account references, and leaves a claim-only
//! blob's expiry alone: an upload claim is a grace period for attaching, not something a
//! repeated check may prolong.

use std::collections::HashMap;

use axum::routing::post;
use axum::{Extension, Json};
use http::Method;
use serde::{Deserialize, Serialize};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::problem::FieldError;
use stube_sdk::{BlobError, BlobHash, Problem, RouteMeta, RouteSpec, TxScope};
use time::OffsetDateTime;

use crate::api::BlobsApiHandle;
use crate::store::BlobStore;

/// The most hashes one check may carry.
pub const MAX_HASHES: usize = 1000;

/// A blob the caller's account already holds, and until when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The blob.
    pub hash: BlobHash,
    /// Its claim's expiry.
    pub expires_at: OffsetDateTime,
}

/// The `POST /blobs/check` route.
#[must_use]
pub fn routes(handle: &BlobsApiHandle) -> Vec<RouteSpec> {
    let operation = OperationBuilder::new()
        .operation_id(Some("checkBlobs"))
        .tag("blobs")
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/blobs/check",
            post(check).layer(Extension(handle.clone())),
            operation,
        )
        .with_meta(RouteMeta::rest(&Method::POST).with_extra_scope("core:write")),
    ]
}

/// `{ "hashes": ["<blake3>", …] }`.
#[derive(Debug, Deserialize)]
struct CheckRequest {
    hashes: Vec<String>,
}

/// Which hashes the caller's account holds, and which it does not.
#[derive(Debug, Serialize)]
struct CheckResponse {
    present: Vec<Present>,
    absent: Vec<String>,
}

/// A hash the caller's account holds.
#[derive(Debug, Serialize)]
struct Present {
    blake3: String,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
}

/// Checks every hash of the request.
async fn check(
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Json(request): Json<CheckRequest>,
) -> Result<Json<CheckResponse>, Problem> {
    let hashes = parse_hashes(&request.hashes)?;
    let scope = TxScope::from_principal(&principal)?;
    let store = handle.get()?;
    // An account is what holds a blob; a principal without one holds nothing.
    let held = match principal.account_id() {
        Some(account) => store.check(&scope, account, &hashes).await,
        None => Ok(Vec::new()),
    }
    .map_err(Problem::from)?;

    // Request order, so a client can zip the answer with what it sent and an idempotent
    // retry replays byte for byte.
    let held: HashMap<BlobHash, OffsetDateTime> =
        held.into_iter().map(|h| (h.hash, h.expires_at)).collect();
    let mut present = Vec::new();
    let mut absent = Vec::new();
    for hash in hashes {
        match held.get(&hash) {
            Some(expires_at) => present.push(Present {
                blake3: hash.to_string(),
                expires_at: *expires_at,
            }),
            None => absent.push(hash.to_string()),
        }
    }
    Ok(Json(CheckResponse { present, absent }))
}

/// The request's hashes, refusing more than [`MAX_HASHES`] or a malformed one.
fn parse_hashes(hashes: &[String]) -> Result<Vec<BlobHash>, Problem> {
    if hashes.len() > MAX_HASHES {
        return Err(Problem::validation([FieldError::new(
            "/hashes",
            format!("at most {MAX_HASHES} hashes"),
        )]));
    }
    hashes
        .iter()
        .enumerate()
        .map(|(index, hash)| {
            hash.parse().map_err(|_| {
                Problem::validation([FieldError::new(
                    format!("/hashes/{index}"),
                    "a blob hash is 64 lowercase hex characters",
                )])
            })
        })
        .collect()
}

impl BlobStore {
    /// The requested hashes that `account` references or holds an unexpired claim on, in
    /// `scope`'s household; a reference's claim is extended, a claim-only blob's is not.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn check(
        &self,
        scope: &TxScope,
        account: stube_sdk::AccountId,
        hashes: &[BlobHash],
    ) -> Result<Vec<Held>, BlobError> {
        if hashes.is_empty() {
            return Ok(Vec::new());
        }
        let household = scope.household().uuid();
        let account_id = account.uuid();
        let wanted: Vec<Vec<u8>> = hashes.iter().map(|h| h.as_bytes().to_vec()).collect();
        let mut tx = self.begin(scope).await?;
        let conn = tx.conn();

        let referenced: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT DISTINCT hash FROM core.blob_refs \
             WHERE household_id = $1 AND account_id = $2 AND hash = ANY($3)",
        )
        .bind(household)
        .bind(account_id)
        .bind(&wanted)
        .fetch_all(&mut *conn)
        .await
        .map_err(crate::usage::backend)?;
        let claims: Vec<(Vec<u8>, OffsetDateTime)> = sqlx::query_as(
            "SELECT hash, expires_at FROM core.blob_claims \
             WHERE household_id = $1 AND account_id = $2 AND hash = ANY($3) \
               AND expires_at > now()",
        )
        .bind(household)
        .bind(account_id)
        .bind(&wanted)
        .fetch_all(&mut *conn)
        .await
        .map_err(crate::usage::backend)?;

        // A referenced blob's claim is (re)granted, so an upload claim that lapsed does
        // not hide a blob the account still holds.
        let extended: Vec<(Vec<u8>, OffsetDateTime)> = if referenced.is_empty() {
            Vec::new()
        } else {
            let ttl =
                time::Duration::try_from(self.settings().claim_ttl).unwrap_or(time::Duration::MAX);
            sqlx::query_as(
                "INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
                 SELECT $1, h, $2, now() + $4 FROM unnest($3::bytea[]) AS h \
                 ON CONFLICT (household_id, hash, account_id) \
                 DO UPDATE SET expires_at = greatest(core.blob_claims.expires_at, \
                                                     excluded.expires_at) \
                 RETURNING hash, expires_at",
            )
            .bind(household)
            .bind(account_id)
            .bind(&referenced)
            .bind(ttl)
            .fetch_all(&mut *conn)
            .await
            .map_err(crate::usage::backend)?
        };
        tx.commit().await.map_err(crate::store::problem)?;

        // `held` covers every present hash: a live claim, and the claim just granted for
        // each reference.
        let mut held: HashMap<Vec<u8>, OffsetDateTime> = claims.into_iter().collect();
        held.extend(extended);
        Ok(hashes
            .iter()
            .filter_map(|hash| {
                held.get(hash.as_bytes().as_slice()).map(|expires_at| Held {
                    hash: *hash,
                    expires_at: *expires_at,
                })
            })
            .collect())
    }
}
