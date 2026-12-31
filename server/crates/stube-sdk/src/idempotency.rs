//! The idempotency service (design §8): stores the response to a mutation under the
//! client's `Idempotency-Key` and replays it on retry. REST uses it through the gateway;
//! other transports (MCP tool calls) call it with their own fingerprint.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::Bytes;
use http::header::{CONTENT_TYPE, ETAG, LOCATION};
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};

use crate::BoxFuture;
use crate::principal::Principal;
use crate::problem::{CoreProblem, Problem};

/// One request under a key. `Debug` leaves out the key value, which only the client
/// holds.
#[derive(Clone, Copy)]
pub struct IdemKey<'a> {
    /// The caller; it must be bound to a household.
    pub principal: &'a Principal,
    /// The key value as the client sent it.
    pub key: &'a str,
    /// SHA-256 over the transport's canonical request: equal for retries only.
    pub fingerprint: [u8; 32],
    /// Store the response body sealed (it carries a secret).
    pub sealed: bool,
}

/// A stored response. `Debug` leaves out the body, which may carry a secret.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredResponse {
    /// The status code.
    pub status: u16,
    /// The headers to replay, by lowercase name.
    pub headers: Vec<(String, String)>,
    /// The body, unsealed.
    pub body: Bytes,
}

impl std::fmt::Debug for IdemKey<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdemKey")
            .field("principal", self.principal)
            .field("sealed", &self.sealed)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for StoredResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredResponse")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl StoredResponse {
    /// Captures a response using the replay policy shared with transactional completion.
    ///
    /// Only the first value of each replayable header is considered, and only visible
    /// ASCII values are retained.
    ///
    /// # Errors
    ///
    /// `internal` when the response has an invalid HTTP status or a 5xx status.
    pub fn from_response(
        status: StatusCode,
        response_headers: &HeaderMap,
        body: Bytes,
    ) -> Result<Self, Problem> {
        let status_code = status.as_u16();
        if (500..600).contains(&status_code) {
            return Err(Problem::core(CoreProblem::Internal));
        }

        let mut headers = Vec::new();
        for allowed in replay_header_names() {
            let Some(value) = response_headers.get(&allowed) else {
                continue;
            };
            if let Ok(value) = value.to_str() {
                headers.push((allowed.as_str().to_owned(), value.to_owned()));
            }
        }

        Ok(Self {
            status: status_code,
            headers,
            body,
        })
    }

    /// Applies the response policy shared by gateway capture and transactional completion.
    ///
    /// Invalid statuses and server errors cannot be replayed. Only `Content-Type`,
    /// `Location` and `ETag` are retained, matching the gateway's replay contract.
    ///
    /// # Errors
    ///
    /// `internal` when the response has an invalid HTTP status or a 5xx status.
    pub fn for_replay(&self) -> Result<Self, Problem> {
        StatusCode::from_u16(self.status).map_err(|_| Problem::core(CoreProblem::Internal))?;
        if (500..600).contains(&self.status) {
            return Err(Problem::core(CoreProblem::Internal));
        }

        let mut headers = Vec::new();
        for allowed in replay_header_names() {
            let Some((_, value)) = self.headers.iter().find(|(name, _)| {
                HeaderName::try_from(name.as_str()).is_ok_and(|name| name == allowed)
            }) else {
                continue;
            };
            if HeaderValue::try_from(value.as_str()).is_ok_and(|value| value.to_str().is_ok()) {
                headers.push((allowed.as_str().to_owned(), value.clone()));
            }
        }

        Ok(Self {
            status: self.status,
            headers,
            body: self.body.clone(),
        })
    }
}

fn replay_header_names() -> [HeaderName; 3] {
    [CONTENT_TYPE, LOCATION, ETAG]
}

/// The outcome of [`Idempotency::begin`].
#[derive(Debug)]
#[non_exhaustive]
pub enum IdemBegin {
    /// No completed record: run the request, then `complete` or `abandon` the ticket.
    Execute(IdemTicket),
    /// The request already completed: send this response.
    Replay(StoredResponse),
}

/// The right to complete one key's record, held while its request runs; a ticket
/// superseded by a takeover completes nothing. Opaque to callers: only the
/// [`Idempotency`] implementation that issued it reads what it holds.
pub struct IdemTicket(Box<dyn Any + Send + Sync>);

impl IdemTicket {
    /// Wraps the implementation's record of the lock it holds. Host only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new<T: Any + Send + Sync>(state: T) -> Self {
        Self(Box::new(state))
    }

    /// The implementation's record, if this ticket holds a `T`; only the implementation
    /// can name `T`.
    ///
    /// # Errors
    ///
    /// The ticket, unchanged, when it holds another type.
    pub fn downcast<T: Any + Send + Sync>(self) -> Result<T, Self> {
        self.0.downcast::<T>().map(|state| *state).map_err(Self)
    }

    /// Borrows the implementation's record when it holds a `T`.
    #[doc(hidden)]
    #[must_use]
    pub fn downcast_ref<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl std::fmt::Debug for IdemTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IdemTicket(..)")
    }
}

/// Stores and replays responses per (household, principal, client, key).
pub trait Idempotency: Send + Sync {
    /// Starts a request under a key.
    ///
    /// # Errors
    ///
    /// `422 idempotency-key-reused` for another request under a completed or locked key,
    /// `409 conflict` while the same request is in flight, `403 household-required` for a
    /// principal without a household.
    fn begin<'a>(&'a self, key: IdemKey<'a>) -> BoxFuture<'a, Result<IdemBegin, Problem>>;

    /// Stores the response of a successful (non-5xx) request.
    ///
    /// # Errors
    ///
    /// `internal` when the record cannot be written.
    fn complete<'a>(
        &'a self,
        ticket: IdemTicket,
        response: &'a StoredResponse,
    ) -> BoxFuture<'a, Result<(), Problem>>;

    /// Stores a successful response on the caller's transaction connection.
    ///
    /// Core routes use this when the response record must commit atomically with a
    /// mutation. Implementations that cannot participate in that transaction retain
    /// the default error; those routes must not commit their mutation in that case.
    ///
    /// # Errors
    ///
    /// `internal` when this implementation cannot store the response on `conn`, or
    /// `conflict` when the ticket no longer owns the key.
    fn complete_in_transaction<'a>(
        &'a self,
        _ticket: &'a IdemTicket,
        _conn: &'a mut sqlx::PgConnection,
        _response: &'a StoredResponse,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
    }

    /// Drops the record of a request that failed, so a retry runs again.
    fn abandon(&self, ticket: IdemTicket) -> BoxFuture<'_, ()>;
}

/// A gateway-issued request completion handle for mutations that must store their replay
/// response on the same connection as their database changes.
#[derive(Clone)]
pub struct IdempotencyCompletion {
    service: Arc<dyn Idempotency>,
    ticket: Arc<tokio::sync::Mutex<Option<IdemTicket>>>,
    completed: Arc<AtomicBool>,
}

impl IdempotencyCompletion {
    /// Builds a handle for the gateway's active request ticket.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(service: Arc<dyn Idempotency>, ticket: IdemTicket) -> Self {
        Self {
            service,
            ticket: Arc::new(tokio::sync::Mutex::new(Some(ticket))),
            completed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Stores the response with the route's uncommitted database changes.
    ///
    /// # Errors
    ///
    /// `internal` if the response is too large, the ticket was already completed, or the
    /// idempotency service cannot store the response on this transaction; `conflict` if a
    /// newer request took over the ticket.
    pub async fn complete(
        &self,
        conn: &mut sqlx::PgConnection,
        response: &StoredResponse,
    ) -> Result<(), Problem> {
        if response.body.len() > 1024 * 1024 {
            return Err(Problem::core(CoreProblem::Internal));
        }
        let response = response.for_replay()?;
        let ticket = self.ticket.lock().await;
        let Some(ticket) = ticket.as_ref() else {
            return Err(Problem::core(CoreProblem::Internal));
        };
        if self.completed.load(Ordering::Acquire) {
            return Err(Problem::core(CoreProblem::Internal));
        }
        self.service
            .complete_in_transaction(ticket, conn, &response)
            .await?;
        self.completed.store(true, Ordering::Release);
        Ok(())
    }

    /// Completes a non-transactional response after the handler returns.
    ///
    /// # Errors
    ///
    /// `internal` when the response record cannot be stored or the ticket was already
    /// consumed.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub async fn complete_after_response(&self, response: &StoredResponse) -> Result<(), Problem> {
        if self.is_completed() {
            return Ok(());
        }
        let response = response.for_replay()?;
        let ticket = self.ticket.lock().await.take();
        let Some(ticket) = ticket else {
            return if self.is_completed() {
                Ok(())
            } else {
                Err(Problem::core(CoreProblem::Internal))
            };
        };
        self.service.complete(ticket, &response).await?;
        self.completed.store(true, Ordering::Release);
        Ok(())
    }

    /// Releases the active ticket after a failed request.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub async fn abandon(&self) {
        if let Some(ticket) = self.ticket.lock().await.take() {
            self.service.abandon(ticket).await;
        }
    }

    /// Whether the route stored its response transactionally.
    #[doc(hidden)]
    #[must_use]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn is_completed(&self) -> bool {
        self.completed.load(Ordering::Acquire)
    }
}

impl std::fmt::Debug for IdempotencyCompletion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdempotencyCompletion")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_policy_keeps_only_gateway_headers_and_rejects_server_errors() {
        let response = StoredResponse {
            status: 201,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("location".into(), "/tracks/1".into()),
                ("etag".into(), "\"v1\"".into()),
                ("set-cookie".into(), "secret=1".into()),
            ],
            body: Bytes::from_static(b"created"),
        };

        let replay = response.for_replay().unwrap();

        assert_eq!(
            replay.headers,
            vec![
                ("content-type".into(), "application/json".into()),
                ("location".into(), "/tracks/1".into()),
                ("etag".into(), "\"v1\"".into()),
            ]
        );
        assert!(
            StoredResponse {
                status: 503,
                ..response
            }
            .for_replay()
            .is_err()
        );
    }

    #[test]
    fn replay_policy_accepts_valid_non_server_status_boundaries() {
        for status in [100, 201, 499, 600, 999] {
            let response = StoredResponse {
                status,
                headers: vec![],
                body: Bytes::new(),
            };
            assert_eq!(response.for_replay().unwrap().status, status);
        }
    }

    #[test]
    fn replay_policy_rejects_invalid_and_server_statuses() {
        for status in [0, 500, 599, 1000, u16::MAX] {
            let response = StoredResponse {
                status,
                headers: vec![],
                body: Bytes::new(),
            };
            assert!(response.for_replay().is_err(), "status {status}");
        }
    }

    #[test]
    fn debug_leaves_out_secrets() {
        let response = StoredResponse {
            status: 201,
            headers: vec![],
            body: Bytes::from_static(b"secret-token"),
        };
        assert!(!format!("{response:?}").contains("secret-token"));
    }

    #[test]
    fn ticket_returns_only_the_state_it_holds() {
        let ticket = IdemTicket::new(42_u32);
        let ticket = ticket.downcast::<String>().unwrap_err();
        assert_eq!(ticket.downcast::<u32>().unwrap(), 42);
    }
}
