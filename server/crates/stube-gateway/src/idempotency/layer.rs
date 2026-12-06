//! The idempotency layer (design §3 layer 13, §8): runs a mutation with an
//! `Idempotency-Key` at most once per (household, principal, client, key) and replays
//! its stored response on retry.
//!
//! It runs after the household binding, so the principal is known, and outside the
//! timeout, so a timed-out request is seen as a 5xx and its record discarded; a
//! panicking request discards its record before the panic goes on to the outer
//! catcher. Compression runs outside it, so stored bodies are never encoded.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::middleware::{self, Next};
use axum::response::Response;
use futures_util::FutureExt;
use http::header::{CONTENT_TYPE, ETAG, LOCATION};
use http::{HeaderName, HeaderValue, Method};
use stube_sdk::{
    CoreProblem, IdemBegin, IdemKey, Idempotency, IdempotencyMode, Principal, Problem,
    StoredResponse,
};

use super::rest_fingerprint;
use crate::errors::rejection;
use crate::limits::entry;

/// The request header carrying the key.
pub const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

/// The response header marking a replay.
pub const IDEMPOTENCY_REPLAYED: HeaderName = HeaderName::from_static("idempotency-replayed");

/// Responses above this size are not stored: a retry runs the request again.
const MAX_STORED_BODY: usize = 1024 * 1024;

/// The response headers a replay repeats (spec: `Content-Type`, `Location`, `ETag`).
const STORED_HEADERS: [HeaderName; 3] = [CONTENT_TYPE, LOCATION, ETAG];

/// The longest key, in characters (spec: 1 to 255).
const MAX_KEY_LEN: usize = 255;

/// Puts the idempotency layer around `routes`, which must already carry the timeout
/// layer. The route lookup and household binding layers must wrap the result.
pub(crate) fn with_idempotency(routes: Router, service: Arc<dyn Idempotency>) -> Router {
    routes.layer(middleware::from_fn_with_state(service, idempotency))
}

async fn idempotency(
    State(service): State<Arc<dyn Idempotency>>,
    request: Request,
    next: Next,
) -> Response {
    let mode = match entry(&request) {
        Ok(entry) => entry.meta.idempotency,
        Err(response) => return response,
    };
    let unsafe_method = matches!(
        *request.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let has_household = request
        .extensions()
        .get::<Principal>()
        .is_some_and(|principal| principal.household_id().is_some());
    if !unsafe_method
        || mode == IdempotencyMode::None
        || !has_household
        || !request.headers().contains_key(IDEMPOTENCY_KEY)
    {
        return next.run(request).await;
    }
    let Some(key) = parse_key(request.headers().get_all(IDEMPOTENCY_KEY).iter()) else {
        return rejection(
            Problem::core(CoreProblem::Validation)
                .with_detail("Idempotency-Key must be one quoted string of 1 to 255 characters"),
        );
    };

    let (parts, body) = request.into_parts();
    // The body limit layer outside turns an overlong body into 413.
    let Ok(body) = axum::body::to_bytes(body, usize::MAX).await else {
        return rejection(Problem::core(CoreProblem::Validation));
    };
    let Some(principal) = parts.extensions.get::<Principal>() else {
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let fingerprint = rest_fingerprint(&parts, &body);
    let begun = service
        .begin(IdemKey {
            principal,
            key: &key,
            fingerprint,
            sealed: mode == IdempotencyMode::ReplaySealed,
        })
        .await;
    let ticket = match begun {
        Ok(IdemBegin::Execute(ticket)) => ticket,
        Ok(IdemBegin::Replay(stored)) => return replay(stored),
        Ok(_) => {
            tracing::error!("unknown idempotency outcome");
            return rejection(Problem::core(CoreProblem::Internal));
        }
        Err(problem) => return rejection(problem),
    };

    let run = next.run(Request::from_parts(parts, Body::from(body)));
    let response = match AssertUnwindSafe(run).catch_unwind().await {
        Ok(response) => response,
        Err(panic) => {
            service.abandon(ticket).await;
            std::panic::resume_unwind(panic);
        }
    };
    // Too large to store: sent as it comes, and a retry runs again.
    if response.body().size_hint().lower() > MAX_STORED_BODY as u64 {
        service.abandon(ticket).await;
        return response;
    }
    let (parts, body) = response.into_parts();
    let body = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(body) => body,
        Err(error) => {
            service.abandon(ticket).await;
            tracing::error!(%error, "reading a response to store failed");
            return rejection(Problem::core(CoreProblem::Internal));
        }
    };
    // 5xx (timeouts included) and oversized bodies: a retry runs again.
    if parts.status.is_server_error() || body.len() > MAX_STORED_BODY {
        service.abandon(ticket).await;
    } else {
        let stored = StoredResponse {
            status: parts.status.as_u16(),
            headers: STORED_HEADERS
                .iter()
                .filter_map(|name| {
                    let value = parts.headers.get(name)?.to_str().ok()?;
                    Some((name.as_str().to_owned(), value.to_owned()))
                })
                .collect(),
            body: body.clone(),
        };
        // The request ran: its response goes out even when it cannot be stored.
        if let Err(problem) = service.complete(ticket, &stored).await {
            tracing::error!(?problem, "storing an idempotent response failed");
        }
    }
    Response::from_parts(parts, Body::from(body))
}

/// The stored response, marked as a replay.
fn replay(stored: StoredResponse) -> Response {
    let mut response = Response::new(Body::from(stored.body));
    *response.status_mut() =
        http::StatusCode::from_u16(stored.status).unwrap_or(http::StatusCode::OK);
    let headers = response.headers_mut();
    for (name, value) in stored.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            headers.insert(name, value);
        }
    }
    headers.insert(IDEMPOTENCY_REPLAYED, HeaderValue::from_static("true"));
    response
}

/// The key of exactly one `Idempotency-Key` header holding a Structured Field string
/// (RFC 9651 §3.3.3) of 1 to 255 characters.
fn parse_key<'a>(mut values: impl Iterator<Item = &'a HeaderValue>) -> Option<String> {
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let inner = value.as_bytes().strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    let mut key = String::with_capacity(inner.len());
    let mut bytes = inner.iter();
    while let Some(&byte) = bytes.next() {
        let char = match byte {
            b'\\' => match bytes.next()? {
                &escaped @ (b'"' | b'\\') => escaped,
                _ => return None,
            },
            b'"' => return None,
            0x20..=0x7e => byte,
            _ => return None,
        };
        key.push(char::from(char));
    }
    (1..=MAX_KEY_LEN).contains(&key.len()).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(value: &str) -> Option<String> {
        parse_key([HeaderValue::from_str(value).unwrap()].iter())
    }

    #[test]
    fn keys_are_quoted_structured_field_strings() {
        assert_eq!(key("\"k1\"").as_deref(), Some("k1"));
        assert_eq!(key(r#""a\"b\\c""#).as_deref(), Some(r#"a"b\c"#));
        for malformed in ["k1", "\"\"", "\"k1", "\"a\"b\"", r#""a\x""#, "\"\t\""] {
            assert_eq!(key(malformed), None, "{malformed}");
        }
        let longest = format!("\"{}\"", "k".repeat(255));
        assert!(key(&longest).is_some());
        let too_long = format!("\"{}\"", "k".repeat(256));
        assert_eq!(key(&too_long), None);
        let two = [
            HeaderValue::from_static("\"a\""),
            HeaderValue::from_static("\"b\""),
        ];
        assert_eq!(parse_key(two.iter()), None);
    }
}
