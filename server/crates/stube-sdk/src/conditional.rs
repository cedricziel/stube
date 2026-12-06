//! Conditional requests (RFC 9110 §13): strong `ETag`s for versioned resources,
//! `If-Match` for writes and `If-None-Match` for reads.
//!
//! The gateway's compression layer rewrites a strong `"v"` to `"v-<coding>"` when it
//! encodes a body (distinct validators per representation, RFC 9110 §8.8.3); the
//! comparisons here strip a trailing `-zstd`, `-br` or `-gzip`, so a validator from a
//! compressed read works for a write. Handlers check conditions after their permission
//! check, so a caller who cannot see an object gets `404`, never `412` or `304`.

use std::convert::Infallible;

use axum::extract::FromRequestParts;
use axum::response::{IntoResponse, IntoResponseParts, Response, ResponseParts};
use http::header::{ETAG, IF_MATCH, IF_NONE_MATCH};
use http::request::Parts;
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};

use crate::problem::{CoreProblem, Problem};

/// The content codings the compression layer appends to an entity tag.
const CODING_SUFFIXES: [&str; 3] = ["-zstd", "-br", "-gzip"];

/// A strong entity tag of a versioned resource; return it with the response, as in
/// `(etag, Json(body))`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ETag(String);

impl ETag {
    /// The tag of `version`: `"<version>"`.
    #[must_use]
    pub fn strong(version: u64) -> Self {
        Self(version.to_string())
    }

    /// The opaque tag, without quotes.
    #[must_use]
    pub fn opaque(&self) -> &str {
        &self.0
    }

    /// The header value, with quotes.
    #[must_use]
    pub fn header_value(&self) -> HeaderValue {
        // Built from a decimal number, so always a valid header value.
        HeaderValue::from_str(&format!("\"{}\"", self.0))
            .unwrap_or(HeaderValue::from_static("\"\""))
    }
}

impl IntoResponseParts for ETag {
    type Error = Infallible;

    fn into_response_parts(self, mut res: ResponseParts) -> Result<ResponseParts, Infallible> {
        res.headers_mut().insert(ETAG, self.header_value());
        Ok(res)
    }
}

/// One entity tag of a condition header.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tag {
    weak: bool,
    opaque: String,
}

/// A parsed `If-Match` or `If-None-Match`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Condition {
    /// `*`.
    Any,
    /// A list of entity tags.
    Tags(Vec<Tag>),
    /// The header is present but does not parse.
    Malformed,
}

/// The `If-Match` precondition of a write; `check` it against the current tag before
/// changing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfMatch(Option<Condition>);

impl IfMatch {
    /// Whether the request carried `If-Match`.
    #[must_use]
    pub const fn is_present(&self) -> bool {
        self.0.is_some()
    }

    /// Passes when the header is absent, is `*`, or lists `current` (strong comparison,
    /// ignoring a coding suffix).
    ///
    /// # Errors
    ///
    /// `412 precondition-failed` otherwise, including for a malformed header.
    pub fn check(&self, current: &ETag) -> Result<(), Problem> {
        let matches = match &self.0 {
            None | Some(Condition::Any) => true,
            Some(Condition::Tags(tags)) => tags
                .iter()
                .any(|tag| !tag.weak && same(&tag.opaque, current)),
            Some(Condition::Malformed) => false,
        };
        if matches {
            Ok(())
        } else {
            Err(Problem::core(CoreProblem::PreconditionFailed))
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for IfMatch {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Infallible>> + Send {
        std::future::ready(Ok(Self(condition(&parts.headers, &IF_MATCH))))
    }
}

/// The `If-None-Match` condition of a read; `check` it against the current tag before
/// building the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfNoneMatch(Option<Condition>);

impl IfNoneMatch {
    /// Passes when the header is absent or malformed, or lists no tag equal to `current`
    /// (weak comparison, ignoring a coding suffix).
    ///
    /// # Errors
    ///
    /// [`NotModified`] when the client's copy is current.
    pub fn check(&self, current: &ETag) -> Result<(), NotModified> {
        let matches = match &self.0 {
            None | Some(Condition::Malformed) => false,
            Some(Condition::Any) => true,
            Some(Condition::Tags(tags)) => tags.iter().any(|tag| same(&tag.opaque, current)),
        };
        if matches {
            Err(NotModified(current.clone()))
        } else {
            Ok(())
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for IfNoneMatch {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Infallible>> + Send {
        std::future::ready(Ok(Self(condition(&parts.headers, &IF_NONE_MATCH))))
    }
}

/// `304 Not Modified` with the current `ETag` and no body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotModified(pub ETag);

impl IntoResponse for NotModified {
    fn into_response(self) -> Response {
        (StatusCode::NOT_MODIFIED, self.0, ()).into_response()
    }
}

/// Whether a client's opaque tag names `current`, ignoring a coding suffix on either.
fn same(opaque: &str, current: &ETag) -> bool {
    strip_coding(opaque) == strip_coding(current.opaque())
}

fn strip_coding(opaque: &str) -> &str {
    CODING_SUFFIXES
        .iter()
        .find_map(|suffix| opaque.strip_suffix(suffix))
        .unwrap_or(opaque)
}

/// Every value of `name`, joined as one list (RFC 9110 §5.3).
fn condition(headers: &HeaderMap, name: &HeaderName) -> Option<Condition> {
    let mut values = headers.get_all(name).iter().peekable();
    values.peek()?;
    let mut tags = Vec::new();
    for value in values {
        let Ok(value) = value.to_str() else {
            return Some(Condition::Malformed);
        };
        if value.trim() == "*" {
            return Some(Condition::Any);
        }
        match parse_tags(value) {
            Some(parsed) => tags.extend(parsed),
            None => return Some(Condition::Malformed),
        }
    }
    Some(Condition::Tags(tags))
}

/// Parses `#entity-tag` (RFC 9110 §8.8.3); `None` when malformed or empty.
fn parse_tags(value: &str) -> Option<Vec<Tag>> {
    let mut tags = Vec::new();
    let mut rest = value;
    loop {
        rest = rest.trim_start_matches([' ', '\t', ',']);
        if rest.is_empty() {
            break;
        }
        let (weak, quoted) = match rest.strip_prefix("W/") {
            Some(after) => (true, after),
            None => (false, rest),
        };
        let body = quoted.strip_prefix('"')?;
        let end = body.find('"')?;
        let opaque = &body[..end];
        // etagc: %x21 / %x23-7E / obs-text; `to_str` already excluded obs-text.
        if !opaque
            .bytes()
            .all(|b| b == 0x21 || (0x23..=0x7e).contains(&b))
        {
            return None;
        }
        tags.push(Tag {
            weak,
            opaque: opaque.to_owned(),
        });
        rest = body[end + 1..].trim_start_matches([' ', '\t']);
        if !(rest.is_empty() || rest.starts_with(',')) {
            return None;
        }
    }
    (!tags.is_empty()).then_some(tags)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::routing::{get, patch};
    use http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

    /// A resource at version 8.
    fn app() -> Router {
        Router::new()
            .route(
                "/r",
                patch(|condition: IfMatch| async move {
                    condition.check(&ETag::strong(8))?;
                    Ok::<_, Problem>((ETag::strong(9), "updated"))
                }),
            )
            .route(
                "/r/read",
                get(|condition: IfNoneMatch| async move {
                    condition.check(&ETag::strong(8))?;
                    Ok::<_, NotModified>((ETag::strong(8), "body"))
                }),
            )
    }

    async fn send(
        method: &str,
        path: &str,
        header: (&str, &str),
    ) -> (StatusCode, HeaderMap, String) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header.0, header.1)
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn if_match_mismatch_returns_412_precondition_failed() {
        for value in [r#""7""#, r#"W/"8""#, r#""7", "80""#, "garbage", r#""8"x"#] {
            let (status, headers, body) = send("PATCH", "/r", ("if-match", value)).await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED, "{value}");
            assert_eq!(headers["content-type"], "application/problem+json");
            assert!(
                body.contains("urn:stube:problem:precondition-failed"),
                "{value}"
            );
        }
    }

    #[tokio::test]
    async fn if_match_star_matches_existing() {
        for value in ["*", r#""8""#, r#""7", "8""#] {
            let (status, headers, _) = send("PATCH", "/r", ("if-match", value)).await;
            assert_eq!(status, StatusCode::OK, "{value}");
            assert_eq!(headers[ETAG], r#""9""#);
        }
        let (status, _, _) = send("PATCH", "/r", ("x-other", "1")).await;
        assert_eq!(status, StatusCode::OK, "absent If-Match");
    }

    #[tokio::test]
    async fn if_match_accepts_gzip_suffixed_etag() {
        for value in [r#""8-gzip""#, r#""8-br""#, r#""8-zstd""#] {
            let (status, _, body) = send("PATCH", "/r", ("if-match", value)).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::OK, "updated"),
                "{value}"
            );
        }
        let (status, _, _) = send("PATCH", "/r", ("if-match", r#""8-deflate""#)).await;
        assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    }

    #[tokio::test]
    async fn if_none_match_hit_returns_304_with_etag() {
        for value in [r#""8""#, r#"W/"8-gzip""#, r#""1", "8""#, "*"] {
            let (status, headers, body) = send("GET", "/r/read", ("if-none-match", value)).await;
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{value}");
            assert_eq!(headers[ETAG], r#""8""#);
            assert_eq!(body, "");
        }
        for value in [r#""7""#, "garbage"] {
            let (status, _, body) = send("GET", "/r/read", ("if-none-match", value)).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "body"), "{value}");
        }
    }

    #[test]
    fn tags_with_commas_parse() {
        assert_eq!(
            parse_tags(r#""a,b" , W/"c""#),
            Some(vec![
                Tag {
                    weak: false,
                    opaque: "a,b".into()
                },
                Tag {
                    weak: true,
                    opaque: "c".into()
                },
            ])
        );
        assert_eq!(parse_tags(""), None);
        assert_eq!(parse_tags(r#""a"b"#), None);
    }
}
