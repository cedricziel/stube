//! The in-memory aggregator for calls rejected before dispatch (mcp-host design D4): a
//! throttled or scope-denied call does not get a row of its own. Calls with the same
//! (household, account, client, tool, outcome) within a minute share one, which carries
//! their `count` and no argument hash.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use stube_sdk::{AccountId, ClientId, HouseholdId};

use crate::audit::{Entry, Outcome};

/// How long a key collects calls before it becomes a row.
pub const WINDOW: Duration = Duration::from_secs(60);

/// The most keys held before new ones are folded into [`OVERFLOW_TOOL`].
pub const MAX_KEYS: usize = 10_000;

/// The tool name overflow is recorded under.
pub const OVERFLOW_TOOL: &str = "*";

/// A rejected call.
#[derive(Debug, Clone, Copy)]
pub struct Rejected<'a> {
    /// The household of the token.
    pub household: HouseholdId,
    /// The account behind the token.
    pub account: AccountId,
    /// The client the token was issued to.
    pub client: &'a ClientId,
    /// The tool the call named, which must be in the catalog.
    pub tool: &'a str,
    /// Why it was rejected: [`Outcome::RateLimited`] or [`Outcome::DeniedScope`].
    pub outcome: Outcome,
    /// The protocol revision of the request.
    pub protocol_version: &'a str,
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct Key {
    household: HouseholdId,
    account: AccountId,
    client: String,
    tool: String,
    outcome: Outcome,
}

#[derive(Debug)]
struct Bucket {
    count: i32,
    opened: Instant,
    protocol_version: String,
}

/// Counts rejected calls until their window closes.
#[derive(Debug)]
pub struct Aggregator {
    max_keys: usize,
    buckets: Mutex<HashMap<Key, Bucket>>,
}

impl Default for Aggregator {
    fn default() -> Self {
        Self::with_capacity(MAX_KEYS)
    }
}

impl Aggregator {
    /// An aggregator that holds at most `max_keys` keys before folding the rest into
    /// [`OVERFLOW_TOOL`]. The folded keys are one per (household, account, client,
    /// outcome), so they stay bounded by the authenticated identities.
    #[must_use]
    pub fn with_capacity(max_keys: usize) -> Self {
        Self {
            max_keys,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Counts `call`, opening its window at `now` when it is the key's first.
    pub fn note(&self, call: Rejected<'_>, now: Instant) {
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut key = Key {
            household: call.household,
            account: call.account,
            client: call.client.as_str().to_owned(),
            tool: call.tool.to_owned(),
            outcome: call.outcome,
        };
        if !buckets.contains_key(&key) && buckets.len() >= self.max_keys {
            OVERFLOW_TOOL.clone_into(&mut key.tool);
        }
        buckets
            .entry(key)
            .and_modify(|bucket| bucket.count = bucket.count.saturating_add(1))
            .or_insert_with(|| Bucket {
                count: 1,
                opened: now,
                protocol_version: call.protocol_version.to_owned(),
            });
    }

    /// The rows of every key whose window closed by `now`, removing them.
    pub fn take_due(&self, now: Instant) -> Vec<Entry> {
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        buckets
            .extract_if(|_, bucket| now.saturating_duration_since(bucket.opened) >= WINDOW)
            .map(|(key, bucket)| Entry {
                household: key.household,
                account: key.account,
                client: ClientId::new(key.client),
                tool: key.tool,
                arguments_hmac: None,
                outcome: key.outcome,
                problem_type: None,
                protocol_version: bucket.protocol_version,
                duration_ms: 0,
                count: bucket.count,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call<'a>(
        household: HouseholdId,
        client: &'a ClientId,
        tool: &'a str,
        outcome: Outcome,
    ) -> Rejected<'a> {
        Rejected {
            household,
            account: AccountId::new(),
            client,
            tool,
            outcome,
            protocol_version: "2026-07-28",
        }
    }

    #[test]
    fn a_key_becomes_one_row_when_its_window_closes() {
        let aggregator = Aggregator::default();
        let (household, client) = (HouseholdId::new(), ClientId::new("agent"));
        let account = AccountId::new();
        let start = Instant::now();
        let throttled = Rejected {
            account,
            ..call(household, &client, "demo_get", Outcome::RateLimited)
        };
        for second in 0..500 {
            aggregator.note(throttled, start + Duration::from_millis(second));
        }

        assert_eq!(aggregator.take_due(start + WINDOW / 2).len(), 0);
        let rows = aggregator.take_due(start + WINDOW);

        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].count, rows[0].tool.as_str()), (500, "demo_get"));
        assert_eq!(rows[0].outcome, Outcome::RateLimited);
        assert_eq!(rows[0].arguments_hmac, None);
        assert_eq!(aggregator.take_due(start + WINDOW * 2).len(), 0);
    }

    #[test]
    fn outcomes_and_tools_are_separate_keys() {
        let aggregator = Aggregator::default();
        let (household, client) = (HouseholdId::new(), ClientId::new("agent"));
        let account = AccountId::new();
        let start = Instant::now();
        for (tool, outcome) in [
            ("demo_get", Outcome::RateLimited),
            ("demo_get", Outcome::DeniedScope),
            ("demo_put", Outcome::DeniedScope),
        ] {
            let rejected = Rejected {
                account,
                ..call(household, &client, tool, outcome)
            };
            aggregator.note(rejected, start);
        }

        assert_eq!(aggregator.take_due(start + WINDOW).len(), 3);
    }

    #[test]
    fn keys_past_the_cap_fold_into_the_overflow_tool() {
        let aggregator = Aggregator::with_capacity(2);
        let (household, client) = (HouseholdId::new(), ClientId::new("agent"));
        let account = AccountId::new();
        let start = Instant::now();
        for tool in ["a", "b", "c", "d", "a"] {
            let rejected = Rejected {
                account,
                ..call(household, &client, tool, Outcome::RateLimited)
            };
            aggregator.note(rejected, start);
        }

        let mut rows: Vec<(String, i32)> = aggregator
            .take_due(start + WINDOW)
            .into_iter()
            .map(|row| (row.tool, row.count))
            .collect();
        rows.sort();

        assert_eq!(
            rows,
            [
                ("*".to_owned(), 2),
                ("a".to_owned(), 2),
                ("b".to_owned(), 1)
            ]
        );
    }
}
