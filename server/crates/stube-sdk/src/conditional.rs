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
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};

use crate::problem::{CoreProblem, Problem};

/// The content codings whose name the compression layer appends to an entity tag.
pub const ETAG_CODINGS: [&str; 3] = ["zstd", "br", "gzip"];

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

    /// A tag with a content-derived opaque value, such as a hash; `None` unless every
    /// character is allowed in an entity tag (`!` and `#` to `~`).
    #[must_use]
    pub fn new(opaque: impl Into<String>) -> Option<Self> {
        let opaque = opaque.into();
        (!opaque.is_empty() && is_etagc(&opaque)).then_some(Self(opaque))
    }

    /// Reads a single strong tag, such as a response's `ETag` header; `None` for a weak,
    /// listed or malformed value.
    #[must_use]
    pub fn parse(value: &HeaderValue) -> Option<Self> {
        match parse_tags(value.to_str().ok()?)?.as_slice() {
            [
                Tag {
                    weak: false,
                    opaque,
                },
            ] => Some(Self(opaque.clone())),
            _ => None,
        }
    }

    /// The opaque tag, without quotes.
    #[must_use]
    pub fn opaque(&self) -> &str {
        &self.0
    }

    /// The tag of this representation encoded with `coding` (`"v"` becomes
    /// `"v-gzip"`); `None` for a coding outside [`ETAG_CODINGS`], which the conditional
    /// headers could not map back.
    #[must_use]
    pub fn with_coding(&self, coding: &str) -> Option<Self> {
        ETAG_CODINGS
            .contains(&coding)
            .then(|| Self(format!("{}-{coding}", self.0)))
    }

    /// The header value, with quotes.
    #[must_use]
    pub fn header_value(&self) -> HeaderValue {
        // Built from entity-tag characters only, so always a valid header value.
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
    /// A list of entity tags; empty when the header does not parse, so it matches
    /// nothing.
    Tags(Vec<Tag>),
}

impl Condition {
    /// The tag that names `current`, ignoring a coding suffix (`*` names it as is);
    /// `strong` comparison never matches a weak tag.
    fn matching(&self, current: &ETag, strong: bool) -> Option<ETag> {
        match self {
            Self::Any => Some(current.clone()),
            Self::Tags(tags) => {
                let base = strip_coding(current.opaque());
                tags.iter()
                    .find(|tag| !(strong && tag.weak) && strip_coding(&tag.opaque) == base)
                    .map(|tag| ETag(tag.opaque.clone()))
            }
        }
    }
}

/// The `If-Match` precondition of a write; `check` it against the current tag before
/// changing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfMatch(Option<Condition>);

impl IfMatch {
    /// Passes when the header is absent, is `*`, or lists `current` (strong comparison,
    /// ignoring a coding suffix).
    ///
    /// # Errors
    ///
    /// `412 precondition-failed` otherwise, including for a malformed header.
    pub fn check(&self, current: &ETag) -> Result<(), Problem> {
        match &self.0 {
            Some(condition) if condition.matching(current, true).is_none() => {
                Err(Problem::core(CoreProblem::PreconditionFailed))
            }
            _ => Ok(()),
        }
    }

    /// The check for a resource that does not exist (a create by `PUT`): passes only
    /// when the header is absent, since `*` and every tag name an existing resource.
    ///
    /// # Errors
    ///
    /// `412 precondition-failed` when the request carries `If-Match`.
    pub fn check_missing(&self) -> Result<(), Problem> {
        match self.0 {
            Some(_) => Err(Problem::core(CoreProblem::PreconditionFailed)),
            None => Ok(()),
        }
    }
}

/// Matches only `version`: for a write that rests on what the server itself just read.
impl From<ETag> for IfMatch {
    fn from(version: ETag) -> Self {
        Self(Some(Condition::Tags(vec![Tag {
            weak: false,
            opaque: version.0,
        }])))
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

/// The `If-None-Match` condition of a request; `check` it against the current tag
/// before building the body or changing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfNoneMatch {
    condition: Option<Condition>,
    /// `GET` or `HEAD`: a match is `304`; on other methods it is `412` (RFC 9110
    /// §13.1.2).
    read: bool,
}

impl IfNoneMatch {
    /// Passes when the header is absent or malformed, or lists no tag equal to `current`
    /// (weak comparison, ignoring a coding suffix). A resource that does not exist
    /// passes every `If-None-Match`, so creates need no check.
    ///
    /// # Errors
    ///
    /// On `GET` and `HEAD`, [`NotModified`] with the tag the client sent (so a cached
    /// compressed copy is refreshed); on other methods `412 precondition-failed`.
    pub fn check(&self, current: &ETag) -> Result<(), IfNoneMatchFailed> {
        match self
            .condition
            .as_ref()
            .and_then(|c| c.matching(current, false))
        {
            None => Ok(()),
            Some(tag) if self.read => Err(IfNoneMatchFailed::NotModified(NotModified(tag))),
            Some(_) => Err(IfNoneMatchFailed::PreconditionFailed(Problem::core(
                CoreProblem::PreconditionFailed,
            ))),
        }
    }
}

/// Why an [`IfNoneMatch`] check stopped the request.
#[derive(Debug)]
pub enum IfNoneMatchFailed {
    /// A read of an unchanged resource.
    NotModified(NotModified),
    /// A write whose condition matched.
    PreconditionFailed(Problem),
}

impl IntoResponse for IfNoneMatchFailed {
    fn into_response(self) -> Response {
        match self {
            Self::NotModified(not_modified) => not_modified.into_response(),
            Self::PreconditionFailed(problem) => problem.into_response(),
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for IfNoneMatch {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Infallible>> + Send {
        std::future::ready(Ok(Self {
            condition: condition(&parts.headers, &IF_NONE_MATCH),
            read: parts.method == Method::GET || parts.method == Method::HEAD,
        }))
    }
}

/// `304 Not Modified` with the matched `ETag` and no body. A handler whose `200` sends
/// caching headers (`Cache-Control`, `Vary`, …) adds them to this response too
/// (RFC 9110 §15.4.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotModified(pub ETag);

impl IntoResponse for NotModified {
    fn into_response(self) -> Response {
        (StatusCode::NOT_MODIFIED, self.0, ()).into_response()
    }
}

fn strip_coding(opaque: &str) -> &str {
    ETAG_CODINGS
        .iter()
        .find_map(|coding| opaque.strip_suffix(coding)?.strip_suffix('-'))
        .unwrap_or(opaque)
}

/// Every value of `name`, joined as one list (RFC 9110 §5.3). A line that does not parse
/// contributes nothing; a header with no usable line matches nothing.
fn condition(headers: &HeaderMap, name: &HeaderName) -> Option<Condition> {
    if !headers.contains_key(name) {
        return None;
    }
    let mut tags = Vec::new();
    for value in headers.get_all(name) {
        let Ok(value) = value.to_str() else {
            continue;
        };
        if value.trim() == "*" {
            return Some(Condition::Any);
        }
        tags.extend(parse_tags(value).unwrap_or_default());
    }
    Some(Condition::Tags(tags))
}

/// etagc: `!` and `#` to `~` (obs-text is not accepted).
fn is_etagc(opaque: &str) -> bool {
    opaque
        .bytes()
        .all(|b| b == 0x21 || (0x23..=0x7e).contains(&b))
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
        if !is_etagc(opaque) {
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

    #[test]
    fn a_condition_on_a_version_matches_only_that_version() {
        let condition = IfMatch::from(ETag::strong(8));
        assert!(condition.check(&ETag::strong(8)).is_ok());
        assert!(condition.check(&ETag::strong(9)).is_err());
    }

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
                    Ok::<_, IfNoneMatchFailed>((ETag::strong(8), "body"))
                })
                .put(|condition: IfNoneMatch| async move {
                    condition.check(&ETag::strong(8))?;
                    Ok::<_, IfNoneMatchFailed>("replaced")
                }),
            )
            .route(
                "/missing",
                axum::routing::put(|condition: IfMatch| async move {
                    condition.check_missing()?;
                    Ok::<_, Problem>("created")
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
        for (value, echoed) in [
            (r#""8""#, r#""8""#),
            (r#"W/"8-gzip""#, r#""8-gzip""#),
            (r#""1", "8""#, r#""8""#),
            ("*", r#""8""#),
        ] {
            let (status, headers, body) = send("GET", "/r/read", ("if-none-match", value)).await;
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{value}");
            assert_eq!(headers[ETAG], echoed, "{value}");
            assert_eq!(body, "");
        }
        for value in [r#""7""#, "garbage"] {
            let (status, _, body) = send("GET", "/r/read", ("if-none-match", value)).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "body"), "{value}");
        }
    }

    #[tokio::test]
    async fn if_none_match_on_a_write_is_412() {
        let (status, _, body) = send("PUT", "/r/read", ("if-none-match", "*")).await;
        assert_eq!(status, StatusCode::PRECONDITION_FAILED);
        assert!(body.contains("urn:stube:problem:precondition-failed"));
        let (status, _, body) = send("PUT", "/r/read", ("if-none-match", r#""7""#)).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "replaced"));
    }

    #[tokio::test]
    async fn if_match_on_a_missing_resource_is_412() {
        for value in ["*", r#""8""#] {
            let (status, _, _) = send("PUT", "/missing", ("if-match", value)).await;
            assert_eq!(status, StatusCode::PRECONDITION_FAILED, "{value}");
        }
        let (status, _, body) = send("PUT", "/missing", ("x-other", "1")).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "created"));
    }

    #[test]
    fn bad_header_lines_are_skipped() {
        let mut headers = HeaderMap::new();
        headers.append(IF_MATCH, HeaderValue::from_static("garbage"));
        headers.append(IF_MATCH, HeaderValue::from_static(r#""8""#));
        assert!(
            IfMatch(condition(&headers, &IF_MATCH))
                .check(&ETag::strong(8))
                .is_ok()
        );
        headers.append(IF_MATCH, HeaderValue::from_static("*"));
        assert_eq!(condition(&headers, &IF_MATCH), Some(Condition::Any));
        let mut only_bad = HeaderMap::new();
        only_bad.append(IF_MATCH, HeaderValue::from_static("garbage"));
        assert!(
            IfMatch(condition(&only_bad, &IF_MATCH))
                .check(&ETag::strong(8))
                .is_err()
        );
    }

    #[test]
    fn opaque_etags_are_validated_and_parsed() {
        let hash = ETag::new("af1349b9f5f9a1a6a0404dea36dcc949").unwrap();
        assert_eq!(ETag::parse(&hash.header_value()), Some(hash));
        assert_eq!(ETag::new("has space"), None);
        assert_eq!(ETag::new(""), None);
        assert_eq!(ETag::parse(&HeaderValue::from_static(r#"W/"8""#)), None);
        assert_eq!(ETag::parse(&HeaderValue::from_static(r#""8", "9""#)), None);
    }

    #[test]
    fn coded_etag_is_matched_back() {
        let gzip = ETag::strong(8).with_coding("gzip").unwrap();
        assert_eq!(gzip.opaque(), "8-gzip");
        assert_eq!(ETag::strong(8).with_coding("deflate"), None);
        let header = gzip.header_value();
        let mut headers = HeaderMap::new();
        headers.insert(IF_MATCH, header);
        assert!(
            IfMatch(condition(&headers, &IF_MATCH))
                .check(&ETag::strong(8))
                .is_ok()
        );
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
