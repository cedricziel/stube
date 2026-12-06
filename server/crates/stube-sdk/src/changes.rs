//! JMAP-style changes (R31, RFC 8620 §5.2): a collection's handlers `record` what each
//! transaction created, updated or destroyed, and `/changes` answers `since` a sealed
//! [`SyncState`] with the ids the caller may see.

use serde::{Deserialize, Serialize};

use std::fmt;

use crate::BoxFuture;
use crate::authz::{Authz, MAX_BATCH, ObjectRef};
use crate::ids::GlobalId;
use crate::principal::Principal;
use crate::problem::Problem;
use crate::scope::HouseholdTx;

/// What happened to an object in one transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChangeKind {
    /// The object was created.
    Created,
    /// The object was updated.
    Updated,
    /// The object was destroyed.
    Destroyed,
}

/// An opaque sync state as the client sees it: sealed to the household, the caller and
/// the collection by the [`Changes`] service, so a client can neither read nor edit it.
/// Two states for the same position differ, so clients never compare them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SyncState(String);

impl SyncState {
    /// Wraps a value received from a client or produced by the service.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The position a [`SyncState`] seals: the household's permission epoch and the
/// collection's change sequence number. Its plaintext encoding is
/// `{"v":1,"e":<epoch>,"s":<seq>}`; only the service that seals states uses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncPosition {
    /// The household's permission epoch when the state was issued.
    pub epoch: u64,
    /// The last change sequence number the state covers.
    pub seq: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Encoded {
    v: u8,
    e: u64,
    s: u64,
}

impl SyncPosition {
    /// The plaintext to seal.
    #[must_use]
    pub fn encode(self) -> Vec<u8> {
        format!(r#"{{"v":1,"e":{},"s":{}}}"#, self.epoch, self.seq).into_bytes()
    }

    /// Reads an opened plaintext; `None` for anything [`encode`](Self::encode) did not
    /// produce, which the service answers with `410 cannot-calculate-changes`.
    #[must_use]
    pub fn decode(plaintext: &[u8]) -> Option<Self> {
        let encoded: Encoded = serde_json::from_slice(plaintext).ok()?;
        (encoded.v == 1).then_some(Self {
            epoch: encoded.e,
            seq: encoded.s,
        })
    }
}

/// The answer to `/changes`: `{created, updated, destroyed, new_state, has_more}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeSet {
    /// Objects created since the state (and maybe updated after).
    pub created: Vec<GlobalId>,
    /// Objects that existed at the state and were updated since.
    pub updated: Vec<GlobalId>,
    /// Objects that existed at the state and were destroyed since.
    pub destroyed: Vec<GlobalId>,
    /// The state to send next time.
    pub new_state: SyncState,
    /// More changes follow from `new_state`.
    pub has_more: bool,
}

/// Decides which changed ids a caller may see, with the same per-object `view` check
/// that list pages and object resolution use.
pub trait ChangeFilter: Send + Sync {
    /// The subset of `ids` (created or updated objects) the principal may view now.
    fn visible<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>>;

    /// The subset of `ids` (destroyed objects) the principal could view immediately
    /// before their deletion.
    fn was_visible<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>>;
}

/// The production [`ChangeFilter`]: a caller sees a created or updated object when it
/// holds `view` on it now ([`Authz::check_batch`]), and a destroyed one when it held
/// `view` when the object was removed ([`Authz::check_removed`], from the tuples
/// authorization retains for the change-log retention window). Modules whose deletes
/// keep an object's tuples (a trash) pass their own filter. Every id recorded must be
/// of an authorization type the module declares: the filter fails closed, and an
/// undeclared type makes the delta `500 internal`.
pub struct AuthzChangeFilter<'a>(&'a dyn Authz);

impl<'a> AuthzChangeFilter<'a> {
    /// The filter over `authz`, usually `ctx.authz()?`.
    #[must_use]
    pub fn new(authz: &'a dyn Authz) -> Self {
        Self(authz)
    }
}

impl fmt::Debug for AuthzChangeFilter<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthzChangeFilter").finish_non_exhaustive()
    }
}

impl AuthzChangeFilter<'_> {
    /// The ids `p` holds `view` on, now or (`removed`) when the object was removed, in
    /// batches of [`MAX_BATCH`].
    async fn viewable(
        &self,
        tx: &mut HouseholdTx,
        p: &Principal,
        ids: &[GlobalId],
        removed: bool,
    ) -> Result<Vec<GlobalId>, Problem> {
        let mut kept = Vec::new();
        for chunk in ids.chunks(MAX_BATCH) {
            let objects: Vec<ObjectRef> = chunk.iter().map(ObjectRef::from).collect();
            let answers = if removed {
                self.0.check_removed(tx, p, VIEW, &objects).await?
            } else {
                self.0.check_batch(tx, p, VIEW, &objects).await?
            };
            kept.extend(
                chunk
                    .iter()
                    .zip(answers)
                    .filter(|(_, ok)| *ok)
                    .map(|(id, _)| id.clone()),
            );
        }
        Ok(kept)
    }
}

impl ChangeFilter for AuthzChangeFilter<'_> {
    fn visible<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
        Box::pin(self.viewable(tx, principal, ids, false))
    }

    fn was_visible<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
        Box::pin(self.viewable(tx, principal, ids, true))
    }
}

/// The permission a change filter checks.
const VIEW: &str = "view";

/// The change log of the household's collections. A collection is named
/// `<module>/<type>:<uuid>` or `<module>/<name>`.
///
/// Reading the permission epoch (in `state` and `since`) may fold an expired share
/// into it, which writes and locks the household's authorization row. So commit the
/// transaction that took a state or a delta, even for a read, or the fold rolls back
/// and the state's epoch never matches again; and in a write transaction make tuple
/// writes and take `state` before `record`, so every transaction takes the
/// authorization row before counter rows.
pub trait Changes: Send + Sync {
    /// Records the changes of the current transaction to `collection`; they become
    /// visible in commit order. The collection's counter stays locked until commit, so
    /// record last in the transaction, and record several collections in a fixed
    /// order (sorted by name), or two such transactions can deadlock.
    fn record<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a str,
        changes: &'a [(GlobalId, ChangeKind)],
    ) -> BoxFuture<'a, Result<(), Problem>>;

    /// The current state of `collection` for `principal`, returned with list responses.
    /// Take it before reading the list's rows, so the page holds every change up to it.
    fn state<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        collection: &'a str,
    ) -> BoxFuture<'a, Result<SyncState, Problem>>;

    /// The changes since `state`, at most `max_changes` ids before filtering, folded and
    /// filtered by `filter`. The caller has already checked `view` on the collection.
    ///
    /// # Errors
    ///
    /// `400 validation` when `max_changes` is 0; `410 cannot-calculate-changes` when
    /// `state` was not issued to this principal for this collection, predates the
    /// retained log or the current permission epoch, or the next transaction alone
    /// exceeds `max_changes`.
    fn since<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        collection: &'a str,
        state: &'a SyncState,
        max_changes: u32,
        filter: &'a dyn ChangeFilter,
    ) -> BoxFuture<'a, Result<ChangeSet, Problem>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_state_round_trips_epoch_and_seq() {
        for position in [
            SyncPosition { epoch: 0, seq: 0 },
            SyncPosition {
                epoch: 7,
                seq: 1_234_567,
            },
            SyncPosition {
                epoch: u64::MAX,
                seq: u64::MAX,
            },
        ] {
            assert_eq!(SyncPosition::decode(&position.encode()), Some(position));
        }
        assert_eq!(
            SyncPosition { epoch: 3, seq: 9 }.encode(),
            br#"{"v":1,"e":3,"s":9}"#
        );
    }

    #[test]
    fn garbage_sync_state_is_rejected() {
        for garbage in [
            &b""[..],
            b"not json",
            br#"{"v":2,"e":1,"s":1}"#,
            br#"{"v":1,"e":1}"#,
            br#"{"v":1,"e":1,"s":-1}"#,
            br#"{"v":1,"e":1,"s":1,"x":0}"#,
            br#"{"v":1,"e":"1","s":1}"#,
        ] {
            assert_eq!(SyncPosition::decode(garbage), None, "{garbage:?}");
        }
    }
}
