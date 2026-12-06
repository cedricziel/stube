//! Request extractors that fail with problem responses.

use std::str::FromStr;

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, RawPathParams, Request};
use axum::response::{IntoResponse, Response};
use http::header::CONTENT_TYPE;
use http::request::Parts;
use serde::de::DeserializeOwned;
use serde_path_to_error::Segment;

use crate::ids::{Id, IdKind};
use crate::problem::{CoreProblem, FieldError, Problem};

/// Extracts a typed ID from the route's only path parameter, or from the one named `id`.
/// Any missing, malformed or mistyped ID is `404 not-found`: a client cannot tell an ID
/// that does not parse from one that does not exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdPath<K: IdKind>(pub Id<K>);

impl<K: IdKind, S: Send + Sync> FromRequestParts<S> for IdPath<K> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let not_found = || Problem::core(CoreProblem::NotFound);
        let params = RawPathParams::from_request_parts(parts, state)
            .await
            .map_err(|_| not_found())?;
        let mut iter = params.iter();
        let value = match (iter.next(), iter.next()) {
            (Some((_, value)), None) => value,
            _ => params
                .iter()
                .find_map(|(name, value)| (name == "id").then_some(value))
                .ok_or_else(not_found)?,
        };
        Id::from_str(value).map(Self).map_err(|_| not_found())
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
        axum::Json(self.0).into_response()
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
            ty.eq_ignore_ascii_case("application") && sub.ends_with("+json")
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
                Segment::Unknown => {}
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

    #[test]
    fn pointer_escapes_tilde_and_slash() {
        let mut pointer = String::from("/");
        push_escaped(&mut pointer, "a/b~c");
        assert_eq!(pointer, "/a~1b~0c");
    }
}
