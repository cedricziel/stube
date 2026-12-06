//! The `[jobs]` configuration section (D11).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Deserializer, de};

use crate::registry::KindRegistry;

/// `[jobs]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct JobsConfig {
    /// How long running handlers may finish after a shutdown signal, such as `30s`.
    #[serde(deserialize_with = "duration")]
    pub shutdown_grace: Duration,
    /// Per-queue settings, `[jobs.queues.<queue>]`; a queue without a table runs in
    /// the server with the default concurrency.
    pub queues: BTreeMap<String, QueueConfig>,
}

/// `[jobs.queues.<queue>]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct QueueConfig {
    /// Jobs of the queue one process runs at a time.
    pub concurrency: usize,
    /// Which process claims the queue.
    pub run_in: RunIn,
}

/// The process kind that claims a queue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunIn {
    /// The server (`stube`).
    #[default]
    Serve,
    /// Worker processes (`stube worker --queues …`) only.
    Worker,
}

/// The queues a process claims, with their concurrency.
pub type QueuePlan = BTreeMap<String, usize>;

impl JobsConfig {
    /// The section path the server registers this type under.
    pub const SECTION: &'static str = "jobs";
    /// The keys of the section that hold secrets.
    pub const SECRET_KEYS: &'static [&'static str] = &[];

    /// The queues the server claims: every queue a job kind uses or the configuration
    /// names, except those configured `run_in = "worker"`.
    #[must_use]
    pub fn serve_queues(&self, registry: &KindRegistry) -> QueuePlan {
        let mut queues: BTreeSet<String> = registry.queues();
        queues.extend(self.queues.keys().cloned());
        queues
            .into_iter()
            .map(|queue| (self.queue(&queue), queue))
            .filter(|(config, _)| config.run_in == RunIn::Serve)
            .map(|(config, queue)| (queue, config.concurrency))
            .collect()
    }

    /// The queues a worker started with `--queues names` claims, wherever they are
    /// configured to run, with `concurrency` overriding the configured one.
    #[must_use]
    pub fn worker_queues(&self, names: &[String], concurrency: Option<usize>) -> QueuePlan {
        names
            .iter()
            .map(|queue| {
                let n = concurrency.unwrap_or_else(|| self.queue(queue).concurrency);
                (queue.clone(), n)
            })
            .collect()
    }

    fn queue(&self, queue: &str) -> QueueConfig {
        self.queues.get(queue).copied().unwrap_or_default()
    }
}

impl Default for JobsConfig {
    fn default() -> Self {
        Self {
            shutdown_grace: Duration::from_secs(30),
            queues: BTreeMap::new(),
        }
    }
}

impl Default for QueueConfig {
    fn default() -> Self {
        Self {
            concurrency: 4,
            run_in: RunIn::Serve,
        }
    }
}

/// A duration written as `<integer><unit>`: `500ms`, `30s`, `5m`, `1h`, like the rest of
/// the server's configuration.
fn duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_duration(&text).ok_or_else(|| {
        de::Error::invalid_value(
            de::Unexpected::Str(&text),
            &"a duration such as 500ms, 30s, 5m or 1h",
        )
    })
}

fn parse_duration(text: &str) -> Option<Duration> {
    let split = text.find(|c: char| !c.is_ascii_digit())?;
    let (number, unit) = text.split_at(split);
    let number: u64 = number.parse().ok()?;
    match unit {
        "ms" => Some(Duration::from_millis(number)),
        "s" => Some(Duration::from_secs(number)),
        "m" => number.checked_mul(60).map(Duration::from_secs),
        "h" => number.checked_mul(3600).map(Duration::from_secs),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::BoxFuture;
    use stube_sdk::jobs::{JobCtx, JobHandler, JobKind, JobOutcome};

    use super::*;

    struct Done;

    impl JobHandler for Done {
        fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    #[test]
    fn serve_and_worker_queue_plans() {
        let config: JobsConfig = serde_json::from_value(serde_json::json!({
            "shutdown_grace": "10s",
            "queues": {
                "ml": {"run_in": "worker", "concurrency": 2},
                "media": {"concurrency": 8},
            },
        }))
        .unwrap();
        let mut registry = KindRegistry::default();
        for (kind, queue) in [
            ("files.thumbnail", "default"),
            ("photos.embed", "ml"),
            ("photos.preview", "media"),
        ] {
            registry.register("x", JobKind::new(kind, Arc::new(Done)).queue(queue));
        }

        assert_eq!(config.shutdown_grace, Duration::from_secs(10));
        assert_eq!(
            config.serve_queues(&registry),
            QueuePlan::from([("default".into(), 4), ("media".into(), 8)])
        );
        assert_eq!(
            config.worker_queues(&["ml".into()], None),
            QueuePlan::from([("ml".into(), 2)])
        );
        assert_eq!(
            config.worker_queues(&["ml".into()], Some(1)),
            QueuePlan::from([("ml".into(), 1)])
        );
    }

    #[test]
    fn defaults_and_bad_values() {
        let empty: JobsConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, JobsConfig::default());
        assert_eq!(empty.shutdown_grace, Duration::from_secs(30));
        for bad in [
            r#"{"shutdown_grace": "30"}"#,
            r#"{"queues": {"ml": {"run_in": "elsewhere"}}}"#,
        ] {
            assert!(serde_json::from_str::<JobsConfig>(bad).is_err(), "{bad}");
        }
    }
}
