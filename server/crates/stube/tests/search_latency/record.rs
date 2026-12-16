//! Timing records and what the gate computes from them (task 2.7, step 6).
//!
//! A timing child writes one [`TimingRecord`]; statistics are computed only here, from the
//! accepted records, never by the child.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::preflight::{ServerFacts, check_server};
use crate::seed::Corpus;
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

/// One bound input of the common content manifest (task 2.7, step 3 (i) to (iii)).
///
/// An intentionally empty setting, such as `RUSTFLAGS=""`, is `Empty`; a missing key is an
/// error and a `Value` must not be blank.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub(crate) enum Input {
    /// A recorded value.
    Value(String),
    /// A setting that is deliberately empty.
    Empty,
}

/// The inputs every record must carry, with whether `Empty` is a legitimate value: the
/// content manifest shared by both builds.
pub(crate) const REQUIRED_INPUTS: [(&str, bool); 11] = [
    ("image_tag", false),
    ("image_digest", false),
    ("support_hash", false),
    ("harness_blob", false),
    ("cargo_command", false),
    ("profile", false),
    ("features", false),
    ("seed", false),
    ("toolchain", false),
    ("rustflags", true),
    ("stube_env", true),
];

/// Hash inputs that must be a 40-digit git blob or manifest hash.
const HASH_INPUTS: [&str; 2] = ["support_hash", "harness_blob"];

fn is_git_hash(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `value` is the full output of `rustc -vV`: the `rustc` banner and the release,
/// commit hash, commit date, host and LLVM version, each well formed. A channel name such as
/// `stable` pins nothing, so it is not an identity.
fn is_rustc_identity(value: &str) -> bool {
    let mut lines = value.lines();
    if !lines
        .next()
        .is_some_and(|banner| banner.starts_with("rustc "))
    {
        return false;
    }
    let field = |name: &str| {
        value
            .lines()
            .filter_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            .collect::<Vec<_>>()
    };
    let one = |name: &str, ok: fn(&str) -> bool| matches!(field(name)[..], [v] if ok(v));
    let dotted = |v: &str, parts: usize| {
        let core = v.split('-').next().unwrap_or_default();
        let numbers: Vec<&str> = core.split('.').collect();
        numbers.len() == parts
            && numbers
                .iter()
                .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    one("commit-hash", is_git_hash)
        && one("commit-date", |v| {
            v.len() == 10
                && v.bytes().enumerate().all(|(i, b)| {
                    if i == 4 || i == 7 {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
        })
        && one("host", |v| !v.is_empty() && !v.contains(' '))
        && matches!(field("release")[..], [v] if dotted(v, 3))
        && matches!(field("LLVM version")[..], [v] if dotted(v, 3) || dotted(v, 2))
}

/// The input a producer records for the toolchain: the full `rustc -vV` output of the
/// compiler that built the test binary, line endings normalized and the trailing newline
/// dropped. Anything that is not that output is refused, never recorded as a guess.
pub(crate) fn toolchain_input(rustc_vv: &str) -> Result<Input, RecordError> {
    let text = rustc_vv.replace("\r\n", "\n").trim_end().to_owned();
    if is_rustc_identity(&text) {
        Ok(Input::Value(text))
    } else {
        Err(RecordError::Inputs(TOOLCHAIN_REJECTED.to_owned()))
    }
}

const TOOLCHAIN_REJECTED: &str = "input toolchain is not the full `rustc -vV` output";

/// Checks that every mandatory input is present and well formed: a missing, empty, blank or
/// malformed input is rejected here, and a difference between builds in `check_record`.
pub(crate) fn validate_inputs(inputs: &BTreeMap<String, Input>) -> Result<(), RecordError> {
    for (key, may_be_empty) in REQUIRED_INPUTS {
        match inputs.get(key) {
            None => return Err(RecordError::Inputs(format!("missing input {key}"))),
            Some(Input::Empty) if !may_be_empty => {
                return Err(RecordError::Inputs(format!("input {key} is empty")));
            }
            Some(Input::Value(value)) if value.trim().is_empty() => {
                return Err(RecordError::Inputs(format!("input {key} is blank")));
            }
            Some(Input::Value(value)) => {
                if HASH_INPUTS.contains(&key) && !is_git_hash(value) {
                    return Err(RecordError::Inputs(format!(
                        "input {key} is not a git hash"
                    )));
                }
                if key == "toolchain" && !is_rustc_identity(value) {
                    return Err(RecordError::Inputs(TOOLCHAIN_REJECTED.to_owned()));
                }
                if key == "image_digest" && !value.starts_with("sha256:") {
                    return Err(RecordError::Inputs(
                        "image_digest is not a sha256 digest".to_owned(),
                    ));
                }
            }
            Some(Input::Empty) => {}
        }
    }
    Ok(())
}

/// The completion record of one timing child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TimingRecord {
    /// The timing run's nonce: nonblank and distinct in every record of a gate.
    pub(crate) nonce: String,
    /// The build measured.
    pub(crate) build: Build,
    /// This build's commit, a 40-digit hash: the same in each of its records.
    pub(crate) revision: String,
    /// This build's tree object, a 40-digit hash: the same in each of its records.
    pub(crate) tree: String,
    /// The scenario's [`Scenario::name`].
    pub(crate) scenario: String,
    /// Position in [`BLOCK_ORDER`].
    pub(crate) sequence: usize,
    /// Warm-ups discarded before the samples.
    pub(crate) warmups: usize,
    /// The query text of each query ordinal: exactly `Corpus::term(0)` to `term(19)`.
    pub(crate) queries: Vec<String>,
    /// Measured microseconds, `[query][sample]`.
    pub(crate) samples_us: Vec<Vec<u64>>,
    /// The common content manifest, identical on both builds. Revision and tree are each
    /// build's own and live in the fields above, never here.
    pub(crate) inputs: BTreeMap<String, Input>,
    /// What the child observed of its server before measuring: the nonce database listed, no
    /// `auto_explain` preloaded or loaded, and `stube.latency_proof` SQL NULL.
    pub(crate) server: ServerFacts,
}

/// Why a set of records is not a recorded gate. Any of these means "not recorded".
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RecordError {
    /// A block is missing, repeated, or ran in the wrong order or on the wrong build.
    Blocks(String),
    /// A bound input is missing, empty or malformed, or the records of one gate disagree on it.
    Inputs(String),
    /// A record's warm-ups or shape differ from the procedure.
    Shape(String),
    /// The records do not measure exactly the fixed query terms.
    Queries(String),
    /// A nonce is blank or repeated.
    Nonce(String),
    /// A build's revision or tree identity is malformed or inconsistent.
    Identity(String),
    /// A scenario named by a record is not one of the three.
    UnknownScenario(String),
    /// A record observed a server that is not a plain timing server.
    Server(String),
    /// The statistics cannot be computed.
    Gate(GateError),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blocks(why) => write!(f, "blocks: {why}"),
            Self::Inputs(why) => write!(f, "bound inputs missing, malformed or differing: {why}"),
            Self::Shape(why) => write!(f, "record shape: {why}"),
            Self::Queries(why) => write!(f, "query identity: {why}"),
            Self::Nonce(why) => write!(f, "nonce: {why}"),
            Self::Identity(why) => write!(f, "build identity: {why}"),
            Self::UnknownScenario(name) => write!(f, "unknown scenario {name}"),
            Self::Server(why) => write!(f, "observed server: {why}"),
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

/// Checks one record against the gate: identity, content manifest, queries and shape.
fn check_record(
    record: &TimingRecord,
    records: &[TimingRecord],
    terms: &[String],
) -> Result<(), RecordError> {
    let first = &records[0];
    let at = format!("{} block {}", record.scenario, record.sequence);
    if !is_git_hash(&record.revision) || !is_git_hash(&record.tree) {
        return Err(RecordError::Identity(format!(
            "{at} has a malformed revision or tree"
        )));
    }
    let own = records
        .iter()
        .find(|other| other.build == record.build)
        .unwrap_or(first);
    if (&record.revision, &record.tree) != (&own.revision, &own.tree) {
        return Err(RecordError::Identity(format!(
            "{at} names another {:?} revision or tree",
            record.build
        )));
    }
    if record.inputs != first.inputs {
        return Err(RecordError::Inputs(format!(
            "{at} differs from {} block {}",
            first.scenario, first.sequence
        )));
    }
    check_server(&record.server).map_err(|why| RecordError::Server(format!("{at}: {why}")))?;
    if record.queries != terms {
        return Err(RecordError::Queries(format!(
            "{at} does not measure exactly term00 to term19 in order"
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
            "{at}: expected {WARMUPS} warm-ups and {QUERIES}x{MEASURED_PER_BLOCK} samples"
        )));
    }
    Ok(())
}

/// Accepts the records of a full gate: every scenario ran all four blocks in order, with the
/// procedure's warm-ups and sample counts, the fixed queries, fresh nonces, a stable identity
/// per build and a complete, identical content manifest.
pub(crate) fn validate(records: &[TimingRecord]) -> Result<(), RecordError> {
    let Some(first) = records.first() else {
        return Err(RecordError::Blocks("no records".to_owned()));
    };
    validate_inputs(&first.inputs)?;
    let terms: Vec<String> = (0..QUERIES).map(Corpus::term).collect();
    let mut nonces = std::collections::BTreeSet::new();
    for record in records {
        scenario_named(&record.scenario)?;
        if record.sequence >= BLOCK_ORDER.len() {
            return Err(RecordError::Blocks(format!(
                "{} has a record with sequence {}",
                record.scenario, record.sequence
            )));
        }
        if record.nonce.trim().is_empty() || !nonces.insert(record.nonce.as_str()) {
            return Err(RecordError::Nonce(format!(
                "{} block {} has a blank or reused nonce",
                record.scenario, record.sequence
            )));
        }
        check_record(record, records, &terms)?;
    }
    let revision = |build| {
        records
            .iter()
            .find(|r| r.build == build)
            .map(|r| &r.revision)
    };
    if revision(Build::Baseline) == revision(Build::Candidate) {
        return Err(RecordError::Identity(
            "baseline and candidate are the same revision".to_owned(),
        ));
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
pub(crate) fn result_json(verdict: &GateVerdict, inputs: &BTreeMap<String, Input>) -> Value {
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

    const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";

    fn inputs() -> BTreeMap<String, Input> {
        let value = |text: &str| Input::Value(text.to_owned());
        BTreeMap::from([
            ("image_tag".to_owned(), value("pgvector/pgvector:test")),
            (
                "image_digest".to_owned(),
                value(&format!("sha256:{}", "d".repeat(64))),
            ),
            ("support_hash".to_owned(), value(HASH_C)),
            ("harness_blob".to_owned(), value(HASH_C)),
            (
                "cargo_command".to_owned(),
                value("cargo test --release -p stube --test search_latency"),
            ),
            ("profile".to_owned(), value("release")),
            ("features".to_owned(), value("default")),
            ("seed".to_owned(), value("0")),
            ("toolchain".to_owned(), value(TOOLCHAIN)),
            ("rustflags".to_owned(), Input::Empty),
            ("stube_env".to_owned(), Input::Empty),
        ])
    }

    /// Four blocks per scenario; `micros(build)` fills every sample.
    fn plain_server() -> ServerFacts {
        ServerFacts {
            nonce_database_listed: true,
            shared_preload_libraries: String::new(),
            session_preload_libraries: String::new(),
            auto_explain_setting: None,
            proof_setting: None,
        }
    }

    fn full_set(micros: impl Fn(Build) -> u64) -> Vec<TimingRecord> {
        Scenario::ALL
            .into_iter()
            .flat_map(|scenario| {
                BLOCK_ORDER
                    .into_iter()
                    .enumerate()
                    .map(move |(sequence, build)| (scenario, sequence, build))
            })
            .enumerate()
            .map(|(ordinal, (scenario, sequence, build))| TimingRecord {
                nonce: format!("nonce-{ordinal}"),
                build,
                revision: if build == Build::Baseline {
                    HASH_A
                } else {
                    HASH_B
                }
                .to_owned(),
                tree: if build == Build::Baseline {
                    HASH_A
                } else {
                    HASH_B
                }
                .to_owned(),
                scenario: scenario.name().to_owned(),
                sequence,
                warmups: WARMUPS,
                queries: (0..QUERIES).map(Corpus::term).collect(),
                samples_us: vec![vec![micros(build); MEASURED_PER_BLOCK]; QUERIES],
                inputs: inputs(),
                server: plain_server(),
            })
            .collect()
    }

    #[test]
    fn a_record_that_observed_anything_but_a_plain_timing_server_is_not_recorded() {
        type Change = (&'static str, fn(&mut ServerFacts));
        let changes: [Change; 5] = [
            ("nonce database", |f| {
                f.nonce_database_listed = false;
            }),
            ("shared preload", |f| {
                f.shared_preload_libraries = "pg_stat_statements,auto_explain".to_owned();
            }),
            ("session preload", |f| {
                f.session_preload_libraries = "auto_explain".to_owned();
            }),
            ("loaded auto_explain", |f| {
                f.auto_explain_setting = Some("0".to_owned());
            }),
            ("proof setting", |f| {
                f.proof_setting = Some(String::new());
            }),
        ];
        assert!(validate(&full_set(|_| 100_000)).is_ok());
        for (name, change) in changes {
            for index in [0, 5, 11] {
                let mut records = full_set(|_| 100_000);
                change(&mut records[index].server);

                let error = validate(&records).unwrap_err();

                assert!(
                    matches!(error, RecordError::Server(_)),
                    "{name} in record {index}: {error}"
                );
                assert!(gate(&records).is_err(), "{name} in record {index}");
            }
        }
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
        records[1].revision = HASH_A.to_owned();
        records[1].tree = HASH_A.to_owned();

        let Err(RecordError::Blocks(why)) = gate(&records) else {
            panic!("accepted")
        };
        assert!(why.contains("expected Candidate"), "{why}");
    }

    #[test]
    fn inputs_that_differ_between_builds_are_not_recorded() {
        let mut records = full_set(|_| 1_000);
        records[2].inputs.insert(
            "image_digest".to_owned(),
            Input::Value("sha256:other".to_owned()),
        );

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
        // Record 5 is hybrid-exact block 1; making it block 0 duplicates slot 0.
        records[5].sequence = 0;

        assert_eq!(
            gate(&records),
            Err(RecordError::Blocks(
                "hybrid-exact block 0 has 2 records".to_owned()
            ))
        );
    }

    #[test]
    fn a_thirteenth_record_with_sequence_four_is_not_recorded() {
        let mut records = full_set(|_| 1_000);
        let mut extra = records[0].clone();
        extra.sequence = 4;
        extra.nonce = "nonce-extra".to_owned();
        records.push(extra);

        assert_eq!(
            gate(&records),
            Err(RecordError::Blocks(
                "lexical has a record with sequence 4".to_owned()
            ))
        );
    }

    #[test]
    fn every_mandatory_input_must_be_present_and_well_formed() {
        for (key, _) in REQUIRED_INPUTS {
            let mut records = full_set(|_| 1_000);
            for record in &mut records {
                record.inputs.remove(key);
            }
            assert_eq!(
                gate(&records),
                Err(RecordError::Inputs(format!("missing input {key}"))),
                "{key}"
            );
        }
        let broken = |key: &str, input: Input| {
            let mut records = full_set(|_| 1_000);
            for record in &mut records {
                record.inputs.insert(key.to_owned(), input.clone());
            }
            gate(&records)
        };
        assert_eq!(
            broken("image_tag", Input::Value("  ".to_owned())),
            Err(RecordError::Inputs("input image_tag is blank".to_owned()))
        );
        assert_eq!(
            broken("seed", Input::Empty),
            Err(RecordError::Inputs("input seed is empty".to_owned()))
        );
        assert!(matches!(
            broken("support_hash", Input::Value("not-a-hash".to_owned())),
            Err(RecordError::Inputs(_))
        ));
        assert!(
            broken("rustflags", Input::Empty).is_ok(),
            "an explicit empty setting is recorded"
        );
    }

    fn with_toolchain(input: Option<&Input>) -> Result<(), RecordError> {
        let mut records = full_set(|_| 1_000);
        for record in &mut records {
            match input {
                Some(input) => record.inputs.insert("toolchain".to_owned(), input.clone()),
                None => record.inputs.remove("toolchain"),
            };
        }
        gate(&records).map(|_| ())
    }

    #[test]
    fn a_record_without_the_toolchain_is_rejected_and_the_message_says_so() {
        let error = with_toolchain(None).unwrap_err();

        assert_eq!(
            error,
            RecordError::Inputs("missing input toolchain".to_owned())
        );
        assert_eq!(
            error.to_string(),
            "bound inputs missing, malformed or differing: missing input toolchain"
        );
        assert_eq!(
            with_toolchain(Some(&Input::Empty)),
            Err(RecordError::Inputs("input toolchain is empty".to_owned()))
        );
    }

    #[test]
    fn a_channel_or_partial_toolchain_is_not_an_identity() {
        let reject = |text: &str| {
            assert_eq!(
                with_toolchain(Some(&Input::Value(text.to_owned()))),
                Err(RecordError::Inputs(
                    "input toolchain is not the full `rustc -vV` output".to_owned()
                )),
                "{text:?}"
            );
        };
        reject("stable");
        reject("1.95.0");
        reject("rustc 1.95.0");
        for field in [
            "commit-hash",
            "commit-date",
            "host",
            "release",
            "LLVM version",
        ] {
            let without: Vec<&str> = TOOLCHAIN
                .lines()
                .filter(|line| !line.starts_with(field))
                .collect();
            reject(&without.join("\n"));
        }
        reject(&TOOLCHAIN.replace("commit-hash: aaaa", "commit-hash: zzzz"));
        reject(&TOOLCHAIN.replace("commit-date: 2026-04-14", "commit-date: April"));
        reject(&TOOLCHAIN.replace("release: 1.95.0", "release: stable"));
        reject(&TOOLCHAIN.replace("LLVM version: 21.1.1", "LLVM version: new"));
        reject(&TOOLCHAIN.replace("rustc 1.95.0", "cargo 1.95.0"));
    }

    #[test]
    fn the_full_rustc_output_is_the_recorded_toolchain() {
        assert_eq!(
            with_toolchain(Some(&Input::Value(TOOLCHAIN.to_owned()))),
            Ok(())
        );
    }

    #[test]
    fn the_producer_records_the_full_output_and_refuses_anything_else() {
        let crlf = format!("{}\r\n", TOOLCHAIN.replace('\n', "\r\n"));

        assert_eq!(
            toolchain_input(&format!("{TOOLCHAIN}\n")),
            Ok(Input::Value(TOOLCHAIN.to_owned()))
        );
        assert_eq!(
            toolchain_input(&crlf),
            Ok(Input::Value(TOOLCHAIN.to_owned()))
        );
        assert_eq!(
            toolchain_input("stable"),
            Err(RecordError::Inputs(TOOLCHAIN_REJECTED.to_owned()))
        );
    }

    #[test]
    fn builds_on_different_toolchains_are_not_recorded() {
        let mut records = full_set(|_| 1_000);
        for record in records.iter_mut().filter(|r| r.build == Build::Candidate) {
            record.inputs.insert(
                "toolchain".to_owned(),
                Input::Value(TOOLCHAIN.replace("1.95.0", "1.96.0")),
            );
        }

        assert!(matches!(gate(&records), Err(RecordError::Inputs(_))));
    }

    #[test]
    fn nonces_must_be_nonblank_and_distinct_across_all_records() {
        let mut reused = full_set(|_| 1_000);
        reused[7].nonce = reused[0].nonce.clone();
        let mut blank = full_set(|_| 1_000);
        blank[3].nonce = " ".to_owned();

        assert!(matches!(gate(&reused), Err(RecordError::Nonce(_))));
        assert!(matches!(gate(&blank), Err(RecordError::Nonce(_))));
    }

    #[test]
    fn each_build_keeps_one_identity_and_the_builds_differ() {
        let mut drifting = full_set(|_| 1_000);
        drifting[2].revision = HASH_C.to_owned();
        let mut same = full_set(|_| 1_000);
        for record in &mut same {
            record.revision = HASH_A.to_owned();
        }

        assert!(matches!(gate(&drifting), Err(RecordError::Identity(_))));
        assert!(matches!(gate(&same), Err(RecordError::Identity(_))));
    }

    #[test]
    fn the_queries_must_be_exactly_the_twenty_fixed_terms_in_order() {
        let mutate = |change: &dyn Fn(&mut Vec<String>)| {
            let mut records = full_set(|_| 1_000);
            for record in &mut records {
                change(&mut record.queries);
            }
            gate(&records)
        };

        assert!(
            matches!(
                mutate(&|q| q.iter_mut().for_each(String::clear)),
                Err(RecordError::Queries(_))
            ),
            "uniformly empty"
        );
        assert!(
            matches!(
                mutate(&|q| q[1] = q[0].clone()),
                Err(RecordError::Queries(_))
            ),
            "duplicate"
        );
        assert!(
            matches!(mutate(&|q| q.swap(3, 4)), Err(RecordError::Queries(_))),
            "reordered"
        );
        assert!(
            matches!(
                mutate(&|q| q[19] = "term20".to_owned()),
                Err(RecordError::Queries(_))
            ),
            "wrong term"
        );
        assert!(
            matches!(
                mutate(&|q| {
                    q.pop();
                }),
                Err(RecordError::Queries(_))
            ),
            "nineteen"
        );
    }

    #[test]
    fn identical_blocks_for_both_builds_pass_with_every_scenario_complete() {
        let verdict = gate(&full_set(|_| 1_000)).unwrap();

        assert_eq!(verdict.scenarios.len(), 3);
        assert!(verdict.passed());
    }
}
