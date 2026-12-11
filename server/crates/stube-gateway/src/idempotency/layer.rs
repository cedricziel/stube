//! The idempotency layer (design §3 layer 13, §8): runs a mutation with an
//! `Idempotency-Key` at most once per (household, principal, client, key) and replays
//! its stored response on retry.
//!
//! It runs after the household binding, so the principal is known, and outside the
//! timeout, so a timed-out request is seen as a 5xx and its record discarded; a
//! panicking request discards its record before the panic goes on to the outer
//! catcher. Compression runs outside it, so stored bodies are never encoded. A keyed
//! request runs to the end in a task of its own, so a client that goes away cannot
//! leave its record in flight after the handler's effect committed.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::middleware::{self, Next};
use axum::response::Response;
use futures_util::{FutureExt, StreamExt};
use http::header::{CONTENT_TYPE, ETAG, LOCATION};
use http::{HeaderName, HeaderValue, Method, StatusCode};
use http_body_util::BodyExt;
use sqlx::PgConnection;
use stube_sdk::{
    CoreProblem, IdemBegin, IdemKey, IdemTicket, Idempotency, IdempotencyMode, Principal, Problem,
    StoredResponse,
};
use tracing::Instrument;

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

type Service = Arc<dyn Idempotency>;

/// Completes a keyed request's replay record inside a route-owned transaction.
#[derive(Clone)]
pub struct IdempotencyCompletion {
    service: Service,
    ticket: Arc<tokio::sync::Mutex<Option<IdemTicket>>>,
    completed: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for IdempotencyCompletion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdempotencyCompletion")
            .finish_non_exhaustive()
    }
}

impl IdempotencyCompletion {
    /// Commits the stored response with the route's database changes.
    ///
    /// # Errors
    ///
    /// `internal` if the idempotency service cannot store the response on this
    /// transaction, the response exceeds the storage limit, or this ticket has already
    /// been completed; `conflict` if a newer request took over this ticket.
    pub async fn complete(
        &self,
        conn: &mut PgConnection,
        response: &StoredResponse,
    ) -> Result<(), Problem> {
        use std::sync::atomic::Ordering;

        if response.body.len() > MAX_STORED_BODY {
            return Err(Problem::core(CoreProblem::Internal));
        }
        let ticket = self.ticket.lock().await;
        let Some(ticket) = ticket.as_ref() else {
            return Err(Problem::core(CoreProblem::Internal));
        };
        if self.completed.load(Ordering::Acquire) {
            return Err(Problem::core(CoreProblem::Internal));
        }
        self.service
            .complete_in_transaction(ticket, conn, response)
            .await?;
        self.completed.store(true, Ordering::Release);
        Ok(())
    }

    async fn complete_after_response(&self, response: &StoredResponse) -> Result<(), Problem> {
        if self.is_completed() {
            return Ok(());
        }
        let ticket = self.ticket.lock().await.take();
        let Some(ticket) = ticket else {
            return if self.is_completed() {
                Ok(())
            } else {
                Err(Problem::core(CoreProblem::Internal))
            };
        };
        self.service.complete(ticket, response).await
    }

    async fn abandon(&self) {
        if let Some(ticket) = self.ticket.lock().await.take() {
            self.service.abandon(ticket).await;
        }
    }

    fn is_completed(&self) -> bool {
        self.completed.load(std::sync::atomic::Ordering::Acquire)
    }
}

/// Puts the idempotency layer around `routes`, which must already carry the timeout
/// layer. The route lookup and household binding layers must wrap the result.
pub(crate) fn with_idempotency(routes: Router, service: Service) -> Router {
    routes.layer(middleware::from_fn_with_state(service, idempotency))
}

async fn idempotency(State(service): State<Service>, request: Request, next: Next) -> Response {
    let (mode, timeout, instance_admin_route) = match entry(&request) {
        Ok(entry) => (
            entry.meta.idempotency,
            entry.meta.timeout,
            entry.instance_admin,
        ),
        Err(response) => return response,
    };
    let unsafe_method = matches!(
        *request.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let principal = request.extensions().get::<Principal>();
    let has_idempotency_scope = principal.is_some_and(|principal| {
        if instance_admin_route {
            principal.household_id().is_none() && principal.is_instance_admin()
        } else {
            principal.household_id().is_some()
        }
    });
    if !unsafe_method
        || !matches!(
            mode,
            IdempotencyMode::Replay | IdempotencyMode::ReplaySealed
        )
        || !has_idempotency_scope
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
    // Read under the route's time limit, which no longer covers the handler's own
    // read; the body limit layer outside turns an overlong body into 413.
    let body = match tokio::time::timeout(timeout, axum::body::to_bytes(body, usize::MAX)).await {
        Ok(Ok(body)) => body,
        Ok(Err(_)) => return rejection(Problem::core(CoreProblem::Validation)),
        Err(_) => return timed_out(),
    };
    let Some(principal) = parts.extensions.get::<Principal>() else {
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let begun = service
        .begin(IdemKey {
            principal,
            key: &key,
            fingerprint: rest_fingerprint(&parts, &body),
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

    let completion = IdempotencyCompletion {
        service: Arc::clone(&service),
        ticket: Arc::new(tokio::sync::Mutex::new(Some(ticket))),
        completed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    };

    let mut request = Request::from_parts(parts, Body::from(body));
    request.extensions_mut().insert(completion.clone());
    let run = execute(completion, next, request, timeout).in_current_span();
    match tokio::spawn(run).await {
        Ok(response) => response,
        // The record was abandoned; the outer catcher answers the panic.
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => {
            tracing::error!(%error, "an idempotent request's task was cancelled");
            rejection(Problem::core(CoreProblem::Internal))
        }
    }
}

/// Runs the request and completes or abandons its ticket: 5xx (timeouts included),
/// panics and bodies over 1 MiB are abandoned, so a retry runs again.
async fn execute(
    completion: IdempotencyCompletion,
    next: Next,
    request: Request,
    timeout: Duration,
) -> Response {
    let response = match AssertUnwindSafe(next.run(request)).catch_unwind().await {
        Ok(response) => response,
        Err(panic) => {
            completion.abandon().await;
            std::panic::resume_unwind(panic);
        }
    };
    let (parts, body) = response.into_parts();
    let body = match tokio::time::timeout(timeout, read_capped(body)).await {
        Ok(Ok(Capped::Whole(body))) => body,
        Ok(Ok(Capped::Over(body))) => {
            completion.abandon().await;
            return Response::from_parts(parts, body);
        }
        Ok(Err(error)) => {
            completion.abandon().await;
            tracing::error!(%error, "reading a response to store failed");
            return rejection(Problem::core(CoreProblem::Internal));
        }
        Err(_) => {
            completion.abandon().await;
            return timed_out();
        }
    };
    if parts.status.is_server_error() {
        completion.abandon().await;
    } else {
        let mut headers = Vec::new();
        for name in &STORED_HEADERS {
            let Some(value) = parts.headers.get(name) else {
                continue;
            };
            if let Ok(value) = value.to_str() {
                headers.push((name.as_str().to_owned(), value.to_owned()));
            } else {
                tracing::warn!(header = %name, "a non-ASCII header is not replayed");
            }
        }
        let stored = StoredResponse {
            status: parts.status.as_u16(),
            headers,
            body: body.clone(),
        };
        // The request ran: its response goes out even when it cannot be stored.
        if let Err(problem) = completion.complete_after_response(&stored).await {
            tracing::error!(?problem, "storing an idempotent response failed");
        }
    }
    Response::from_parts(parts, Body::from(body))
}

fn timed_out() -> Response {
    tracing::error!("an idempotent request's body timed out");
    rejection(Problem::core(CoreProblem::Internal))
}

/// A response body read up to [`MAX_STORED_BODY`].
enum Capped {
    /// The whole body, small enough to store.
    Whole(Bytes),
    /// A larger body: what was read, then the rest as it comes.
    Over(Body),
}

async fn read_capped(mut body: Body) -> Result<Capped, axum::Error> {
    let mut read = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(data) = frame?.into_data() else {
            // Trailers: a body that has them is not stored.
            continue;
        };
        read.extend_from_slice(&data);
        if read.len() > MAX_STORED_BODY {
            let head = futures_util::stream::once(async move { Ok(Bytes::from(read)) });
            return Ok(Capped::Over(Body::from_stream(
                head.chain(body.into_data_stream()),
            )));
        }
    }
    Ok(Capped::Whole(Bytes::from(read)))
}

/// The stored response, marked as a replay; `internal` for a record that cannot be
/// one.
fn replay(stored: StoredResponse) -> Response {
    let Ok(status) = StatusCode::from_u16(stored.status) else {
        tracing::error!(
            status = stored.status,
            "a stored response has no valid status"
        );
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let mut response = Response::new(Body::from(stored.body));
    *response.status_mut() = status;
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
