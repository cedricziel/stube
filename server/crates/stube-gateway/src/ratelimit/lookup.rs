//! Checking credentials that cost a lookup or a password hash to refuse.
//!
//! A check is charged before it runs and refunded when the credential is accepted, so
//! neither parallel requests nor requests the client gives up on get a free one. A
//! credential that was accepted a short while ago is not charged, so refused ones from
//! the same address cannot lock it out; it is still verified every time.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::response::Response;
use sha2::{Digest as _, Sha256};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::{Buckets, IpKey, Limiter, RateLimits, Unauthenticated, limited};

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

    fn with<T>(&self, run: impl FnOnce(&mut Buckets<Digest>) -> T) -> T {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.sweep(Instant::now());
        run(&mut held)
    }
}

/// The checks in flight per address; an address without any is not held.
#[derive(Default)]
pub(super) struct Slots(Mutex<HashMap<IpKey, Arc<Semaphore>>>);

impl Slots {
    fn of(&self, ip: IpKey) -> Arc<Semaphore> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let slots = held
            .entry(ip)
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
    ip: IpKey,
    /// Both `Some` until the drop, which releases them before it looks at the count.
    semaphore: Option<Arc<Semaphore>>,
    permit: Option<OwnedSemaphorePermit>,
}

impl Slot {
    fn new(limits: &RateLimits, ip: IpKey) -> Self {
        Self {
            limits: limits.clone(),
            ip,
            semaphore: Some(limits.0.slots.of(ip)),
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
            .get(&self.ip)
            .is_some_and(|slots| Arc::strong_count(slots) == 1)
        {
            held.remove(&self.ip);
        }
    }
}

/// Which budget a check was charged to.
#[derive(Clone, Copy)]
enum Budget {
    Main,
    Reserve,
}

/// Leave to check one credential. Dropping it unsettled, because the check timed out or
/// the client went away, keeps the charge.
pub(crate) struct Lookup {
    unauthenticated: Unauthenticated,
    credential: Digest,
    /// `None` for a credential accepted lately.
    charged: Option<Budget>,
    _slot: Option<Slot>,
}

impl Lookup {
    fn limiter(&self, budget: Budget) -> &Limiter<IpKey> {
        match budget {
            Budget::Main => &self.unauthenticated.limits.0.ip_unauthenticated,
            Budget::Reserve => &self.unauthenticated.limits.0.lookup_reserve,
        }
    }

    /// The credential is valid: it cost nothing, and its next checks need no budget.
    pub(crate) fn accepted(self) {
        self.unauthenticated
            .limits
            .0
            .accepted
            .remember(&self.credential);
        self.failed();
    }

    /// The check failed on the server's side, which costs the client nothing.
    pub(crate) fn failed(self) {
        if let Some(budget) = self.charged {
            self.limiter(budget).refund(&self.unauthenticated.ip);
        }
    }

    /// The credential is not valid (any more).
    pub(crate) fn refused(self) {
        self.unauthenticated
            .limits
            .0
            .accepted
            .forget(&self.credential);
        if self.charged.is_none() {
            self.limiter(Budget::Main)
                .acquire(&self.unauthenticated.ip, Instant::now());
        }
    }
}

impl Unauthenticated {
    /// Leave to check `credential`, of `kind`, which costs a lookup or a password hash.
    ///
    /// # Errors
    ///
    /// The `429` when it must not be checked now.
    pub(crate) async fn lookup(&self, kind: &str, credential: &str) -> Result<Lookup, Response> {
        let limits = &self.limits.0;
        let credential: Digest = Sha256::new()
            .chain_update(kind)
            .chain_update([0])
            .chain_update(credential)
            .finalize()
            .into();
        let lookup = |charged, slot| Lookup {
            unauthenticated: self.clone(),
            credential,
            charged,
            _slot: slot,
        };
        if limits.accepted.contains(&credential) {
            return Ok(lookup(None, None));
        }
        let mut slot = Slot::new(&self.limits, self.ip);
        let turn = slot.wait().await;
        // A request beside this one may have shown the credential to be valid meanwhile.
        if limits.accepted.contains(&credential) {
            return Ok(lookup(None, None));
        }
        if !turn {
            return Err(limited(LOOKUP_WAIT, []));
        }
        let now = Instant::now();
        let main = limits.ip_unauthenticated.acquire(&self.ip, now);
        if main.allowed {
            return Ok(lookup(Some(Budget::Main), Some(slot)));
        }
        let reserve = limits.lookup_reserve.acquire(&self.ip, now);
        if reserve.allowed {
            return Ok(lookup(Some(Budget::Reserve), Some(slot)));
        }
        Err(limited(
            main.retry_after.min(reserve.retry_after),
            limits.ip_unauthenticated.items(&main),
        ))
    }
}
