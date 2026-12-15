//! Timing records and what the gate computes from them (task 2.7, step 6).
//!
//! A timing child writes one [`TimingRecord`]; statistics are computed only here, from the
//! accepted records, never by the child.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::stats::{
    self, BuildSamples, GateError, GateVerdict, MEASURED_PER_BLOCK, QUERIES, Scenario,
};

/// Warm-up requests per query and block, discarded.
pub(crate) const WARMUPS: usize = 10;

/// Which tree a block measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Build {
    /// `main`'s head plus the identical harness.
    Baseline,
    /// The merged tree of the group-2 head.
    Candidate,
}

/// The block order: baseline, candidate, candidate, baseline, so both see the same drift.
pub(crate) const BLOCK_ORDER: [Build; 4] = [
    Build::Baseline,
    Build::Candidate,
    Build::Candidate,
    Build::Baseline,
];

/// The completion record of one timing child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TimingRecord {
    /// The timing run's nonce.
    pub(crate) nonce: String,
    /// The build measured.
    pub(crate) build: Build,
    /// The scenario's [`Scenario::name`].
    pub(crate) scenario: String,
    /// Position in [`BLOCK_ORDER`].
    pub(crate) sequence: usize,
    /// Warm-ups discarded before the samples.
    pub(crate) warmups: usize,
    /// The query text of each query ordinal, identical in every record of a gate.
    pub(crate) queries: Vec<String>,
    /// Measured microseconds, `[query][sample]`.
    pub(crate) samples_us: Vec<Vec<u64>>,
    /// The bound inputs (merged-tree hashes, cargo command, features, image tag and digest),
    /// which must be identical on both builds.
    pub(crate) inputs: BTreeMap<String, String>,
}

/// Why a set of records is not a recorded gate. Any of these means "not recorded".
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RecordError {
    /// A block is missing, repeated, or ran in the wrong order or on the wrong build.
    Blocks(String),
    /// Records of one gate disagree on the bound inputs.
    Inputs(String),
    /// A record's warm-ups or shape differ from the procedure.
    Shape(String),
    /// The records do not measure the same queries.
    Queries(String),
    /// A scenario named by a record is not one of the three.
    UnknownScenario(String),
    /// The statistics cannot be computed.
    Gate(GateError),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blocks(why) => write!(f, "blocks: {why}"),
            Self::Inputs(why) => write!(f, "bound inputs differ: {why}"),
            Self::Shape(why) => write!(f, "record shape: {why}"),
            Self::Queries(why) => write!(f, "query identity: {why}"),
            Self::UnknownScenario(name) => write!(f, "unknown scenario {name}"),
            Self::Gate(error) => write!(f, "{error}"),
        }
    }
}

impl From<GateError> for RecordError {
    fn from(error: GateError) -> Self {
        Self::Gate(error)
    }
}

fn scenario_named(name: &str) -> Result<Scenario, RecordError> {
    Scenario::ALL
        .into_iter()
        .find(|scenario| scenario.name() == name)
        .ok_or_else(|| RecordError::UnknownScenario(name.to_owned()))
}

/// Accepts the records of a full gate: every scenario ran all four blocks in order, with the
/// procedure's warm-ups and sample counts and identical bound inputs.
pub(crate) fn validate(records: &[TimingRecord]) -> Result<(), RecordError> {
    let Some(first) = records.first() else {
        return Err(RecordError::Blocks("no records".to_owned()));
    };
    for record in records {
        scenario_named(&record.scenario)?;
        if record.inputs != first.inputs {
            return Err(RecordError::Inputs(format!(
                "{} block {} differs from {} block {}",
                record.scenario, record.sequence, first.scenario, first.sequence
            )));
        }
        if record.queries != first.queries {
            return Err(RecordError::Queries(format!(
                "{} block {} measured different queries than {} block {}",
                record.scenario, record.sequence, first.scenario, first.sequence
            )));
        }
        let shaped = record.warmups == WARMUPS
            && record.samples_us.len() == QUERIES
            && record
                .samples_us
                .iter()
                .all(|s| s.len() == MEASURED_PER_BLOCK);
        if !shaped {
            return Err(RecordError::Shape(format!(
                "{} block {}: expected {WARMUPS} warm-ups and {QUERIES}x{MEASURED_PER_BLOCK} samples",
                record.scenario, record.sequence
            )));
        }
    }
    for scenario in Scenario::ALL {
        for (sequence, build) in BLOCK_ORDER.into_iter().enumerate() {
            let found = records
                .iter()
                .filter(|r| r.scenario == scenario.name() && r.sequence == sequence)
                .collect::<Vec<_>>();
            match found.as_slice() {
                [only] if only.build == build => {}
                [only] => {
                    return Err(RecordError::Blocks(format!(
                        "{} block {sequence} ran {:?}, expected {build:?}",
                        scenario.name(),
                        only.build
                    )));
                }
                other => {
                    return Err(RecordError::Blocks(format!(
                        "{} block {sequence} has {} records",
                        scenario.name(),
                        other.len()
                    )));
                }
            }
        }
    }
    if records.len() != Scenario::ALL.len() * BLOCK_ORDER.len() {
        return Err(RecordError::Blocks("unexpected extra records".to_owned()));
    }
    Ok(())
}

fn build_samples(
    records: &[TimingRecord],
    scenario: Scenario,
    build: Build,
) -> Result<BuildSamples, RecordError> {
    let mut blocks: Vec<&TimingRecord> = records
        .iter()
        .filter(|r| r.scenario == scenario.name() && r.build == build)
        .collect();
    blocks.sort_by_key(|record| record.sequence);
    let blocks = blocks
        .into_iter()
        .map(|record| record.samples_us.clone())
        .collect();
    Ok(BuildSamples::from_blocks(blocks)?)
}

/// The gate over validated records.
pub(crate) fn gate(records: &[TimingRecord]) -> Result<GateVerdict, RecordError> {
    validate(records)?;
    let mut verdicts = Vec::new();
    for scenario in Scenario::ALL {
        let baseline = build_samples(records, scenario, Build::Baseline)?;
        let candidate = build_samples(records, scenario, Build::Candidate)?;
        verdicts.push((scenario, stats::evaluate(&baseline, &candidate)?));
    }
    Ok(GateVerdict::new(&verdicts)?)
}

/// Every measured timing as CSV, labelled so any statistic can be recomputed.
pub(crate) fn raw_csv(records: &[TimingRecord]) -> String {
    let mut csv = String::from("build,scenario,query,block,sample,micros\n");
    for record in records {
        for (query, samples) in record.samples_us.iter().enumerate() {
            for (sample, micros) in samples.iter().enumerate() {
                let build = format!("{:?}", record.build).to_lowercase();
                let _ = writeln!(
                    csv,
                    "{build},{},{query},{},{sample},{micros}",
                    record.scenario, record.sequence
                );
            }
        }
    }
    csv
}

fn millis(micros: u64) -> String {
    format!("{}.{:03}", micros / 1000, micros % 1000)
}

/// The p95 table: per scenario `P` of both builds, `R`, and the worst per-query ratio.
pub(crate) fn markdown(verdict: &GateVerdict) -> String {
    let mut table = String::from(
        "| scenario | P baseline (ms) | P candidate (ms) | R (cap 1.25) | worst r(q) (cap 1.50) | query | verdict |\n\
         | --- | ---: | ---: | ---: | ---: | ---: | --- |\n",
    );
    for (scenario, v) in &verdict.scenarios {
        let (ratio, query) = v.worst_query().map_or((0.0, 0), |q| (q.ratio(), q.query));
        let _ = writeln!(
            table,
            "| {} | {} | {} | {:.3} | {ratio:.3} | {query} | {} |",
            scenario.name(),
            millis(v.pooled_baseline),
            millis(v.pooled_candidate),
            v.pooled_ratio(),
            if v.passed() { "pass" } else { "FAIL" }
        );
    }
    let _ = writeln!(
        table,
        "\nGate: **{}**",
        if verdict.passed() { "PASS" } else { "FAIL" }
    );
    table
}

/// The machine-readable result.
pub(crate) fn result_json(verdict: &GateVerdict, inputs: &BTreeMap<String, String>) -> Value {
    let scenarios: Vec<Value> = verdict
        .scenarios
        .iter()
        .map(|(scenario, v)| {
            json!({
                "scenario": scenario.name(),
                "passed": v.passed(),
                "pooled_baseline_us": v.pooled_baseline,
                "pooled_candidate_us": v.pooled_candidate,
                "pooled_ratio": v.pooled_ratio(),
                "pooled_ok": v.pooled_ok,
                "queries": v.queries.iter().map(|q| json!({
                    "query": q.query,
                    "baseline_us": q.baseline,
                    "candidate_us": q.candidate,
                    "ratio": q.ratio(),
                    "within_cap": q.within_cap,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({ "passed": verdict.passed(), "inputs": inputs, "scenarios": scenarios })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> BTreeMap<String, String> {
        BTreeMap::from([("image_tag".to_owned(), "pgvector/pgvector:test".to_owned())])
    }

    /// Four blocks per scenario; `micros(build)` fills every sample.
    fn full_set(micros: impl Fn(Build) -> u64) -> Vec<TimingRecord> {
        Scenario::ALL
            .into_iter()
            .flat_map(|scenario| {
                BLOCK_ORDER
                    .into_iter()
                    .enumerate()
                    .map(move |(sequence, build)| (scenario, sequence, build))
            })
            .map(|(scenario, sequence, build)| TimingRecord {
                nonce: format!("n{sequence}"),
                build,
                scenario: scenario.name().to_owned(),
                sequence,
                warmups: WARMUPS,
                queries: (0..QUERIES).map(|q| format!("term{q:02}")).collect(),
                samples_us: vec![vec![micros(build); MEASURED_PER_BLOCK]; QUERIES],
                inputs: inputs(),
            })
            .collect()
    }

    #[test]
    fn a_full_record_set_yields_a_verdict_and_a_report() {
        let records = full_set(|_| 100_000);

        let verdict = gate(&records).unwrap();

        assert!(verdict.passed());
        let table = markdown(&verdict);
        assert!(table.contains("| hybrid-hnsw | 100.000 | 100.000 | 1.000 | 1.000 | 0 | pass |"));
        assert!(table.contains("Gate: **PASS**"));
        let json = result_json(&verdict, &inputs());
        assert_eq!(json["passed"], true);
        assert_eq!(json["scenarios"].as_array().unwrap().len(), 3);
        assert_eq!(
            json["scenarios"][0]["queries"].as_array().unwrap().len(),
            QUERIES
        );
    }

    #[test]
    fn a_slow_candidate_fails_the_gate_and_the_table_says_so() {
        let records = full_set(|build| {
            if build == Build::Candidate {
                130_000
            } else {
                100_000
            }
        });

        let verdict = gate(&records).unwrap();

        assert!(!verdict.passed());
        assert!(markdown(&verdict).contains("| FAIL |"));
        assert!(markdown(&verdict).contains("Gate: **FAIL**"));
    }

    #[test]
    fn a_missing_block_is_not_recorded() {
        let mut records = full_set(|_| 1_000);
        records.remove(5);

        assert!(matches!(gate(&records), Err(RecordError::Blocks(_))));
        assert!(matches!(gate(&[]), Err(RecordError::Blocks(_))));
    }

    #[test]
    fn blocks_in_the_wrong_order_are_not_recorded() {
        let mut records = full_set(|_| 1_000);
        records[1].build = Build::Baseline;

        let Err(RecordError::Blocks(why)) = gate(&records) else {
            panic!("accepted")
        };
        assert!(why.contains("expected Candidate"), "{why}");
    }

    #[test]
    fn inputs_that_differ_between_builds_are_not_recorded() {
        let mut records = full_set(|_| 1_000);
        records[2]
            .inputs
            .insert("image_digest".to_owned(), "sha256:other".to_owned());

        assert!(matches!(gate(&records), Err(RecordError::Inputs(_))));
    }

    #[test]
    fn short_or_unwarmed_blocks_are_not_recorded() {
        let mut short = full_set(|_| 1_000);
        short[0].samples_us[4].pop();
        let mut unwarmed = full_set(|_| 1_000);
        unwarmed[0].warmups = 0;

        assert!(matches!(gate(&short), Err(RecordError::Shape(_))));
        assert!(matches!(gate(&unwarmed), Err(RecordError::Shape(_))));
    }

    #[test]
    fn the_raw_csv_holds_every_measured_sample() {
        let csv = raw_csv(&full_set(|_| 7));

        assert_eq!(
            csv.lines().count(),
            1 + 3 * 4 * QUERIES * MEASURED_PER_BLOCK
        );
        assert!(
            csv.starts_with("build,scenario,query,block,sample,micros\nbaseline,lexical,0,0,0,7\n")
        );
    }

    #[test]
    fn blocks_that_measured_different_queries_are_not_recorded() {
        let mut records = full_set(|_| 1_000);
        records[6].queries[11] = "term99".to_owned();

        assert!(matches!(gate(&records), Err(RecordError::Queries(_))));
    }

    #[test]
    fn a_scenario_measured_twice_in_one_block_slot_is_not_recorded() {
        let mut records = full_set(|_| 1_000);
        records[5].scenario = records[4].scenario.clone();
        records[5].sequence = records[4].sequence;

        let Err(RecordError::Blocks(why)) = gate(&records) else {
            panic!("accepted")
        };
        assert!(
            why.contains("has 2 records") || why.contains("has 0 records"),
            "{why}"
        );
    }

    #[test]
    fn identical_blocks_for_both_builds_pass_with_every_scenario_complete() {
        let verdict = gate(&full_set(|_| 1_000)).unwrap();

        assert_eq!(verdict.scenarios.len(), 3);
        assert!(verdict.passed());
    }
}
