//! The timing child of the gate (task 2.7, step 6): one block of one scenario on one build,
//! run by the outer test against a plain container and written as one completion record.
//!
//! The child is inert unless the outer test sets [`TIMING_CHILD`] and a loopback
//! `STUBE_TEST_DATABASE_URL`, so a stray `--ignored` run never measures anything or writes a
//! record. The statistics are not computed here.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::fixture::{EmbedderState, LatencyNotes, Mode, run_block, seed};
use crate::parity::Fixture;
use crate::record::{
    BLOCK_ORDER, Build, Input, REQUIRED_INPUTS, TimingRecord, WARMUPS, toolchain_input,
    validate_inputs,
};
use crate::seed::{Corpus, EXACT_TOTAL, HNSW_TOTAL};
use crate::stats::{MEASURED_PER_BLOCK, QUERIES, Scenario};

/// Set by the outer test to the run's nonce; without it the child does nothing.
pub(crate) const TIMING_CHILD: &str = "STUBE_LATENCY_TIMING_CHILD";
/// The database the test support connects to (an admin URL on the plain container).
const DATABASE_URL: &str = "STUBE_TEST_DATABASE_URL";
/// A bound input `<key>` arrives as `STUBE_LATENCY_BIND_<KEY>`.
const BIND_PREFIX: &str = "STUBE_LATENCY_BIND_";

/// What one timing child has been told to measure.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) nonce: String,
    pub(crate) build: Build,
    pub(crate) scenario: Scenario,
    pub(crate) sequence: usize,
    pub(crate) revision: String,
    pub(crate) tree: String,
    pub(crate) record_dir: PathBuf,
    pub(crate) inputs: BTreeMap<String, Input>,
}

/// Whether the database URL names this machine; the URL itself is never echoed.
fn is_loopback(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = match host_port.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => host_port.split(':').next().unwrap_or_default(),
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// The bound inputs from `STUBE_LATENCY_BIND_*`. A variable that is set but empty is the
/// deliberately empty setting; the toolchain goes through [`toolchain_input`] so only a full
/// `rustc -vV` output is recorded. Missing and malformed inputs are errors here, before any
/// measuring, as well as in the gate.
fn bound_inputs(get: &dyn Fn(&str) -> Option<String>) -> Result<BTreeMap<String, Input>, String> {
    let mut inputs = BTreeMap::new();
    for (key, _) in REQUIRED_INPUTS {
        let name = format!("{BIND_PREFIX}{}", key.to_uppercase());
        let Some(raw) = get(&name) else { continue };
        let input = if key == "toolchain" {
            toolchain_input(&raw).map_err(|error| error.to_string())?
        } else if raw.is_empty() {
            Input::Empty
        } else {
            Input::Value(raw)
        };
        inputs.insert(key.to_owned(), input);
    }
    validate_inputs(&inputs).map_err(|error| error.to_string())?;
    Ok(inputs)
}

/// Reads the child's instructions. `Ok(None)` is the inert case; once the guard variable is
/// set, anything missing or inconsistent is an error.
pub(crate) fn configure(get: &dyn Fn(&str) -> Option<String>) -> Result<Option<Run>, String> {
    let Some(nonce) = get(TIMING_CHILD) else {
        return Ok(None);
    };
    if nonce.trim().is_empty() {
        return Err(format!("{TIMING_CHILD} is blank"));
    }
    if !get(DATABASE_URL).is_some_and(|url| is_loopback(&url)) {
        return Err(format!("{DATABASE_URL} is missing or not loopback"));
    }
    let need = |name: &str| get(name).ok_or_else(|| format!("{name} is not set"));
    let build = match need("STUBE_LATENCY_BUILD")?.as_str() {
        "baseline" => Build::Baseline,
        "candidate" => Build::Candidate,
        other => return Err(format!("unknown build {other}")),
    };
    let scenario_name = need("STUBE_LATENCY_SCENARIO")?;
    let scenario = Scenario::ALL
        .into_iter()
        .find(|scenario| scenario.name() == scenario_name)
        .ok_or_else(|| format!("unknown scenario {scenario_name}"))?;
    let sequence: usize = need("STUBE_LATENCY_SEQUENCE")?
        .parse()
        .map_err(|_| "sequence is not a number".to_owned())?;
    if BLOCK_ORDER.get(sequence) != Some(&build) {
        return Err(format!("block {sequence} is not a {build:?} block"));
    }
    Ok(Some(Run {
        nonce,
        build,
        scenario,
        sequence,
        revision: need("STUBE_LATENCY_REVISION")?,
        tree: need("STUBE_LATENCY_TREE")?,
        record_dir: PathBuf::from(need("STUBE_LATENCY_RECORD_DIR")?),
        inputs: bound_inputs(get)?,
    }))
}

/// Writes `record` as `<scenario>-<sequence>.json` in `dir`, atomically and never over an
/// existing record: the content is written and synced to a private file, then hard-linked
/// into place, which fails if the name is taken.
pub(crate) fn write_record(dir: &Path, record: &TimingRecord) -> Result<PathBuf, String> {
    let name = format!("{}-{}.json", record.scenario, record.sequence);
    let target = dir.join(&name);
    let private = dir.join(format!(".{name}.{}.tmp", record.nonce));
    let bytes = serde_json::to_vec_pretty(record).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&private)
        .map_err(|error| format!("cannot create the private record: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("cannot write the record: {error}"))?;
    let linked = fs::hard_link(&private, &target);
    let _ = fs::remove_file(&private);
    linked.map_err(|error| format!("{} was not written: {error}", target.display()))?;
    Ok(target)
}

/// Seeds the scenario's corpus on a fresh server, measures one block and writes the record.
pub(crate) async fn run(run: &Run) -> Result<PathBuf, String> {
    let total = if run.scenario == Scenario::HybridHnsw {
        HNSW_TOTAL
    } else {
        EXACT_TOTAL
    };
    let mode = if run.scenario == Scenario::Lexical {
        Mode::Lexical
    } else {
        Mode::Hybrid
    };
    let corpus = Corpus::new(total);
    let state = EmbedderState::new(&corpus, false);
    let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
    let token = f.token("user", "core:read notes:read", "/api", f.home);
    seed(&f, &corpus).await?;
    let samples_us = run_block(&f, &token, mode, WARMUPS, MEASURED_PER_BLOCK)?;
    f.stop().await;
    let record = TimingRecord {
        nonce: run.nonce.clone(),
        build: run.build,
        revision: run.revision.clone(),
        tree: run.tree.clone(),
        scenario: run.scenario.name().to_owned(),
        sequence: run.sequence,
        warmups: WARMUPS,
        queries: (0..QUERIES).map(Corpus::term).collect(),
        samples_us,
        inputs: run.inputs.clone(),
    };
    write_record(&run.record_dir, &record)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";
    const HASH: &str = "cccccccccccccccccccccccccccccccccccccccc";

    fn environment(overrides: &[(&str, Option<&str>)]) -> BTreeMap<String, String> {
        let digest = format!("sha256:{}", "d".repeat(64));
        let mut vars: BTreeMap<String, String> = [
            (TIMING_CHILD, "n1"),
            (
                DATABASE_URL,
                "postgres://user:secret@127.0.0.1:5555/postgres",
            ),
            ("STUBE_LATENCY_BUILD", "candidate"),
            ("STUBE_LATENCY_SCENARIO", "hybrid-exact"),
            ("STUBE_LATENCY_SEQUENCE", "1"),
            ("STUBE_LATENCY_REVISION", HASH),
            ("STUBE_LATENCY_TREE", HASH),
            ("STUBE_LATENCY_RECORD_DIR", "/tmp/records"),
            ("STUBE_LATENCY_BIND_IMAGE_TAG", "pgvector/pgvector:test"),
            ("STUBE_LATENCY_BIND_IMAGE_DIGEST", digest.as_str()),
            ("STUBE_LATENCY_BIND_SUPPORT_HASH", HASH),
            ("STUBE_LATENCY_BIND_HARNESS_BLOB", HASH),
            ("STUBE_LATENCY_BIND_CARGO_COMMAND", "cargo test --release"),
            ("STUBE_LATENCY_BIND_PROFILE", "release"),
            ("STUBE_LATENCY_BIND_FEATURES", "default"),
            ("STUBE_LATENCY_BIND_SEED", "0"),
            ("STUBE_LATENCY_BIND_TOOLCHAIN", TOOLCHAIN),
            ("STUBE_LATENCY_BIND_RUSTFLAGS", ""),
            ("STUBE_LATENCY_BIND_STUBE_ENV", ""),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        for (key, value) in overrides {
            match value {
                Some(value) => vars.insert((*key).to_owned(), (*value).to_owned()),
                None => vars.remove(*key),
            };
        }
        vars
    }

    fn configured(overrides: &[(&str, Option<&str>)]) -> Result<Option<Run>, String> {
        let vars = environment(overrides);
        configure(&|name| vars.get(name).cloned())
    }

    #[test]
    fn the_child_is_inert_without_its_guard() {
        assert_eq!(configured(&[(TIMING_CHILD, None)]), Ok(None));
    }

    #[test]
    fn a_guarded_child_reads_its_block_and_every_bound_input() {
        let run = configured(&[]).unwrap().unwrap();

        assert_eq!(run.scenario, Scenario::HybridExact);
        assert_eq!((run.build, run.sequence), (Build::Candidate, 1));
        assert_eq!(run.inputs["rustflags"], Input::Empty);
        assert_eq!(run.inputs["toolchain"], Input::Value(TOOLCHAIN.to_owned()));
        assert_eq!(run.inputs.len(), REQUIRED_INPUTS.len());
    }

    #[test]
    fn a_guarded_child_refuses_anything_off() {
        let bad = |overrides: &[(&str, Option<&str>)]| configured(overrides).unwrap_err();

        assert!(bad(&[(TIMING_CHILD, Some(" "))]).contains("blank"));
        assert!(
            bad(&[(DATABASE_URL, Some("postgres://u:p@db.example.com:5432/x"))])
                .contains("loopback")
        );
        assert!(bad(&[(DATABASE_URL, None)]).contains("loopback"));
        assert!(bad(&[("STUBE_LATENCY_SCENARIO", Some("nope"))]).contains("unknown scenario"));
        assert!(bad(&[("STUBE_LATENCY_BUILD", Some("baseline"))]).contains("not a Baseline block"));
        assert!(bad(&[("STUBE_LATENCY_SEQUENCE", Some("9"))]).contains("block 9"));
        assert!(bad(&[("STUBE_LATENCY_REVISION", None)]).contains("REVISION"));
        let missing = bad(&[("STUBE_LATENCY_BIND_SEED", None)]);
        assert!(missing.contains("missing input seed"), "{missing}");
        let channel = bad(&[("STUBE_LATENCY_BIND_TOOLCHAIN", Some("stable"))]);
        assert!(channel.contains("rustc -vV"), "{channel}");
    }

    #[test]
    fn errors_never_echo_the_database_url() {
        let error = configured(&[(DATABASE_URL, Some("postgres://u:hunter2@db.example.com/x"))])
            .unwrap_err();

        assert!(
            !error.contains("hunter2") && !error.contains("db.example.com"),
            "{error}"
        );
    }

    #[test]
    fn loopback_hosts_are_recognized_by_host_only() {
        assert!(is_loopback("postgres://u:p@127.0.0.1:5432/db"));
        assert!(is_loopback("postgresql://localhost/db"));
        assert!(is_loopback("postgres://u:p@[::1]:5432/db"));
        assert!(!is_loopback("postgres://u:p@10.0.0.1:5432/db"));
        assert!(!is_loopback("postgres://127.0.0.1@evil.example.com/db"));
        assert!(!is_loopback("not a url"));
    }

    fn record() -> TimingRecord {
        TimingRecord {
            nonce: "n1".to_owned(),
            build: Build::Candidate,
            revision: HASH.to_owned(),
            tree: HASH.to_owned(),
            scenario: "lexical".to_owned(),
            sequence: 1,
            warmups: WARMUPS,
            queries: Vec::new(),
            samples_us: Vec::new(),
            inputs: BTreeMap::new(),
        }
    }

    #[test]
    fn a_record_is_written_once_and_never_over_another() {
        let dir = tempfile::tempdir().unwrap();
        let written = write_record(dir.path(), &record()).unwrap();
        let first = fs::read(&written).unwrap();
        let mut again = record();
        again.nonce = "n2".to_owned();

        let error = write_record(dir.path(), &again).unwrap_err();

        assert!(error.contains("was not written"), "{error}");
        assert_eq!(
            fs::read(&written).unwrap(),
            first,
            "the first record is intact"
        );
        let back: TimingRecord = serde_json::from_slice(&first).unwrap();
        assert_eq!(back, record());
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["lexical-1.json"], "no private file is left behind");
    }
}
