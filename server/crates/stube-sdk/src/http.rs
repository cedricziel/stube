//! Request extractors that fail with problem responses.

use std::str::FromStr;

use axum::body::Bytes;
use axum::extract::{
    FromRequest, FromRequestParts, OptionalFromRequestParts, RawPathParams, Request,
};
use axum::response::{IntoResponse, Response};
use http::header::CONTENT_TYPE;
use http::request::Parts;
use serde::de::DeserializeOwned;
use serde_path_to_error::Segment;

use crate::ids::{HouseholdId, Id, IdKind};
use crate::principal::Principal;
use crate::problem::{CoreProblem, FieldError, Problem};

/// Extracts a typed ID from the route's only path parameter, or from the one named `id`.
/// Any malformed or mistyped ID is `404 not-found`: a client cannot tell an ID that does
/// not parse from one that does not exist. A route with neither is a wiring mistake and
/// answers `internal`.
pub struct IdPath<K: IdKind>(pub Id<K>);

impl<K: IdKind> Clone for IdPath<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K: IdKind> Copy for IdPath<K> {}

impl<K: IdKind> std::fmt::Debug for IdPath<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("IdPath").field(&self.0).finish()
    }
}

impl<K: IdKind, S: Send + Sync> FromRequestParts<S> for IdPath<K> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let path = parts.uri.path().to_owned();
        let misuse = || {
            tracing::error!(
                path,
                "IdPath needs a route with one path parameter or one named `id`"
            );
            Problem::core(CoreProblem::Internal)
        };
        let params = RawPathParams::from_request_parts(parts, state)
            .await
            .map_err(|_| misuse())?;
        let mut iter = params.iter();
        let value = match (iter.next(), iter.next()) {
            (Some((_, value)), None) => Some(value),
            _ => params
                .iter()
                .find_map(|(name, value)| (name == "id").then_some(value)),
        };
        let value = value.ok_or_else(misuse)?;
        Id::from_str(value)
            .map(Self)
            .map_err(|_| Problem::core(CoreProblem::NotFound))
    }
}

/// A JSON request body or response. Unlike `axum::Json`, a body that does not
/// deserialize is a `validation` problem whose error points at the offending field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Json<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Json<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, state: &S) -> Result<Self, Problem> {
        if !is_json(request.headers().get(CONTENT_TYPE)) {
            return Err(Problem::validation([FieldError::new(
                "",
                "the request body must have content type `application/json`",
            )]));
        }
        let bytes = Bytes::from_request(request, state)
            .await
            .map_err(|rejection| {
                if rejection.status() == http::StatusCode::PAYLOAD_TOO_LARGE {
                    Problem::core(CoreProblem::PayloadTooLarge)
                } else {
                    Problem::validation([FieldError::new("", rejection.body_text())])
                }
            })?;
        from_slice(&bytes).map(Self)
    }
}

impl<T: serde::Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        match serde_json::to_vec(&self.0) {
            Ok(body) => (
                [(
                    CONTENT_TYPE,
                    http::HeaderValue::from_static("application/json"),
                )],
                body,
            )
                .into_response(),
            Err(error) => {
                tracing::error!(%error, "response body did not serialize");
                Problem::core(CoreProblem::Internal).into_response()
            }
        }
    }
}

/// The `WWW-Authenticate` challenge sent with an anonymous request's 401.
const BEARER_CHALLENGE: http::HeaderValue = http::HeaderValue::from_static("Bearer");

fn unauthenticated() -> Problem {
    Problem::core(CoreProblem::Unauthenticated)
        .with_header(http::header::WWW_AUTHENTICATE, BEARER_CHALLENGE)
}

/// The authenticated caller, as the gateway's authentication layer stored it in the
/// request extensions. An anonymous request is `401 unauthenticated` with
/// `WWW-Authenticate: Bearer`; use `Option<Principal>` for routes that also serve
/// anonymous callers.
impl<S: Send + Sync> FromRequestParts<S> for Principal {
    type Rejection = Problem;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Problem>> + Send {
        std::future::ready(
            parts
                .extensions
                .get::<Self>()
                .cloned()
                .ok_or_else(unauthenticated),
        )
    }
}

impl<S: Send + Sync> OptionalFromRequestParts<S> for Principal {
    type Rejection = Problem;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Option<Self>, Problem>> + Send {
        std::future::ready(Ok(parts.extensions.get::<Self>().cloned()))
    }
}

/// An authenticated caller whose token is bound to a household; the extractor for
/// household-scoped operations. Anonymous is `401 unauthenticated`; a principal without
/// a household (an instance admin's token) is `403 household-required`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HouseholdPrincipal {
    principal: Principal,
    household_id: HouseholdId,
}

impl HouseholdPrincipal {
    /// The household the token is bound to.
    #[must_use]
    pub const fn household_id(&self) -> HouseholdId {
        self.household_id
    }

    /// The caller.
    #[must_use]
    pub const fn principal(&self) -> &Principal {
        &self.principal
    }

    /// The caller, by value.
    #[must_use]
    pub fn into_principal(self) -> Principal {
        self.principal
    }
}

impl std::ops::Deref for HouseholdPrincipal {
    type Target = Principal;

    fn deref(&self) -> &Principal {
        &self.principal
    }
}

impl<S: Send + Sync> FromRequestParts<S> for HouseholdPrincipal {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let principal =
            <Principal as FromRequestParts<S>>::from_request_parts(parts, state).await?;
        let household_id = principal
            .household_id()
            .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
        Ok(Self {
            principal,
            household_id,
        })
    }
}

/// Mirrors axum's private check: `application/json` or any `application/*+json`.
fn is_json(content_type: Option<&http::HeaderValue>) -> bool {
    let Some(mime) = content_type.and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let essence = mime.split(';').next().unwrap_or_default().trim();
    essence.eq_ignore_ascii_case("application/json")
        || essence.split_once('/').is_some_and(|(ty, sub)| {
            ty.eq_ignore_ascii_case("application")
                && sub.len() >= 5
                && sub.as_bytes()[sub.len() - 5..].eq_ignore_ascii_case(b"+json")
        })
}

fn from_slice<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Problem> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = serde_path_to_error::deserialize(&mut deserializer).map_err(|error| {
        let mut pointer = String::new();
        for segment in error.path() {
            match segment {
                Segment::Seq { index } => {
                    pointer.push('/');
                    pointer.push_str(&index.to_string());
                }
                Segment::Map { key } | Segment::Enum { variant: key } => {
                    pointer.push('/');
                    push_escaped(&mut pointer, key);
                }
                // A location serde cannot name: point at the closest known parent.
                Segment::Unknown => break,
            }
        }
        Problem::validation([FieldError::new(pointer, error.into_inner().to_string())])
    })?;
    // Trailing characters after the document.
    deserializer
        .end()
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    Ok(value)
}

/// Appends one RFC 6901 reference token, escaping `~` and `/`.
fn push_escaped(pointer: &mut String, token: &str) {
    for c in token.chars() {
        match c {
            '~' => pointer.push_str("~0"),
            '/' => pointer.push_str("~1"),
            c => pointer.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::routing::{get, post};
    use http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;
    use crate::GlobalId;
    use crate::ids::Household;

    async fn send(app: Router, request: Request<Body>) -> (StatusCode, Value) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn path_app() -> Router {
        Router::new().route(
            "/households/{id}",
            get(|IdPath(id): IdPath<Household>| async move { id.to_string() }),
        )
    }

    #[tokio::test]
    async fn malformed_path_id_is_not_found() {
        let valid = "stube:core:household:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
        let response = path_app()
            .oneshot(
                Request::get(format!("/households/{valid}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        for id in [
            "stube:files:file:not-a-uuid",
            "stube:files:file:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10",
            "nonsense",
        ] {
            let (status, body) = send(
                path_app(),
                Request::get(format!("/households/{id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{id}");
            assert_eq!(body["type"], "urn:stube:problem:not-found", "{id}");
        }
    }

    #[derive(serde::Deserialize, serde::Serialize)]
    struct Folder {
        parent: GlobalId,
        tags: Vec<GlobalId>,
    }

    fn body_app() -> Router {
        Router::new().route(
            "/folders",
            post(|Json(folder): Json<Folder>| async move { Json(folder) }),
        )
    }

    fn post_json(body: &str) -> Request<Body> {
        Request::post("/folders")
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    #[tokio::test]
    async fn malformed_body_id_points_at_field() {
        let id = "stube:files:folder:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
        let valid = json!({"parent": id, "tags": [id]});
        let (status, body) = send(body_app(), post_json(&valid.to_string())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, valid);

        let cases = [
            (
                json!({"parent": "stube:files:folder:123", "tags": []}),
                "/parent",
            ),
            (json!({"parent": id, "tags": [id, "x"]}), "/tags/1"),
        ];
        for (input, pointer) in cases {
            let (status, body) = send(body_app(), post_json(&input.to_string())).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{input}");
            assert_eq!(body["type"], "urn:stube:problem:validation");
            assert_eq!(body["errors"][0]["pointer"], pointer, "{input}");
            assert!(body["errors"][0]["detail"].is_string());
        }

        let (status, body) = send(body_app(), post_json("{not json")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["type"], "urn:stube:problem:validation");

        let no_content_type = Request::post("/folders")
            .body(Body::from(valid.to_string()))
            .unwrap();
        let (status, body) = send(body_app(), no_content_type).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["errors"][0]["pointer"], "");
    }

    fn principal_with_household() -> Principal {
        use crate::ids::Account;
        Principal::mint(
            crate::PrincipalKind::User,
            crate::Jti::new("t1"),
            ["files:read"].into_iter().collect(),
        )
        .with_account_id(Id::<Account>::new())
        .with_household_id(Id::<Household>::new())
    }

    fn whoami_app() -> Router {
        Router::new()
            .route(
                "/required",
                get(|p: Principal| async move { p.token_id().as_str().to_owned() }),
            )
            .route(
                "/optional",
                get(|p: Option<Principal>| async move {
                    p.map_or_else(
                        || "anonymous".to_owned(),
                        |p| p.token_id().as_str().to_owned(),
                    )
                }),
            )
            .route(
                "/household",
                get(|p: HouseholdPrincipal| async move { p.household_id().to_string() }),
            )
    }

    fn get_as(path: &str, principal: Option<Principal>) -> Request<Body> {
        let mut request = Request::get(path).body(Body::empty()).unwrap();
        if let Some(principal) = principal {
            request.extensions_mut().insert(principal);
        }
        request
    }

    async fn text(app: Router, request: Request<Body>) -> (StatusCode, http::HeaderMap, String) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn principal_extractor_rejects_anonymous_with_401_problem() {
        for path in ["/required", "/household"] {
            let (status, headers, body) = text(whoami_app(), get_as(path, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
            assert_eq!(headers[CONTENT_TYPE], "application/problem+json", "{path}");
            assert_eq!(headers[http::header::WWW_AUTHENTICATE], "Bearer", "{path}");
            let body: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(body["type"], "urn:stube:problem:unauthenticated", "{path}");
        }
    }

    #[tokio::test]
    async fn principal_extractor_reads_principal_from_extensions() {
        let principal = principal_with_household();
        let household = principal.household_id().unwrap().to_string();

        let (status, _, body) =
            text(whoami_app(), get_as("/required", Some(principal.clone()))).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "t1"));
        let (status, _, body) =
            text(whoami_app(), get_as("/optional", Some(principal.clone()))).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "t1"));
        let (status, _, body) = text(whoami_app(), get_as("/optional", None)).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "anonymous"));
        let (status, _, body) = text(whoami_app(), get_as("/household", Some(principal))).await;
        assert_eq!((status, body), (StatusCode::OK, household));
    }

    #[tokio::test]
    async fn household_principal_without_household_is_403_household_required() {
        let admin = Principal::mint(
            crate::PrincipalKind::User,
            crate::Jti::new("admin"),
            ["instance:admin"].into_iter().collect(),
        );
        let (status, _, body) = text(whoami_app(), get_as("/household", Some(admin))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["type"], "urn:stube:problem:household-required");
    }

    #[test]
    fn pointer_escapes_tilde_and_slash() {
        let mut pointer = String::from("/");
        push_escaped(&mut pointer, "a/b~c");
        assert_eq!(pointer, "/a~1b~0c");
    }

    #[tokio::test]
    async fn unserializable_response_is_internal_problem() {
        let mut map = std::collections::HashMap::new();
        map.insert((1, 2), "pair keys are not JSON object keys");

        let response = Json(map).into_response();

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(response.headers()[CONTENT_TYPE], "application/problem+json");
    }

    #[tokio::test]
    async fn id_path_on_route_without_id_parameter_is_internal() {
        let app = Router::new().route(
            "/{a}/{b}",
            get(|IdPath(id): IdPath<Household>| async move { id.to_string() }),
        );
        let (status, body) = send(app, Request::get("/x/y").body(Body::empty()).unwrap()).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["type"], "urn:stube:problem:internal");
    }

    #[test]
    fn json_suffix_is_case_insensitive() {
        for (value, expected) in [
            ("application/json; charset=utf-8", true),
            ("application/vnd.api+JSON", true),
            ("Application/Problem+Json", true),
            ("text/json", false),
            ("application/json5", false),
        ] {
            assert_eq!(
                is_json(Some(&http::HeaderValue::from_static(value))),
                expected,
                "{value}"
            );
        }
    }
}
