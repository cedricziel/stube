//! The job system's metrics, registered under the core's name.

use prometheus_client::metrics::counter::Counter;
use stube_sdk::SharedMetrics;

/// Counters and gauges of the job system.
#[derive(Debug, Clone, Default)]
pub struct JobMetrics {
    /// Expired leases whose failure could not be recorded
    /// (`stube_job_reap_errors_total`).
    pub reap_errors: Counter,
}

impl JobMetrics {
    /// Registers the metrics in the server's registry.
    pub fn register(&self, shared: &SharedMetrics) {
        shared.register(
            "core",
            "stube_job_reap_errors",
            "Expired job leases whose failure could not be recorded.",
            self.reap_errors.clone(),
        );
    }
}
