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
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::openapi::openapi::schema::{ArrayBuilder, Object, ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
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
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.description = Some("The hashes to look up, at most 1000".to_owned());
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("BlobCheckRequest")))).into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("checkBlobs"))
        .tag("blobs")
        .request_body(Some(body))
        .response(
            "200",
            ApiResponse::builder()
                .description(
                    "Which hashes the caller's account holds and which it does not, each in \
                     request order",
                )
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("BlobCheckResponse")))),
                )
                .build(),
        )
        .response(
            "400",
            problem_response(
                "`validation`: more than 1000 hashes, or a hash that is not 64 lowercase hex \
                 characters",
            ),
        )
        .response(
            "401",
            problem_response("`unauthenticated`: missing or invalid credentials"),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: the token lacks the `core:write` scope; only the caller's \
                 own references and live claims count, so another account's blobs read as absent",
            ),
        )
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/blobs/check",
            post(check).layer(Extension(handle.clone())),
            operation,
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::POST).with_extra_scope("core:write")),
    ]
}

/// The `OpenAPI` components of the check route.
fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("BlobCheckRequest", BlobCheckRequest::schema()),
        ("BlobCheckResponse", BlobCheckResponse::schema()),
        ("BlobPresent", BlobPresent::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// A problem response (`application/problem+json`) for `description`.
fn problem_response(description: &str) -> ApiResponse {
    ApiResponse::builder()
        .description(description)
        .content(
            "application/problem+json",
            Content::new(Some(RefOr::Ref(Ref::from_schema_name("Problem")))),
        )
        .build()
}

/// A blob hash: 64 lowercase hex characters.
fn hash_object() -> Object {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .pattern(Some("^[0-9a-f]{64}$"))
        .build()
}

fn hash_schema() -> Schema {
    Schema::Object(hash_object())
}

/// The request's hashes: at most [`MAX_HASHES`].
fn request_hashes_schema() -> Schema {
    Schema::Array(
        ArrayBuilder::new()
            .description(Some("Lowercase hex BLAKE3 hashes, at most 1000"))
            .items(hash_object())
            .max_items(Some(MAX_HASHES))
            .build(),
    )
}

/// The hashes the account does not hold.
fn absent_hashes_schema() -> Schema {
    Schema::Array(
        ArrayBuilder::new()
            .description(Some(
                "The requested hashes the account does not hold, in request order",
            ))
            .items(hash_object())
            .build(),
    )
}

/// `{ "hashes": ["<blake3>", …] }`.
#[derive(Debug, Deserialize, ToSchema)]
struct BlobCheckRequest {
    /// Lowercase hex BLAKE3 hashes, at most 1000.
    #[schema(schema_with = request_hashes_schema)]
    hashes: Vec<String>,
}

/// Which hashes the caller's account holds, and which it does not.
#[derive(Debug, Serialize, ToSchema)]
struct BlobCheckResponse {
    /// The requested hashes the account holds, in request order.
    present: Vec<BlobPresent>,
    /// The requested hashes it does not hold, in request order.
    #[schema(schema_with = absent_hashes_schema)]
    absent: Vec<String>,
}

/// A hash the caller's account holds.
#[derive(Debug, Serialize, ToSchema)]
struct BlobPresent {
    /// The blob's BLAKE3 hash.
    #[schema(schema_with = hash_schema)]
    blake3: String,
    /// When the account's claim on the blob lapses.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    expires_at: OffsetDateTime,
}

/// Checks every hash of the request.
async fn check(
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Json(request): Json<BlobCheckRequest>,
) -> Result<Json<BlobCheckResponse>, Problem> {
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
            Some(expires_at) => present.push(BlobPresent {
                blake3: hash.to_string(),
                expires_at: *expires_at,
            }),
            None => absent.push(hash.to_string()),
        }
    }
    Ok(Json(BlobCheckResponse { present, absent }))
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn route() -> RouteSpec {
        routes(&BlobsApiHandle::default()).remove(0)
    }

    #[test]
    fn check_operation_declares_typed_request_and_response() {
        let route = route();
        let op = serde_json::to_value(&route.op).unwrap();
        let schemas = serde_json::to_value(&route.components.schemas).unwrap();

        assert_eq!(
            op["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/BlobCheckRequest"
        );
        assert_eq!(op["requestBody"]["required"], true);
        assert_eq!(
            op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/BlobCheckResponse"
        );
        assert_eq!(
            op["responses"]["400"]["content"]["application/problem+json"]["schema"]["$ref"],
            "#/components/schemas/Problem"
        );
        assert!(op["responses"]["401"].is_object(), "{op}");
        assert!(op["responses"]["403"].is_object(), "{op}");

        let mut names: Vec<_> = schemas.as_object().unwrap().keys().cloned().collect();
        names.sort();
        assert_eq!(
            names,
            ["BlobCheckRequest", "BlobCheckResponse", "BlobPresent"]
        );

        let request = &schemas["BlobCheckRequest"];
        assert_eq!(request["required"], json!(["hashes"]));
        let hashes = &request["properties"]["hashes"];
        assert_eq!(hashes["type"], "array");
        assert_eq!(hashes["maxItems"], MAX_HASHES);
        assert_eq!(hashes["items"]["type"], "string");
        assert_eq!(hashes["items"]["pattern"], "^[0-9a-f]{64}$");

        let response = &schemas["BlobCheckResponse"];
        assert_eq!(required(response), ["absent", "present"]);
        assert_eq!(
            response["properties"]["present"]["items"]["$ref"],
            "#/components/schemas/BlobPresent"
        );
        assert_eq!(
            response["properties"]["absent"]["items"]["pattern"],
            "^[0-9a-f]{64}$"
        );

        let present = &schemas["BlobPresent"];
        assert_eq!(required(present), ["blake3", "expires_at"]);
        assert_eq!(present["properties"]["blake3"]["pattern"], "^[0-9a-f]{64}$");
        assert_eq!(present["properties"]["expires_at"]["format"], "date-time");
    }

    fn required(schema: &Value) -> Vec<&str> {
        let mut required: Vec<_> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        required.sort_unstable();
        required
    }

    #[test]
    fn check_wire_shape_is_unchanged() {
        let request: BlobCheckRequest = serde_json::from_value(json!({"hashes": ["a"]})).unwrap();
        assert_eq!(request.hashes, ["a"]);
        let response = BlobCheckResponse {
            present: vec![BlobPresent {
                blake3: "b".to_owned(),
                expires_at: OffsetDateTime::UNIX_EPOCH,
            }],
            absent: vec!["c".to_owned()],
        };
        assert_eq!(
            serde_json::to_string(&response).unwrap(),
            r#"{"present":[{"blake3":"b","expires_at":"1970-01-01T00:00:00Z"}],"absent":["c"]}"#
        );
    }
}
