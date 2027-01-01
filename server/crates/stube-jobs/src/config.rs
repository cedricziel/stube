//! The `[jobs]` configuration section (design D11): the shutdown grace, the queue
//! overrides that decide where a queue runs, and the retention and stream limits the
//! event and client-event loops read.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Deserializer, de};

/// `[jobs]`. Unknown keys fail startup through the server's section registry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct JobsConfig {
    /// How long a shutdown waits for running handlers before returning their jobs to
    /// `pending` (D5).
    #[serde(deserialize_with = "deserialize_duration")]
    pub shutdown_grace: Duration,
    /// `[jobs.queues.<q>]`, by queue name.
    pub queues: BTreeMap<String, QueueConfig>,
    /// `[jobs.events]`.
    pub events: EventsConfig,
    /// `[jobs.sse]`.
    pub sse: SseConfig,
}

impl JobsConfig {
    /// The section path.
    pub const SECTION: &'static str = "jobs";
    /// The secret keys, relative to the section.
    pub const SECRET_KEYS: &'static [&'static str] = &[];

    /// `queue`'s settings: its override, or the defaults.
    #[must_use]
    pub fn queue(&self, queue: &str) -> QueueConfig {
        self.queues
            .get(queue)
            .copied()
            .unwrap_or_else(|| match queue {
                // One at a time: previews (change shared-thumbnails, design D3), songs in mounted
                // folders (files design D29), batches of the photo worker (photo-intelligence
                // design D4), and rebuilds of the search index, which run for minutes, one
                // household after the other (search-and-activity design D3). Also checks of new
                // modules, so that one which ends the server takes no other with it
                // (module-installation design D4).
                "thumbnails" | "music-mounted" | "ml" | "search-rebuild" | "core-modules" => {
                    QueueConfig::served(1)
                }
                // While one household has many changes, the other place serves the rest.
                "search" => QueueConfig::served(2),
                _ => QueueConfig::default(),
            })
    }

    /// Checks what types alone cannot: at least one job per loop, a retention long
    /// enough to be useful, and a hard retention limit no shorter than the soft one.
    ///
    /// # Errors
    ///
    /// [`JobsConfigError`] naming the first key outside its range.
    pub fn validate(&self) -> Result<(), JobsConfigError> {
        if self.shutdown_grace > MAX_SHUTDOWN_GRACE {
            return Err(invalid(
                "jobs.shutdown_grace",
                "STUBE_JOBS__SHUTDOWN_GRACE",
                "must be at most 5m",
            ));
        }
        for (queue, settings) in &self.queues {
            if settings.concurrency == 0 {
                return Err(invalid_owned(
                    format!("jobs.queues.{queue}.concurrency"),
                    format!(
                        "STUBE_JOBS__QUEUES__{}__CONCURRENCY",
                        queue.to_uppercase().replace('-', "_")
                    ),
                    "must be at least 1",
                ));
            }
        }
        if self.events.lane_concurrency == 0 {
            return Err(invalid(
                "jobs.events.lane_concurrency",
                "STUBE_JOBS__EVENTS__LANE_CONCURRENCY",
                "must be at least 1",
            ));
        }
        if self.events.retention < MIN_RETENTION {
            return Err(invalid(
                "jobs.events.retention",
                "STUBE_JOBS__EVENTS__RETENTION",
                "must keep events for at least 1h, or a resume after a deploy finds nothing",
            ));
        }
        if self.events.max_retention < self.events.retention {
            return Err(invalid(
                "jobs.events.max_retention",
                "STUBE_JOBS__EVENTS__MAX_RETENTION",
                "must be at least `jobs.events.retention`",
            ));
        }
        if self.sse.max_connections == 0 {
            return Err(invalid(
                "jobs.sse.max_connections",
                "STUBE_JOBS__SSE__MAX_CONNECTIONS",
                "must be at least 1",
            ));
        }
        if self.sse.per_client == 0 {
            return Err(invalid(
                "jobs.sse.per_client",
                "STUBE_JOBS__SSE__PER_CLIENT",
                "must be at least 1",
            ));
        }
        Ok(())
    }

    /// Fails when `queues` (the queues a job kind is registered on) does not contain
    /// every `[jobs.queues.<q>]` name. A typo would leave the real queue in the server
    /// while the worker claims the misspelt one, so both processes claim it (D11).
    ///
    /// # Errors
    ///
    /// [`JobsConfigError`] naming the unknown queue.
    pub fn validate_queues<'a>(
        &'a self,
        queues: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), JobsConfigError> {
        let known: BTreeSet<&str> = queues.into_iter().collect();
        for queue in self.queues.keys() {
            if !known.contains(queue.as_str()) {
                return Err(invalid_owned(
                    format!("jobs.queues.{queue}"),
                    format!(
                        "STUBE_JOBS__QUEUES__{}__CONCURRENCY",
                        queue.to_uppercase().replace('-', "_")
                    ),
                    "no compiled-in module runs a job kind on this queue",
                ));
            }
        }
        Ok(())
    }
}

/// The shortest retention worth configuring: a resume after a deploy must still find its
/// events.
const MIN_RETENTION: Duration = Duration::from_secs(3600);

impl Default for JobsConfig {
    fn default() -> Self {
        Self {
            shutdown_grace: Duration::from_secs(30),
            queues: BTreeMap::new(),
            events: EventsConfig::default(),
            sse: SseConfig::default(),
        }
    }
}

/// The longest shutdown grace the design allows: longer is a hung process, not a
/// draining one.
const MAX_SHUTDOWN_GRACE: Duration = Duration::from_secs(300);

/// `[jobs.queues.<q>]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct QueueConfig {
    /// How many jobs of the queue this process runs at once.
    pub concurrency: usize,
    /// Which process claims the queue.
    pub run_in: RunIn,
}

impl QueueConfig {
    /// The settings of a queue the server claims with `concurrency` jobs in flight.
    #[must_use]
    pub fn served(concurrency: usize) -> Self {
        Self {
            concurrency,
            run_in: RunIn::Serve,
        }
    }

    /// The settings of a queue a `stube worker` claims with `concurrency` jobs in flight.
    #[must_use]
    pub fn on_a_worker(concurrency: usize) -> Self {
        Self {
            concurrency,
            run_in: RunIn::Worker,
        }
    }
}

impl Default for QueueConfig {
    fn default() -> Self {
        Self::served(4)
    }
}

/// Where a queue's jobs run (D11).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunIn {
    /// In the server process.
    #[default]
    Serve,
    /// In a worker process, `stube worker --queues`.
    Worker,
}

/// `[jobs.events]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct EventsConfig {
    /// How long an event is kept while every subscriber is past it.
    #[serde(deserialize_with = "deserialize_duration")]
    pub retention: Duration,
    /// The hard limit after which a lagging subscriber no longer keeps an event.
    #[serde(deserialize_with = "deserialize_duration")]
    pub max_retention: Duration,
    /// How many lanes one process delivers at once.
    pub lane_concurrency: usize,
}

impl Default for EventsConfig {
    fn default() -> Self {
        Self {
            retention: Duration::from_hours(168),
            max_retention: Duration::from_hours(720),
            lane_concurrency: 4,
        }
    }
}

/// `[jobs.sse]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SseConfig {
    /// How many event streams the instance serves at once.
    pub max_connections: usize,
    /// How many streams one account and client may open.
    pub per_client: usize,
}

impl Default for SseConfig {
    fn default() -> Self {
        Self {
            max_connections: 2_000,
            per_client: 4,
        }
    }
}

/// A `[jobs]` key outside its allowed range.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid `{key}`: {reason}; set it in the configuration file or with {var}")]
pub struct JobsConfigError {
    /// The dotted key.
    pub key: String,
    /// The environment variable that sets it.
    pub var: String,
    /// What is wrong.
    pub reason: &'static str,
}

fn invalid(key: &'static str, var: &'static str, reason: &'static str) -> JobsConfigError {
    invalid_owned(key.to_owned(), var.to_owned(), reason)
}

fn invalid_owned(key: String, var: String, reason: &'static str) -> JobsConfigError {
    JobsConfigError { key, var, reason }
}

/// Durations as `0` or `<integer><unit>`, the units the server's and the blob
/// configuration accept: `250ms`, `30s`, `15m`, `2h`, `7d`.
fn deserialize_duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_duration(&text).ok_or_else(|| {
        de::Error::invalid_value(
            de::Unexpected::Str(&text),
            &"a duration such as 0, 250ms, 30s, 15m or 7d",
        )
    })
}

fn parse_duration(text: &str) -> Option<Duration> {
    if text == "0" {
        return Some(Duration::ZERO);
    }
    let split = text.find(|c: char| !c.is_ascii_digit())?;
    let (number, unit) = text.split_at(split);
    let number: u64 = number.parse().ok()?;
    match unit {
        "ms" => number.checked_mul(1).map(Duration::from_millis),
        "s" => number.checked_mul(1000).map(Duration::from_millis),
        "m" => number.checked_mul(60_000).map(Duration::from_millis),
        "h" => number.checked_mul(3_600_000).map(Duration::from_millis),
        "d" => number.checked_mul(86_400_000).map(Duration::from_millis),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_design() {
        let config = JobsConfig::default();
        assert_eq!(config.shutdown_grace, Duration::from_secs(30));
        assert_eq!(config.queue("default").concurrency, 4);
        assert_eq!(config.queue("default").run_in, RunIn::Serve);
        assert_eq!(config.queue("thumbnails").concurrency, 1);
        assert_eq!(config.queue("music-mounted").concurrency, 1);
        assert_eq!(config.queue("search"), QueueConfig::served(2));
        assert_eq!(config.queue("search-rebuild"), QueueConfig::served(1));
        assert_eq!(config.queue("core-modules"), QueueConfig::served(1));
        assert_eq!(config.events.retention, Duration::from_hours(168));
        assert_eq!(config.events.max_retention, Duration::from_hours(720));
        assert_eq!(config.events.lane_concurrency, 4);
        assert_eq!(config.sse.max_connections, 2_000);
        assert_eq!(config.sse.per_client, 4);
        config.validate().unwrap();
    }

    #[test]
    fn ml_queue_runs_one_job() {
        assert_eq!(JobsConfig::default().queue("ml"), QueueConfig::served(1));
    }

    #[test]
    fn durations_take_every_unit_and_zero() {
        assert_eq!(parse_duration("0"), Some(Duration::ZERO));
        assert_eq!(parse_duration("250ms"), Some(Duration::from_millis(250)));
        assert_eq!(parse_duration("30s"), Some(Duration::from_secs(30)));
        assert_eq!(parse_duration("15m"), Some(Duration::from_mins(15)));
        assert_eq!(parse_duration("2h"), Some(Duration::from_secs(7_200)));
        assert_eq!(parse_duration("7d"), Some(Duration::from_hours(168)));
        for bad in ["", "30", "s", "1.5s", "-1s", "3 s", "1w"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_zero_concurrency_or_short_retention_is_refused() {
        let mut config = JobsConfig::default();
        config.queues.insert(
            "ml".into(),
            QueueConfig {
                concurrency: 0,
                ..QueueConfig::default()
            },
        );
        let error = config.validate().unwrap_err();
        assert_eq!(error.key, "jobs.queues.ml.concurrency");

        let mut config = JobsConfig::default();
        config.events.retention = Duration::from_secs(60);
        let error = config.validate().unwrap_err();
        assert_eq!(error.key, "jobs.events.retention");

        let mut config = JobsConfig::default();
        config.events.max_retention = Duration::from_secs(1);
        let error = config.validate().unwrap_err();
        assert_eq!(error.key, "jobs.events.max_retention");
    }

    #[test]
    fn a_queue_no_kind_runs_on_is_refused() {
        let mut config = JobsConfig::default();
        config
            .queues
            .insert("mI".into(), QueueConfig::on_a_worker(1));

        let error = config.validate_queues(["default", "ml"]).unwrap_err();
        assert_eq!(error.key, "jobs.queues.mI");
        config.validate_queues(["default", "ml", "mI"]).unwrap();
    }
}
