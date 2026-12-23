//! The MCP request limits (mcp-host design D2 step 4, D13): a GCRA bucket per
//! `(household, client)` for every request and for tool calls, and one per account for
//! tool calls across that account's clients.
//!
//! The arithmetic is the gateway's: a key's theoretical arrival time moves one interval
//! per accepted request, and a request is admitted while it would not arrive more than a
//! burst ahead of now. A key whose arrival time has passed has a full bucket again, so
//! forgetting it changes nothing; such keys are dropped once a minute.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::config::McpRateLimit;

/// How often keys with a full bucket are dropped.
const SWEEP_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug)]
struct Buckets {
    /// Each key's theoretical arrival time.
    tats: HashMap<String, Instant>,
    /// When full buckets were last dropped.
    swept: Instant,
}

/// One keyed GCRA limit.
#[derive(Debug)]
pub struct KeyedLimit {
    interval: Duration,
    tolerance: Duration,
    buckets: Mutex<Buckets>,
}

impl KeyedLimit {
    /// `per_minute` sustained with bursts of `burst`.
    #[must_use]
    pub fn new(per_minute: u32, burst: u32) -> Self {
        let per_minute = per_minute.max(1);
        let burst = burst.max(1);
        let interval = Duration::from_secs(60) / per_minute;
        Self {
            interval,
            // A burst of `b` admits `b` requests at once: the first is free, and each
            // further one moves the arrival time by one interval.
            tolerance: interval * burst.saturating_sub(1),
            buckets: Mutex::new(Buckets {
                tats: HashMap::new(),
                swept: Instant::now(),
            }),
        }
    }

    /// Whether a request for `key` at `now` fits, recording it when it does.
    pub fn acquire_at(&self, key: &str, now: Instant) -> bool {
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if now.saturating_duration_since(buckets.swept) >= SWEEP_EVERY {
            buckets.tats.retain(|_, tat| *tat > now);
            buckets.swept = now;
        }
        let tat = buckets.tats.get(key).copied().unwrap_or(now);
        if tat.saturating_duration_since(now) > self.tolerance {
            return false;
        }
        buckets
            .tats
            .insert(key.to_owned(), tat.max(now) + self.interval);
        true
    }

    #[cfg(test)]
    fn held(&self) -> Vec<String> {
        self.buckets.lock().unwrap().tats.keys().cloned().collect()
    }

    /// [`KeyedLimit::acquire_at`] at the current instant.
    pub fn acquire(&self, key: &str) -> bool {
        self.acquire_at(key, Instant::now())
    }
}

/// The three buckets the endpoint enforces.
#[derive(Debug)]
pub struct Limits {
    /// Every request of one `(household, client)`.
    pub client_requests: KeyedLimit,
    /// Every tool call of one `(household, client)`.
    pub client_tools: KeyedLimit,
    /// Every tool call of one account, across its clients.
    pub account_tools: KeyedLimit,
}

impl Limits {
    /// The buckets of `config`.
    #[must_use]
    pub fn new(config: &McpRateLimit) -> Self {
        Self {
            client_requests: KeyedLimit::new(config.requests_per_minute, config.tool_call_burst),
            client_tools: KeyedLimit::new(config.tool_calls_per_minute, config.tool_call_burst),
            account_tools: KeyedLimit::new(
                config.account_tool_calls_per_minute,
                config.tool_call_burst,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_of_31_tool_calls_throttles_the_31st() {
        let limit = KeyedLimit::new(120, 30);
        let now = Instant::now();

        for call in 0..30 {
            assert!(limit.acquire_at("home/alice", now), "call {call}");
        }

        assert!(!limit.acquire_at("home/alice", now));
        // One minute later the bucket has refilled.
        assert!(limit.acquire_at("home/alice", now + Duration::from_secs(60)));
    }

    #[test]
    fn another_client_has_its_own_bucket() {
        let limit = KeyedLimit::new(120, 30);
        let now = Instant::now();
        for _ in 0..30 {
            assert!(limit.acquire_at("home/alice", now));
        }

        assert!(limit.acquire_at("home/bob", now));
    }

    #[test]
    fn clients_that_owe_nothing_are_forgotten_after_a_minute() {
        let limit = KeyedLimit::new(1, 2);
        let now = Instant::now();
        for client in 0..100 {
            assert!(limit.acquire_at(&client.to_string(), now));
        }
        assert!(limit.acquire_at("busy", now));
        assert!(limit.acquire_at("busy", now));

        let later = now + Duration::from_secs(60);
        assert!(limit.acquire_at("new", later));

        let mut held = limit.held();
        held.sort_unstable();
        assert_eq!(held, ["busy", "new"]);
        // Its second request still counts.
        assert!(limit.acquire_at("busy", later));
        assert!(!limit.acquire_at("busy", later));
    }

    #[test]
    fn an_account_cap_spans_clients() {
        let limits = Limits::new(&McpRateLimit {
            account_tool_calls_per_minute: 2,
            tool_call_burst: 2,
            ..McpRateLimit::default()
        });
        let now = Instant::now();

        assert!(limits.account_tools.acquire_at("account", now));
        assert!(limits.account_tools.acquire_at("account", now));
        assert!(!limits.account_tools.acquire_at("account", now));
    }
}
