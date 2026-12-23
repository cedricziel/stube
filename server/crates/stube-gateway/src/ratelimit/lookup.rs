//! Checking credentials that cost a lookup or a password hash to refuse.
//!
//! A check is charged before it runs and refunded when the credential is accepted, so
//! parallel requests get no free one. It runs to its end when the client gives up, so
//! that a valid credential gets its refund all the same. A
//! credential that was accepted a short while ago is not charged, so refused ones from
//! the same address cannot lock it out; it is still verified every time.
//!
//! An access token is only looked up once its signature has passed, to tell whether it
//! was revoked. A forged one is refused without that.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::response::Response;
use sha2::{Digest as _, Sha256};
use stube_sdk::{CoreProblem, Principal, Problem, SignatureCheck, TokenVerifier};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::{Buckets, Charge, IpKey, Limiter, RateLimits, Unauthenticated, limited};
use crate::auth::VERIFY_TIMEOUT;
use crate::errors::rejection;

/// How many unknown credentials of one address are checked at the same time.
pub(super) const LOOKUPS_IN_FLIGHT: usize = 8;

/// How long a credential waits for its turn before the request is refused.
const LOOKUP_WAIT: Duration = Duration::from_secs(1);

/// How long an accepted credential stays exempt from the budget after its last use.
const ACCEPTED_FOR: Duration = Duration::from_secs(600);

/// How many accepted credentials are remembered; the least recently used one goes first.
const MAX_ACCEPTED: usize = 10_000;

/// A digest of a credential, so that no secret is kept.
type Digest = [u8; 32];

fn digest(kind: &str, credential: &str) -> Digest {
    Sha256::new()
        .chain_update(kind)
        .chain_update([0])
        .chain_update(credential)
        .finalize()
        .into()
}

/// The credentials accepted lately, each until its exemption ends.
pub(super) struct Accepted(Mutex<Buckets<Digest>>);

impl Accepted {
    pub(super) fn new() -> Self {
        Self(Mutex::new(Buckets {
            tats: HashMap::new(),
            order: VecDeque::new(),
            stamp: 0,
            swept: Instant::now(),
        }))
    }

    fn contains(&self, credential: &Digest) -> bool {
        let now = Instant::now();
        self.with(|held| held.tat(credential, now) > now)
    }

    fn remember(&self, credential: &Digest) {
        let until = Instant::now() + ACCEPTED_FOR;
        self.with(|held| held.take(credential, until, MAX_ACCEPTED));
    }

    fn forget(&self, credential: &Digest) {
        self.with(|held| held.tats.remove(credential));
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.with(|held| held.tats.len())
    }

    fn with<T>(&self, run: impl FnOnce(&mut Buckets<Digest>) -> T) -> T {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.sweep(Instant::now());
        run(&mut held)
    }
}

/// What stands behind a credential before its lookup. Each has its own reserve and turns,
/// so that credentials anybody can make up do not hold back the ones this server signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Proof {
    Nothing,
    Signature,
}

/// The checks in flight per address; an address without any is not held.
#[derive(Default)]
pub(super) struct Slots(Mutex<HashMap<(IpKey, Proof), Arc<Semaphore>>>);

impl Slots {
    fn of(&self, holder: (IpKey, Proof)) -> Arc<Semaphore> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let slots = held
            .entry(holder)
            .or_insert_with(|| Arc::new(Semaphore::new(LOOKUPS_IN_FLIGHT)));
        Arc::clone(slots)
    }

    #[cfg(test)]
    pub(super) fn addresses(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

/// One address's turn, waited for or held.
struct Slot {
    limits: RateLimits,
    holder: (IpKey, Proof),
    /// Both `Some` until the drop, which releases them before it looks at the count.
    semaphore: Option<Arc<Semaphore>>,
    permit: Option<OwnedSemaphorePermit>,
}

impl Slot {
    fn new(limits: &RateLimits, holder: (IpKey, Proof)) -> Self {
        Self {
            limits: limits.clone(),
            holder,
            semaphore: Some(limits.0.slots.of(holder)),
            permit: None,
        }
    }

    /// Waits for a turn; false when none came in time.
    async fn wait(&mut self) -> bool {
        let Some(semaphore) = self.semaphore.clone() else {
            return false;
        };
        let turn = tokio::time::timeout(LOOKUP_WAIT, semaphore.acquire_owned()).await;
        self.permit = turn.ok().and_then(Result::ok);
        self.permit.is_some()
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.permit = None;
        self.semaphore = None;
        let mut held = self
            .limits
            .0
            .slots
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // The map's own is the last one: nobody holds or waits for a turn.
        if held
            .get(&self.holder)
            .is_some_and(|slots| Arc::strong_count(slots) == 1)
        {
            held.remove(&self.holder);
        }
    }
}

/// Which budget a check was charged to.
#[derive(Clone, Copy)]
enum Budget {
    Main,
    Reserve(Proof),
}

/// Leave to check one credential. Dropping it unsettled, because the check timed out or
/// failed on the server's side, keeps the charge: a flood would otherwise be free
/// whenever it overloads the database.
pub(crate) struct Lookup {
    unauthenticated: Unauthenticated,
    credential: Digest,
    /// `None` for a credential accepted lately.
    charged: Option<(Budget, Charge)>,
    _slot: Option<Slot>,
}

/// What becomes of a bearer token before its lookup.
pub(crate) enum Bearer {
    /// It may be looked up.
    Check(Lookup),
    /// Its signature refuses it, which cost no lookup and is not charged yet.
    Forged,
    /// It has only expired, which is not charged: the client learns that it must refresh.
    Expired,
}

impl RateLimits {
    fn reserve(&self, proof: Proof) -> &Limiter<IpKey> {
        match proof {
            Proof::Nothing => &self.0.lookup_reserve,
            Proof::Signature => &self.0.signed_reserve,
        }
    }
}

impl Lookup {
    fn limiter(&self, budget: Budget) -> &Limiter<IpKey> {
        match budget {
            Budget::Main => &self.unauthenticated.limits.0.ip_unauthenticated,
            Budget::Reserve(proof) => self.unauthenticated.limits.reserve(proof),
        }
    }

    /// Whether the credential was not accepted lately, so that its check counts.
    pub(crate) fn is_charged(&self) -> bool {
        self.charged.is_some()
    }

    /// The credential is valid and stands for `principal`: it cost nothing, and its next
    /// checks need no budget. A share-link token is not remembered: anybody can redeem a
    /// public link again and again, and would push other people's credentials out.
    pub(crate) fn accepted(self, principal: &Principal) {
        if principal.link_id().is_none() {
            let accepted = &self.unauthenticated.limits.0.accepted;
            accepted.remember(&self.credential);
        }
        self.refund();
    }

    fn refund(&self) {
        if let Some((budget, charge)) = self.charged {
            self.limiter(budget)
                .refund(&self.unauthenticated.ip, charge);
        }
    }

    /// `token`, which this lookup was for, is not valid (any more). One that expired since
    /// it was last accepted costs nothing.
    pub(crate) async fn refused_bearer(self, verifier: &dyn TokenVerifier, token: &str) {
        let checked = tokio::time::timeout(VERIFY_TIMEOUT, verifier.check_signature(token)).await;
        if matches!(checked, Ok(Ok(SignatureCheck::Expired))) {
            self.forget();
            self.refund();
        } else {
            self.refused();
        }
    }

    fn forget(&self) {
        let accepted = &self.unauthenticated.limits.0.accepted;
        accepted.forget(&self.credential);
    }

    /// The credential is not valid (any more).
    pub(crate) fn refused(self) {
        self.forget();
        if self.charged.is_none() {
            self.limiter(Budget::Main)
                .acquire(&self.unauthenticated.ip, Instant::now());
        }
    }
}

impl Unauthenticated {
    /// Leave to look up the bearer `token`, or why `verifier` refuses it without one.
    ///
    /// # Errors
    ///
    /// The `429` when it must not be looked up now, or a `500` when its signature cannot
    /// be checked.
    pub(crate) async fn bearer(
        &self,
        verifier: &dyn TokenVerifier,
        token: &str,
    ) -> Result<Bearer, Response> {
        let credential = digest("bearer", token);
        if self.limits.0.accepted.contains(&credential) {
            return Ok(Bearer::Check(self.leave(credential, None, None)));
        }
        let checked = tokio::time::timeout(VERIFY_TIMEOUT, verifier.check_signature(token)).await;
        let proof = match checked {
            Ok(Ok(SignatureCheck::Unsigned)) => Proof::Nothing,
            Ok(Ok(SignatureCheck::Signed)) => Proof::Signature,
            Ok(Ok(SignatureCheck::Forged)) => return Ok(Bearer::Forged),
            Ok(Ok(SignatureCheck::Expired)) => return Ok(Bearer::Expired),
            Ok(Err(problem)) => return Err(rejection(problem)),
            Err(_) => {
                tracing::error!("checking a bearer token's signature timed out");
                return Err(rejection(Problem::core(CoreProblem::Internal)));
            }
        };
        self.charged(credential, proof).await.map(Bearer::Check)
    }

    /// Leave to check `credential`, of `kind`, which costs a lookup or a password hash.
    ///
    /// # Errors
    ///
    /// The `429` when it must not be checked now.
    pub(crate) async fn lookup(&self, kind: &str, credential: &str) -> Result<Lookup, Response> {
        self.charged(digest(kind, credential), Proof::Nothing).await
    }

    fn leave(
        &self,
        credential: Digest,
        charged: Option<(Budget, Charge)>,
        slot: Option<Slot>,
    ) -> Lookup {
        Lookup {
            unauthenticated: self.clone(),
            credential,
            charged,
            _slot: slot,
        }
    }

    async fn charged(&self, credential: Digest, proof: Proof) -> Result<Lookup, Response> {
        let limits = &self.limits.0;
        let lookup = |charged, slot| self.leave(credential, charged, slot);
        if limits.accepted.contains(&credential) {
            return Ok(lookup(None, None));
        }
        let mut slot = Slot::new(&self.limits, (self.ip, proof));
        let turn = slot.wait().await;
        // A request beside this one may have shown the credential to be valid meanwhile.
        if limits.accepted.contains(&credential) {
            return Ok(lookup(None, None));
        }
        if !turn {
            return Err(limited(LOOKUP_WAIT, []));
        }
        let now = Instant::now();
        let main = match limits.ip_unauthenticated.charge(&self.ip, now) {
            Ok(charge) => return Ok(lookup(Some((Budget::Main, charge)), Some(slot))),
            Err(refused) => refused,
        };
        let reserve = match self.limits.reserve(proof).charge(&self.ip, now) {
            Ok(charge) => return Ok(lookup(Some((Budget::Reserve(proof), charge)), Some(slot))),
            Err(refused) => refused,
        };
        Err(limited(
            main.retry_after.min(reserve.retry_after),
            limits.ip_unauthenticated.items(&main),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_recently_used_exemption_goes_first_at_capacity() {
        let accepted = Accepted::new();
        let credential = |n: usize| digest("bearer", &n.to_string());
        for n in 0..MAX_ACCEPTED {
            accepted.remember(&credential(n));
        }
        accepted.remember(&credential(0));
        accepted.remember(&credential(MAX_ACCEPTED));
        assert_eq!(accepted.held(), MAX_ACCEPTED);
        assert!(!accepted.contains(&credential(1)));
        for n in [0, 2, MAX_ACCEPTED] {
            assert!(accepted.contains(&credential(n)), "{n}");
        }
    }
}
