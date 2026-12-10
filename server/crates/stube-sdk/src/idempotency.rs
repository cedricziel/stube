//! The idempotency service (design §8): stores the response to a mutation under the
//! client's `Idempotency-Key` and replays it on retry. REST uses it through the gateway;
//! other transports (MCP tool calls) call it with their own fingerprint.

use std::any::Any;

use axum::body::Bytes;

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

#[cfg(test)]
mod tests {
    use super::*;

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
