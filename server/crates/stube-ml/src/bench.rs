//! JSON output for the opt-in ML worker benchmark.

#![expect(
    clippy::unwrap_used,
    reason = "the report contract test should panic on failure"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use serde::Serialize;
use stube_ml_proto::catalog::{Catalog, CatalogEntry, ModelKey, Task};

/// Benchmark measurements for one model.
#[derive(Debug, Clone, Serialize)]
pub struct ModelReport {
    /// Full catalog key.
    pub model: ModelKey,
    /// Requests per second for each worker route.
    pub throughput_per_second: BTreeMap<String, f64>,
    /// The 95th percentile latency of single-text requests in milliseconds.
    pub p95_text_latency_ms: f64,
    /// Process resident set size in bytes after measurement.
    pub rss_bytes: u64,
}

/// JSON-serializable benchmark result.
#[derive(Debug, Clone, Serialize)]
pub struct BenchmarkReport {
    /// Models in the requested profile or key list, including models without samples.
    pub models: Vec<ModelReport>,
}

/// Runs each configured model against the checked-in photo and text fixtures.
///
/// # Errors
///
/// Returns an error when a configured model is missing, cannot load, rejects a fixture,
/// or the process RSS cannot be read.
pub async fn run(
    config: &crate::config::Config,
    catalog: &Catalog,
) -> Result<BenchmarkReport, String> {
    let entries = crate::models::resolve(catalog, &config.models, false)
        .map_err(|error| error.to_string())?;
    let configured: Vec<_> = entries.iter().map(|entry| entry.key.clone()).collect();
    let mut reports = Vec::with_capacity(entries.len());
    for entry in &entries {
        reports.push(run_model(entry, config).await?);
    }
    Ok(build_report(&configured, &reports))
}

async fn run_model(
    entry: &CatalogEntry,
    config: &crate::config::Config,
) -> Result<ModelReport, String> {
    let verified = crate::models::verify(&config.model_dir, &[entry]);
    if verified.state(&entry.key) != stube_ml_proto::wire::ModelState::Ready {
        return Err(format!("model {} is not installed and verified", entry.key));
    }
    let (inference, errors) =
        crate::inference::InferenceSet::load_with_config(&[entry], &config.model_dir, config);
    if !errors.is_empty() {
        return Err(format!("model {} failed to load: {errors:?}", entry.key));
    }

    let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut throughput_per_second = BTreeMap::new();
    let mut text_latencies = Vec::new();
    match entry.task {
        Task::ImageText => {
            let image_files = [
                "golden/dog-bo.jpg",
                "golden/dog-fala.jpg",
                "golden/dog-barney.jpg",
                "golden/cat-socks.jpg",
                "golden/cat-larry.jpg",
                "golden/cat-domestic.jpg",
                "golden/obama-senate.jpg",
                "golden/obama-profile.jpg",
                "golden/biden-2009.jpg",
                "golden/biden-2021.jpg",
                "golden/trump-2017.jpg",
                "faces/two-people.jpg",
            ];
            let started = Instant::now();
            for file in image_files {
                let path = fixture_root.join(file);
                let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
                inference
                    .image(&entry.key, &bytes)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
            throughput_per_second.insert(
                "image-embeddings".to_owned(),
                rate(image_files.len(), started.elapsed()),
            );
            let texts = [
                "a photograph of a dog",
                "a photograph of a cat",
                "a portrait of Barack Obama",
                "a portrait of Joe Biden",
                "a portrait of Donald Trump",
                "a portrait of a person",
            ];
            let started = Instant::now();
            for text in texts {
                let request_started = Instant::now();
                let results = inference
                    .texts(&entry.key, &[text.to_owned()])
                    .await
                    .map_err(|error| format!("text inference failed: {error:?}"))?;
                results
                    .into_iter()
                    .next()
                    .ok_or_else(|| "text route returned no result".to_owned())?
                    .map_err(|error| error.to_string())?;
                text_latencies.push(request_started.elapsed().as_secs_f64() * 1000.0);
            }
            throughput_per_second.insert(
                "text-embeddings".to_owned(),
                rate(texts.len(), started.elapsed()),
            );
        }
        Task::Face => {
            let files = [
                "golden/obama-senate.jpg",
                "golden/obama-profile.jpg",
                "golden/biden-2009.jpg",
                "golden/biden-2021.jpg",
                "golden/trump-2017.jpg",
                "faces/two-people.jpg",
            ];
            let started = Instant::now();
            for file in files {
                let path = fixture_root.join(file);
                let bytes = Bytes::from(std::fs::read(&path).map_err(|error| error.to_string())?);
                let result = inference
                    .face_images(&entry.key, vec![bytes])
                    .await
                    .map_err(|error| format!("face inference failed: {error:?}"))?
                    .into_iter()
                    .next()
                    .ok_or_else(|| "face route returned no result".to_owned())?;
                result.map_err(|error| format!("{}: {error}", path.display()))?;
            }
            throughput_per_second.insert("faces".to_owned(), rate(files.len(), started.elapsed()));
        }
    }
    Ok(ModelReport {
        model: entry.key.clone(),
        throughput_per_second,
        p95_text_latency_ms: percentile95(&mut text_latencies),
        rss_bytes: resident_set_bytes()?,
    })
}

fn rate(count: usize, elapsed: Duration) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX)) / elapsed.as_secs_f64().max(f64::EPSILON)
}

fn percentile95(samples: &mut [f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(f64::total_cmp);
    let index = (samples.len() * 95).div_ceil(100).saturating_sub(1);
    samples[index]
}

fn resident_set_bytes() -> Result<u64, String> {
    let status = std::fs::read_to_string("/proc/self/status").map_err(|error| error.to_string())?;
    let kib: u64 = status
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmRSS:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .ok_or_else(|| "VmRSS is missing from /proc/self/status".to_owned())?;
    Ok(kib * 1024)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::ModelReport;

    #[test]
    fn report_contains_every_configured_model() {
        let catalog = stube_ml_proto::catalog::Catalog::embedded().unwrap();
        let configured: Vec<_> = catalog
            .profile("default")
            .into_iter()
            .map(|entry| entry.key.clone())
            .collect();
        let first = configured
            .first()
            .expect("the default profile has at least one model");
        let sample = ModelReport {
            model: first.clone(),
            throughput_per_second: BTreeMap::from([("images".to_owned(), 4.0)]),
            p95_text_latency_ms: 2.5,
            rss_bytes: 1024,
        };

        let report = super::build_report(&configured, &[sample]);

        assert_eq!(
            report
                .models
                .iter()
                .map(|model| model.model.clone())
                .collect::<Vec<_>>(),
            configured
        );
        let first_report = report
            .models
            .first()
            .expect("the report includes the first configured model");
        assert_eq!(first_report.throughput_per_second["images"], 4.0);
        assert_eq!(first_report.p95_text_latency_ms, 2.5);
        assert_eq!(first_report.rss_bytes, 1024);
    }
}

fn build_report(configured: &[ModelKey], samples: &[ModelReport]) -> BenchmarkReport {
    let models = configured
        .iter()
        .map(|key| {
            samples
                .iter()
                .find(|sample| sample.model == *key)
                .cloned()
                .unwrap_or_else(|| ModelReport {
                    model: key.clone(),
                    throughput_per_second: BTreeMap::new(),
                    p95_text_latency_ms: 0.0,
                    rss_bytes: 0,
                })
        })
        .collect();
    BenchmarkReport { models }
}
