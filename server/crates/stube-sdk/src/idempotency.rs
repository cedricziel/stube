//! The idempotency service (design §8): stores the response to a mutation under the
//! client's `Idempotency-Key` and replays it on retry. REST uses it through the gateway;
//! other transports (MCP tool calls) call it with their own fingerprint.

use axum::body::Bytes;
use uuid::Uuid;

use crate::BoxFuture;
use crate::ids::HouseholdId;
use crate::principal::Principal;
use crate::problem::Problem;

/// One request under a key.
#[derive(Debug, Clone, Copy)]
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

/// A stored response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredResponse {
    /// The status code.
    pub status: u16,
    /// The headers to replay, by lowercase name.
    pub headers: Vec<(String, String)>,
    /// The body, unsealed.
    pub body: Bytes,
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

/// The right to complete one key's record, held while its request runs. A ticket
/// superseded by a takeover completes nothing.
#[derive(Debug)]
pub struct IdemTicket {
    household_id: HouseholdId,
    principal_id: Uuid,
    client_id: String,
    key_hash: [u8; 32],
    lock_token: Uuid,
    sealing: Option<String>,
}

impl IdemTicket {
    /// A ticket for the record with this key, locked by `lock_token`; `sealing` holds
    /// the key value when the response is stored sealed. Host only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(
        household_id: HouseholdId,
        principal_id: Uuid,
        client_id: String,
        key_hash: [u8; 32],
        lock_token: Uuid,
        sealing: Option<String>,
    ) -> Self {
        Self {
            household_id,
            principal_id,
            client_id,
            key_hash,
            lock_token,
            sealing,
        }
    }

    /// The household of the record.
    #[must_use]
    pub const fn household_id(&self) -> HouseholdId {
        self.household_id
    }

    /// The account id, or link id for link principals.
    #[must_use]
    pub const fn principal_id(&self) -> Uuid {
        self.principal_id
    }

    /// The client id of the token.
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// SHA-256 of the key value.
    #[must_use]
    pub const fn key_hash(&self) -> &[u8; 32] {
        &self.key_hash
    }

    /// The lock this ticket holds.
    #[must_use]
    pub const fn lock_token(&self) -> Uuid {
        self.lock_token
    }

    /// The key value, kept in memory only, when the response is stored sealed.
    #[must_use]
    pub fn sealing_key(&self) -> Option<&str> {
        self.sealing.as_deref()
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

    /// Drops the record of a request that failed, so a retry runs again.
    fn abandon(&self, ticket: IdemTicket) -> BoxFuture<'_, ()>;
}
