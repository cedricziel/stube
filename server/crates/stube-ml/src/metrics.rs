//! The worker's `OpenMetrics` document (photo-intelligence design D3): request counts by
//! endpoint, model and outcome, inference and batch histograms, and queue/loaded gauges.
//! No label carries content or a household.

use prometheus_client::encoding::text::encode;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;
use prometheus_client::metrics::histogram::{Histogram, exponential_buckets};
use prometheus_client::registry::Registry;

/// The worker's metrics registry.
#[derive(Debug)]
pub struct Metrics {
    registry: Registry,
    requests: Family<Vec<(&'static str, String)>, Counter>,
    inference: Family<Vec<(&'static str, String)>, Histogram>,
    batch: Family<Vec<(&'static str, String)>, Histogram>,
    queue: Family<Vec<(&'static str, String)>, Gauge>,
    loaded: Family<Vec<(&'static str, String)>, Gauge>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    /// An empty registry with the five metric families.
    #[must_use]
    pub fn new() -> Self {
        let mut registry = Registry::default();
        let requests = Family::<Vec<(&'static str, String)>, Counter>::default();
        registry.register(
            "stube_ml_requests",
            "Requests by endpoint, model and outcome",
            requests.clone(),
        );
        let inference =
            Family::<Vec<(&'static str, String)>, Histogram>::new_with_constructor(|| {
                Histogram::new(exponential_buckets(0.005, 2.0, 12))
            });
        registry.register(
            "stube_ml_inference_seconds",
            "One inference batch's duration by model",
            inference.clone(),
        );
        let batch = Family::<Vec<(&'static str, String)>, Histogram>::new_with_constructor(|| {
            Histogram::new(exponential_buckets(1.0, 2.0, 6))
        });
        registry.register(
            "stube_ml_batch_size",
            "Images per inference batch by model",
            batch.clone(),
        );
        let queue = Family::<Vec<(&'static str, String)>, Gauge>::default();
        registry.register(
            "stube_ml_queue_depth",
            "Images waiting for a model",
            queue.clone(),
        );
        let loaded = Family::<Vec<(&'static str, String)>, Gauge>::default();
        registry.register(
            "stube_ml_model_loaded",
            "Whether a model is loaded (1) or not (0)",
            loaded.clone(),
        );
        Self {
            registry,
            requests,
            inference,
            batch,
            queue,
            loaded,
        }
    }

    /// Counts one request.
    pub fn request(&self, endpoint: &str, model: &str, outcome: &str) {
        self.requests
            .get_or_create(&vec![
                ("endpoint", endpoint.to_owned()),
                ("model", model.to_owned()),
                ("outcome", outcome.to_owned()),
            ])
            .inc();
    }

    /// Records one inference batch of `size` images taking `seconds`.
    #[expect(clippy::cast_precision_loss, reason = "batch sizes are far below 2^52")]
    pub fn batch(&self, model: &str, size: usize, seconds: f64) {
        let labels = vec![("model", model.to_owned())];
        self.inference.get_or_create(&labels).observe(seconds);
        self.batch.get_or_create(&labels).observe(size as f64);
    }

    /// Sets a model's queue depth.
    pub fn queue(&self, model: &str, depth: i64) {
        self.queue
            .get_or_create(&vec![("model", model.to_owned())])
            .set(depth);
    }

    /// Sets whether a model is loaded.
    pub fn loaded(&self, model: &str, loaded: bool) {
        self.loaded
            .get_or_create(&vec![("model", model.to_owned())])
            .set(i64::from(loaded));
    }

    /// The `OpenMetrics` text document.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut text = String::new();
        // The encoder only fails on a writer error; a `String` cannot fail.
        let _ = encode(&mut text, &self.registry);
        text
    }
}
