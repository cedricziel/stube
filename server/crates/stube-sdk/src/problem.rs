//! RFC 9457 problem details: the one shape of every HTTP error.

use std::borrow::Cow;

use axum::response::{IntoResponse, Response};
use http::header::CONTENT_TYPE;
use http::{HeaderMap, HeaderValue, StatusCode};
use serde::ser::SerializeMap;
use serde_json::{Map, Value};

/// Whether `s` matches `[a-z][a-z0-9-]*`.
fn is_slug(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Media type of problem responses.
pub const PROBLEM_JSON: &str = "application/problem+json";

const CORE_NAMESPACE: &str = "urn:stube:problem:";

/// The complete registry of core problem types. Other crates define module types with
/// [`Problem::module`] or standard-registered types with [`Problem::standard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoreProblem {
    /// 400: the request is malformed or fails validation.
    Validation,
    /// 401: no valid credentials.
    Unauthenticated,
    /// 401: the operation needs a recent authentication.
    StepUpRequired,
    /// 403: the credentials are not bound to a household.
    HouseholdRequired,
    /// 403: the caller may not do this.
    Forbidden,
    /// 404: no such resource, or the caller may not know it exists.
    NotFound,
    /// 405: the resource does not support the method.
    MethodNotAllowed,
    /// 409: the request conflicts with the current state.
    Conflict,
    /// 410: a sync cursor is too old to compute changes from.
    CannotCalculateChanges,
    /// 412: a precondition (`If-Match`, …) failed.
    PreconditionFailed,
    /// 413: the request body is too large.
    PayloadTooLarge,
    /// 422: an idempotency key was reused with a different request.
    IdempotencyKeyReused,
    /// 429: too many requests.
    RateLimited,
    /// 500: an unexpected failure; details are only in the server log.
    Internal,
    /// 503: the server is starting or a dependency is unavailable.
    NotReady,
    /// 507: no storage left for the request.
    InsufficientStorage,
}

impl CoreProblem {
    /// Every core problem type.
    pub const ALL: [Self; 16] = [
        Self::Validation,
        Self::Unauthenticated,
        Self::StepUpRequired,
        Self::HouseholdRequired,
        Self::Forbidden,
        Self::NotFound,
        Self::MethodNotAllowed,
        Self::Conflict,
        Self::CannotCalculateChanges,
        Self::PreconditionFailed,
        Self::PayloadTooLarge,
        Self::IdempotencyKeyReused,
        Self::RateLimited,
        Self::Internal,
        Self::NotReady,
        Self::InsufficientStorage,
    ];

    /// The full type URI, `urn:stube:problem:<slug>`.
    #[must_use]
    pub const fn type_uri(self) -> &'static str {
        self.entry().0
    }

    /// The slug after `urn:stube:problem:`.
    #[must_use]
    pub fn slug(self) -> &'static str {
        &self.type_uri()[CORE_NAMESPACE.len()..]
    }

    /// The fixed HTTP status.
    #[must_use]
    pub const fn status(self) -> StatusCode {
        self.entry().1
    }

    /// The fixed human-readable title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        self.entry().2
    }

    /// (type URI, status, title).
    const fn entry(self) -> (&'static str, StatusCode, &'static str) {
        match self {
            Self::Validation => (
                "urn:stube:problem:validation",
                StatusCode::BAD_REQUEST,
                "Validation failed",
            ),
            Self::Unauthenticated => (
                "urn:stube:problem:unauthenticated",
                StatusCode::UNAUTHORIZED,
                "Authentication required",
            ),
            Self::StepUpRequired => (
                "urn:stube:problem:step-up-required",
                StatusCode::UNAUTHORIZED,
                "Recent authentication required",
            ),
            Self::HouseholdRequired => (
                "urn:stube:problem:household-required",
                StatusCode::FORBIDDEN,
                "Household required",
            ),
            Self::Forbidden => (
                "urn:stube:problem:forbidden",
                StatusCode::FORBIDDEN,
                "Forbidden",
            ),
            Self::NotFound => (
                "urn:stube:problem:not-found",
                StatusCode::NOT_FOUND,
                "Not found",
            ),
            Self::MethodNotAllowed => (
                "urn:stube:problem:method-not-allowed",
                StatusCode::METHOD_NOT_ALLOWED,
                "Method not allowed",
            ),
            Self::Conflict => (
                "urn:stube:problem:conflict",
                StatusCode::CONFLICT,
                "Conflict",
            ),
            Self::CannotCalculateChanges => (
                "urn:stube:problem:cannot-calculate-changes",
                StatusCode::GONE,
                "Cannot calculate changes",
            ),
            Self::PreconditionFailed => (
                "urn:stube:problem:precondition-failed",
                StatusCode::PRECONDITION_FAILED,
                "Precondition failed",
            ),
            Self::PayloadTooLarge => (
                "urn:stube:problem:payload-too-large",
                StatusCode::PAYLOAD_TOO_LARGE,
                "Payload too large",
            ),
            Self::IdempotencyKeyReused => (
                "urn:stube:problem:idempotency-key-reused",
                StatusCode::UNPROCESSABLE_ENTITY,
                "Idempotency key reused",
            ),
            Self::RateLimited => (
                "urn:stube:problem:rate-limited",
                StatusCode::TOO_MANY_REQUESTS,
                "Too many requests",
            ),
            Self::Internal => (
                "urn:stube:problem:internal",
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
            ),
            Self::NotReady => (
                "urn:stube:problem:not-ready",
                StatusCode::SERVICE_UNAVAILABLE,
                "Not ready",
            ),
            Self::InsufficientStorage => (
                "urn:stube:problem:insufficient-storage",
                StatusCode::INSUFFICIENT_STORAGE,
                "Insufficient storage",
            ),
        }
    }
}

/// One invalid field of a `validation` problem.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FieldError {
    /// RFC 6901 JSON Pointer to the field, e.g. `/parent` (empty for the whole document).
    pub pointer: String,
    /// What is wrong with it.
    pub detail: String,
}

impl FieldError {
    /// A field error at `pointer`.
    #[must_use]
    pub fn new(pointer: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            pointer: pointer.into(),
            detail: detail.into(),
        }
    }
}

/// An RFC 9457 problem document, returned as an `application/problem+json` response.
/// Boxed so that `Result<T, Problem>` stays small.
#[derive(Debug, Clone)]
pub struct Problem(Box<Repr>);

#[derive(Debug, Clone)]
struct Repr {
    type_: Cow<'static, str>,
    title: Cow<'static, str>,
    status: StatusCode,
    detail: Option<String>,
    extensions: Map<String, Value>,
    headers: HeaderMap,
    replayable: bool,
}

/// Marks the response of a refusal that must not be stored under an
/// `Idempotency-Key`: the same request may succeed later.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct NotReplayable;

impl Problem {
    /// Keeps the gateway from replaying this response to a retry.
    #[doc(hidden)]
    #[must_use]
    pub fn not_replayable(mut self) -> Self {
        self.0.replayable = false;
        self
    }

    /// A core problem with its fixed type, title and status.
    #[must_use]
    pub fn core(problem: CoreProblem) -> Self {
        // A full database fails like anything else, and this is where every failure ends up.
        if problem == CoreProblem::Internal && crate::database::full() {
            return Self::core(CoreProblem::InsufficientStorage)
                .with_extension("scope", crate::QuotaScope::Instance.as_str());
        }
        Self::new(
            Cow::Borrowed(problem.type_uri()),
            problem.status(),
            problem.title(),
        )
    }

    /// An `internal` problem for an unexpected error. The error is logged (the server
    /// redacts secrets and adds the trace id) and never reaches the client.
    #[must_use]
    pub fn internal(error: &(dyn std::error::Error + 'static)) -> Self {
        // The whole chain: the outermost message alone rarely says what went wrong.
        let mut chain = error.to_string();
        let mut source = error.source();
        while let Some(cause) = source {
            chain.push_str(": ");
            chain.push_str(&cause.to_string());
            source = cause.source();
        }
        tracing::error!(error = %chain, "internal error");
        crate::database::note(error);
        Self::core(CoreProblem::Internal)
    }

    /// A module-specific problem `urn:stube:problem:<module>:<slug>`; core crates use
    /// their reserved ids as `module`.
    ///
    /// # Panics
    ///
    /// If `module` or `slug` does not match `[a-z][a-z0-9-]*`, or `status` is not 4xx or
    /// 5xx. Both are programming errors; in a handler the panic becomes `internal`.
    #[must_use]
    pub fn module(
        module: &'static str,
        slug: &'static str,
        status: StatusCode,
        title: &'static str,
    ) -> Self {
        assert!(
            is_slug(module) && is_slug(slug),
            "invalid module problem type `{module}:{slug}`"
        );
        Self::new(
            Cow::Owned(format!("{CORE_NAMESPACE}{module}:{slug}")),
            status,
            title,
        )
    }

    /// A problem type registered by an IETF or IANA specification, used verbatim.
    ///
    /// # Panics
    ///
    /// If `status` is not 4xx or 5xx.
    #[must_use]
    pub fn standard(type_uri: &'static str, status: StatusCode, title: &'static str) -> Self {
        Self::new(Cow::Borrowed(type_uri), status, title)
    }

    /// A `validation` problem listing each invalid field. An empty list becomes one
    /// error for the whole document.
    #[must_use]
    pub fn validation(errors: impl IntoIterator<Item = FieldError>) -> Self {
        let mut errors: Vec<FieldError> = errors.into_iter().collect();
        if errors.is_empty() {
            errors.push(FieldError::new("", "the request is invalid"));
        }
        Self::core(CoreProblem::Validation).with_extension("errors", errors)
    }

    fn new(type_: Cow<'static, str>, status: StatusCode, title: &'static str) -> Self {
        assert!(
            status.is_client_error() || status.is_server_error(),
            "a problem needs a 4xx or 5xx status, not {status}"
        );
        Self(Box::new(Repr {
            type_,
            title: Cow::Borrowed(title),
            status,
            detail: None,
            extensions: Map::new(),
            headers: HeaderMap::new(),
            replayable: true,
        }))
    }

    /// Adds a `detail` that says more than the title. An empty detail or one equal to
    /// the title is dropped.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        if !detail.is_empty() && detail != self.0.title {
            self.0.detail = Some(detail);
        }
        self
    }

    /// Adds an extension member. Members named like an RFC 9457 member are ignored.
    #[must_use]
    pub fn with_extension(mut self, key: &str, value: impl serde::Serialize) -> Self {
        if !matches!(key, "type" | "title" | "status" | "detail" | "instance") {
            // A value that cannot be represented as JSON is dropped rather than failing
            // the error response itself.
            if let Ok(value) = serde_json::to_value(value) {
                self.0.extensions.insert(key.to_owned(), value);
            }
        }
        self
    }

    /// Adds a response header, such as `Allow` or `Retry-After`.
    #[must_use]
    pub fn with_header(mut self, name: http::HeaderName, value: HeaderValue) -> Self {
        self.0.headers.append(name, value);
        self
    }

    /// The type URI.
    #[must_use]
    pub fn type_uri(&self) -> &str {
        &self.0.type_
    }

    /// The title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.0.title
    }

    /// The HTTP status.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.0.status
    }

    /// The detail, if any.
    #[must_use]
    pub fn detail(&self) -> Option<&str> {
        self.0.detail.as_deref()
    }

    /// The extension members.
    #[must_use]
    pub const fn extensions(&self) -> &Map<String, Value> {
        &self.0.extensions
    }
}

impl serde::Serialize for Problem {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("type", &self.0.type_)?;
        map.serialize_entry("title", &self.0.title)?;
        map.serialize_entry("status", &self.0.status.as_u16())?;
        if let Some(detail) = &self.0.detail {
            map.serialize_entry("detail", detail)?;
        }
        for (key, value) in &self.0.extensions {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        // Serializing a map of strings and JSON values cannot fail.
        let body = serde_json::to_vec(&self).unwrap_or_default();
        let mut response = (self.0.status, body).into_response();
        if self.0.type_ == CoreProblem::InsufficientStorage.type_uri()
            && self.0.extensions.contains_key("scope")
        {
            response
                .extensions_mut()
                .insert(crate::database::NamesFullStorage);
        }
        let headers = response.headers_mut();
        headers.extend(self.0.headers);
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        if !self.0.replayable {
            response.extensions_mut().insert(NotReplayable);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;
    use serde_json::json;

    use super::*;

    async fn render(problem: Problem) -> (StatusCode, HeaderMap, Value) {
        let response = problem.into_response();
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn problem_response_has_problem_json_content_type_and_status() {
        for problem in CoreProblem::ALL {
            let (status, headers, body) = render(Problem::core(problem)).await;

            assert_eq!(status, problem.status(), "{problem:?}");
            assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON, "{problem:?}");
            assert_eq!(body["status"], status.as_u16(), "{problem:?}");
            assert_eq!(body["type"], problem.type_uri(), "{problem:?}");
        }
    }

    #[tokio::test]
    async fn renders_rfc9457_members() {
        let (status, headers, body) = render(Problem::core(CoreProblem::Conflict)).await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON);
        assert_eq!(
            body,
            json!({"type": "urn:stube:problem:conflict", "title": "Conflict", "status": 409})
        );

        let (_, _, body) = render(
            Problem::core(CoreProblem::NotReady)
                .with_detail("database is starting")
                .with_extension("checks", json!({"database": "failing"}))
                .with_extension("status", 200),
        )
        .await;
        assert_eq!(
            body,
            json!({
                "type": "urn:stube:problem:not-ready",
                "title": "Not ready",
                "status": 503,
                "detail": "database is starting",
                "checks": {"database": "failing"},
            })
        );
    }

    #[test]
    fn core_registry_maps_each_slug_to_its_status() {
        let expected = [
            ("validation", 400),
            ("unauthenticated", 401),
            ("step-up-required", 401),
            ("household-required", 403),
            ("forbidden", 403),
            ("not-found", 404),
            ("method-not-allowed", 405),
            ("conflict", 409),
            ("cannot-calculate-changes", 410),
            ("precondition-failed", 412),
            ("payload-too-large", 413),
            ("idempotency-key-reused", 422),
            ("rate-limited", 429),
            ("internal", 500),
            ("not-ready", 503),
            ("insufficient-storage", 507),
        ];

        let actual: Vec<_> = CoreProblem::ALL
            .iter()
            .map(|p| {
                let problem = Problem::core(*p);
                assert_ne!(problem.title(), "");
                assert_eq!(
                    problem.type_uri(),
                    format!("urn:stube:problem:{}", p.slug())
                );
                (p.slug(), problem.status().as_u16())
            })
            .collect();

        assert_eq!(actual, expected);
    }

    #[tokio::test]
    async fn validation_lists_json_pointers() {
        let problem = Problem::validation([
            FieldError::new("/name", "must not be empty"),
            FieldError::new("/size", "must not be negative"),
        ]);

        let (status, _, body) = render(problem).await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["type"], "urn:stube:problem:validation");
        assert_eq!(
            body["errors"],
            json!([
                {"pointer": "/name", "detail": "must not be empty"},
                {"pointer": "/size", "detail": "must not be negative"},
            ])
        );
    }

    #[tokio::test]
    async fn module_problem_type_is_namespaced() {
        let problem = Problem::module(
            "files",
            "quota-exceeded",
            StatusCode::INSUFFICIENT_STORAGE,
            "Quota exceeded",
        );

        let (status, _, body) = render(problem).await;

        assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(body["type"], "urn:stube:problem:files:quota-exceeded");
        assert_eq!(body["status"], 507);
    }

    #[tokio::test]
    async fn standard_type_uri_is_used_verbatim() {
        let uri = "https://iana.org/assignments/http-problem-types#mismatching-upload-offset";
        let problem = Problem::standard(uri, StatusCode::CONFLICT, "Mismatching upload offset");

        let (status, _, body) = render(problem).await;

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["type"], uri);
    }

    #[test]
    fn module_slug_is_not_length_capped() {
        let slug = "upload-offset-does-not-match-server-state";
        let problem = Problem::module("files", slug, StatusCode::CONFLICT, "Mismatch");
        assert_eq!(
            problem.type_uri(),
            format!("urn:stube:problem:files:{slug}")
        );
    }

    #[test]
    #[should_panic(expected = "invalid module problem type")]
    fn module_problem_rejects_invalid_segments() {
        let _ = Problem::module("files:quota", "x", StatusCode::CONFLICT, "Bad");
    }

    #[test]
    #[should_panic(expected = "4xx or 5xx")]
    fn problem_rejects_non_error_status() {
        let _ = Problem::module("files", "moved", StatusCode::FOUND, "Moved");
    }

    #[test]
    fn empty_validation_points_at_document_and_empty_detail_is_dropped() {
        let problem = Problem::validation([]);
        assert_eq!(problem.extensions()["errors"][0]["pointer"], "");

        let problem = Problem::core(CoreProblem::Conflict)
            .with_detail("")
            .with_extension("instance", 42);
        assert_eq!(problem.detail(), None);
        assert!(!problem.extensions().contains_key("instance"));
        let problem = Problem::core(CoreProblem::Conflict).with_detail("Conflict");
        assert_eq!(problem.detail(), None);
    }
}
