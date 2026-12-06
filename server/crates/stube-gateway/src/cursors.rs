//! `SealedCursors`: the [`Cursors`] service (design §10, R30). A cursor is the keyset of
//! the last item returned, sealed with a key derived for the household and bound to the
//! caller, operation and query, so a client can neither read nor forge one, nor reuse
//! it for another caller, list or filter.

use std::fmt;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use stube_sdk::sealer::{DerivedKey, Sealer};
use stube_sdk::{CoreProblem, Cursors, FieldError, Principal, Problem};

/// The purpose cursor keys are derived for.
const PURPOSE: &str = "stube/cursor/v1";

/// Seals and opens cursors with the instance master key.
#[derive(Clone)]
pub struct SealedCursors {
    sealer: Arc<dyn Sealer>,
}

impl SealedCursors {
    /// Cursors sealed with `sealer`.
    #[must_use]
    pub fn new(sealer: Arc<dyn Sealer>) -> Self {
        Self { sealer }
    }

    /// The household's cursor key.
    fn key(&self, principal: &Principal) -> DerivedKey {
        self.sealer.derive(PURPOSE, household(principal).as_bytes())
    }
}

impl fmt::Debug for SealedCursors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SealedCursors").finish_non_exhaustive()
    }
}

impl Cursors for SealedCursors {
    fn seal(
        &self,
        principal: &Principal,
        op: &str,
        query_fp: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, Problem> {
        let Some(aad) = binding(principal, op, query_fp) else {
            tracing::error!("a cursor was sealed for a caller without an account or link");
            return Err(Problem::core(CoreProblem::Internal));
        };
        let plaintext =
            serde_json::to_vec(&Sealed { v: 1, k: keyset }).map_err(|e| Problem::internal(&e))?;
        let sealed = self
            .key(principal)
            .seal(&aad, &plaintext)
            .map_err(|e| Problem::internal(&e))?;
        Ok(URL_SAFE_NO_PAD.encode(sealed))
    }

    fn open(
        &self,
        principal: &Principal,
        op: &str,
        query_fp: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, Problem> {
        let aad = binding(principal, op, query_fp).ok_or_else(refused)?;
        let sealed = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| refused())?;
        let plaintext = self
            .key(principal)
            .open(&aad, &sealed)
            .map_err(|_| refused())?;
        let mut opened: serde_json::Value =
            serde_json::from_slice(&plaintext).map_err(|_| refused())?;
        if opened["v"] != 1 {
            return Err(refused());
        }
        Ok(opened["k"].take())
    }
}

/// What a cursor holds: format version and keyset.
#[derive(serde::Serialize)]
struct Sealed<'a> {
    v: u8,
    k: &'a serde_json::Value,
}

/// The caller's household; the nil UUID for instance-level lists without one.
fn household(principal: &Principal) -> uuid::Uuid {
    principal
        .household_id()
        .map(|household| household.uuid())
        .unwrap_or_default()
}

/// The caller a sealed token is bound to: the account, or the share link.
pub(crate) fn caller(principal: &Principal) -> Option<uuid::Uuid> {
    principal
        .account_id()
        .map(|account| account.uuid())
        .or_else(|| principal.link_id().map(stube_sdk::GlobalId::uuid))
}

/// What a cursor is bound to: the caller (account or link), household, operation and
/// query fingerprint; `None` for a caller with neither account nor link.
fn binding(principal: &Principal, op: &str, query_fp: [u8; 32]) -> Option<Vec<u8>> {
    let caller = caller(principal)?;
    let mut aad = Vec::with_capacity(16 + 16 + 4 + op.len() + 32);
    aad.extend_from_slice(caller.as_bytes());
    aad.extend_from_slice(household(principal).as_bytes());
    aad.extend_from_slice(&u32::try_from(op.len()).ok()?.to_be_bytes());
    aad.extend_from_slice(op.as_bytes());
    aad.extend_from_slice(&query_fp);
    Some(aad)
}

/// The answer to any cursor that does not open for this request.
fn refused() -> Problem {
    Problem::validation([FieldError::new(
        "/cursor",
        "the cursor is not valid for this request",
    )])
}

#[cfg(test)]
mod paging;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::{sealer, user};

    const OP: &str = "files.list_folder";
    const QUERY: [u8; 32] = [1; 32];

    fn assert_refused(result: Result<serde_json::Value, Problem>) {
        let problem = result.unwrap_err();
        assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        assert_eq!(problem.status(), http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn cursor_round_trips_for_same_caller_and_query() {
        let cursors = SealedCursors::new(sealer());
        let alice = user("alice", &[]);
        let keyset = json!({"name": "b.txt", "id": 42});

        let cursor = cursors.seal(&alice, OP, QUERY, &keyset).unwrap();

        assert!(!cursor.contains("b.txt"), "{cursor}");
        assert!(
            cursor
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "base64url without padding: {cursor}"
        );
        assert_eq!(cursors.open(&alice, OP, QUERY, &cursor).unwrap(), keyset);
    }

    #[test]
    fn cursor_from_other_account_is_validation_400() {
        let cursors = SealedCursors::new(sealer());
        let alice = user("alice", &[]);
        // Same household, another account.
        let bob = user("bob", &[]).with_household_id(alice.household_id().unwrap());
        let cursor = cursors.seal(&alice, OP, QUERY, &json!(1)).unwrap();

        assert_refused(cursors.open(&bob, OP, QUERY, &cursor));
    }

    #[test]
    fn cursor_with_changed_filter_is_validation_400() {
        let cursors = SealedCursors::new(sealer());
        let alice = user("alice", &[]);
        let cursor = cursors.seal(&alice, OP, QUERY, &json!(1)).unwrap();

        assert_refused(cursors.open(&alice, OP, [2; 32], &cursor));
    }

    #[test]
    fn cursor_from_other_operation_is_validation_400() {
        let cursors = SealedCursors::new(sealer());
        let alice = user("alice", &[]);
        let cursor = cursors.seal(&alice, OP, QUERY, &json!(1)).unwrap();

        assert_refused(cursors.open(&alice, "files.search", QUERY, &cursor));
    }

    #[test]
    fn tampered_cursor_is_validation_400() {
        let cursors = SealedCursors::new(sealer());
        let alice = user("alice", &[]);
        let cursor = cursors.seal(&alice, OP, QUERY, &json!(1)).unwrap();
        let mut flipped = cursor.clone().into_bytes();
        let last = flipped.len() / 2;
        flipped[last] = if flipped[last] == b'A' { b'B' } else { b'A' };
        let flipped = String::from_utf8(flipped).unwrap();

        assert_refused(cursors.open(&alice, OP, QUERY, &flipped));
        assert_refused(cursors.open(&alice, OP, QUERY, "not a cursor!"));
        assert_refused(cursors.open(&alice, OP, QUERY, ""));
        // Nor does it under another instance's master key.
        let elsewhere = SealedCursors::new(sealer());
        assert_refused(elsewhere.open(&alice, OP, QUERY, &cursor));
    }

    #[test]
    fn cursor_from_other_household_is_validation_400() {
        let cursors = SealedCursors::new(sealer());
        let alice = user("alice", &[]);
        let cursor = cursors.seal(&alice, OP, QUERY, &json!(1)).unwrap();
        // The same account, bound to another household.
        let elsewhere = alice
            .clone()
            .with_household_id(stube_sdk::HouseholdId::new());

        assert_refused(cursors.open(&elsewhere, OP, QUERY, &cursor));
    }
}
