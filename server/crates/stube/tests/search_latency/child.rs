//! The timing child of the gate (task 2.7, step 6): one block of one scenario on one build,
//! run by the outer test against a plain container and written as one completion record.
//!
//! The child requires [`TIMING_CHILD`], a loopback `STUBE_TEST_DATABASE_URL` and
//! [`TIMING_RECORD`]; run alone it fails with a clear message before it creates a fixture, a
//! database or a record, never passing silently. The statistics are not computed here.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::fixture::{EmbedderState, LatencyNotes, Mode, run_block, seed};
use crate::parity::Fixture;
use crate::preflight::{
    CONNECTION_ENVIRONMENT, Connection, ServerFacts, Verified, parse_connection, read_server_facts,
    verify_run_only, verify_timing_run,
};
use crate::record::{
    BLOCK_ORDER, Build, Input, REQUIRED_INPUTS, TimingRecord, WARMUPS, toolchain_input,
    validate_inputs,
};
use crate::seed::{Corpus, EXACT_TOTAL, HNSW_TOTAL};
use crate::stats::{MEASURED_PER_BLOCK, QUERIES, Scenario};

/// Set by the outer test to the run's nonce; without it the child fails before it does
/// anything, never passing silently.
pub(crate) const TIMING_CHILD: &str = "STUBE_LATENCY_TIMING_CHILD";
/// The database the test support connects to (an admin URL on the plain container).
pub(crate) const DATABASE_URL: &str = "STUBE_TEST_DATABASE_URL";
/// The fresh file the outer test chose for this child's record.
pub(crate) const TIMING_RECORD: &str = "STUBE_LATENCY_TIMING_RECORD";
/// Proof-run variables, which a timing child must never see.
const PROOF_VARIABLES: [&str; 2] = ["STUBE_LATENCY_PROOF_CHILD", "STUBE_LATENCY_PROOF_RECORD"];
/// A bound input `<key>` arrives as `STUBE_LATENCY_BIND_<KEY>`.
pub(crate) const BIND_PREFIX: &str = "STUBE_LATENCY_BIND_";

/// What one timing child has been told to measure.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) nonce: String,
    pub(crate) build: Build,
    pub(crate) scenario: Scenario,
    pub(crate) sequence: usize,
    pub(crate) revision: String,
    pub(crate) tree: String,
    /// The file the record is written to, once.
    pub(crate) record_path: PathBuf,
    pub(crate) inputs: BTreeMap<String, Input>,
    /// The non-secret parts of the database URL; the URL itself is never stored.
    pub(crate) connection: Connection,
}

/// The bound inputs from `STUBE_LATENCY_BIND_*`. A variable that is set but empty is the
/// deliberately empty setting; the toolchain goes through [`toolchain_input`] so only a full
/// `rustc -vV` output is recorded. Missing and malformed inputs are errors here, before any
/// measuring, as well as in the gate.
pub(crate) fn bound_inputs(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<BTreeMap<String, Input>, String> {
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

/// Reads the child's instructions and runs every check that needs no server. A missing
/// guard, or anything missing, inconsistent or failing a check, is an error, before any
/// fixture or record exists: run alone, the child fails with a clear message.
pub(crate) fn configure(get: &dyn Fn(&str) -> Option<String>) -> Result<Run, String> {
    configure_with(get, cfg!(debug_assertions))
}

/// [`configure`] with the build's `debug_assertions` given, so both builds can be tested.
pub(crate) fn configure_with(
    get: &dyn Fn(&str) -> Option<String>,
    debug_assertions: bool,
) -> Result<Run, String> {
    let nonce = get(TIMING_CHILD).ok_or_else(|| {
        format!("{TIMING_CHILD} is not set: this is the timing child of the outer test")
    })?;
    if nonce.trim().is_empty() {
        return Err(format!("{TIMING_CHILD} is blank"));
    }
    if let Some(name) = PROOF_VARIABLES.into_iter().find(|name| get(name).is_some()) {
        return Err(format!(
            "{name} is set: a timing child never sees proof variables"
        ));
    }
    if let Some(name) = CONNECTION_ENVIRONMENT
        .into_iter()
        .find(|name| get(name).is_some_and(|value| !value.is_empty()))
    {
        return Err(format!("{name} overrides the connection and is refused"));
    }
    let connection =
        parse_connection(&get(DATABASE_URL).ok_or_else(|| format!("{DATABASE_URL} is not set"))?)?;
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
    let run = Run {
        nonce,
        build,
        scenario,
        sequence,
        revision: need("STUBE_LATENCY_REVISION")?,
        tree: need("STUBE_LATENCY_TREE")?,
        record_path: PathBuf::from(need(TIMING_RECORD)?),
        inputs: bound_inputs(get)?,
        connection,
    };
    verify_run_only(&run, debug_assertions)?;
    Ok(run)
}

/// Writes `record` to `path`, atomically and never over an existing file: the content is
/// written and synced to a private file in the same directory, then hard-linked into place,
/// which fails if `path` is taken.
pub(crate) fn write_record(path: &Path, record: &TimingRecord) -> Result<(), String> {
    write_record_as(path, &record.nonce, record)
}

/// [`write_record`] for any serializable record of the run `nonce`.
pub(crate) fn write_record_as(
    path: &Path,
    nonce: &str,
    record: &impl serde::Serialize,
) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the record path has no file name")?;
    let private = path.with_file_name(format!(".{name}.{nonce}.tmp"));
    let bytes = serde_json::to_vec_pretty(record).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&private)
        .map_err(|error| format!("cannot create the private record: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("cannot write the record: {error}"))?;
    let linked = fs::hard_link(&private, path);
    let _ = fs::remove_file(&private);
    linked.map_err(|error| format!("{} was not written: {error}", path.display()))
}

/// Runs [`verify_timing_run`] and, only if it passes, `measure`. A failed check returns its
/// error without `measure` ever being called, so nothing is seeded or written.
pub(crate) async fn guarded<T, F, Fut>(
    run: &Run,
    facts: &ServerFacts,
    debug_assertions: bool,
    measure: F,
) -> Result<T, String>
where
    F: FnOnce(Verified) -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    let verified = verify_timing_run(run, facts, debug_assertions)?;
    measure(verified).await
}

/// Reads the server's settings, verifies the run, then measures one block.
pub(crate) async fn run(run: &Run) -> Result<(), String> {
    let url = std::env::var(DATABASE_URL).map_err(|_| format!("{DATABASE_URL} is not set"))?;
    let facts = read_server_facts(&url, &run.nonce).await?;
    guarded(run, &facts, cfg!(debug_assertions), |verified| {
        measure(run, &facts, verified)
    })
    .await
}

/// Seeds the scenario's corpus on a fresh server, measures one block and writes the record.
async fn measure(run: &Run, facts: &ServerFacts, _verified: Verified) -> Result<(), String> {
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
        server: facts.clone(),
    };
    write_record(&run.record_path, &record)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";
    const HASH: &str = "cccccccccccccccccccccccccccccccccccccccc";

    /// A change that breaks the run's gate, and the text its error must contain.
    type Corruption = (fn(&mut Run), &'static str);

    fn environment(overrides: &[(&str, Option<&str>)]) -> BTreeMap<String, String> {
        let digest = format!("sha256:{}", "d".repeat(64));
        let mut vars: BTreeMap<String, String> = [
            (TIMING_CHILD, "n1"),
            (
                DATABASE_URL,
                "postgres://user:secret@127.0.0.1:5555/postgres",
            ),
            (TIMING_RECORD, "/tmp/records/block.json"),
            ("STUBE_LATENCY_BUILD", "candidate"),
            ("STUBE_LATENCY_SCENARIO", "hybrid-exact"),
            ("STUBE_LATENCY_SEQUENCE", "1"),
            ("STUBE_LATENCY_REVISION", HASH),
            ("STUBE_LATENCY_TREE", HASH),
            ("STUBE_LATENCY_BIND_IMAGE_TAG", "pgvector/pgvector:test"),
            ("STUBE_LATENCY_BIND_IMAGE_DIGEST", digest.as_str()),
            ("STUBE_LATENCY_BIND_SUPPORT_HASH", HASH),
            ("STUBE_LATENCY_BIND_HARNESS_BLOB", HASH),
            (
                "STUBE_LATENCY_BIND_CARGO_COMMAND",
                "cargo test --release -p stube",
            ),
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

    /// `configure` as a release build (the positive case) unless `debug` is asked for.
    fn configured_as(
        overrides: &[(&str, Option<&str>)],
        debug_assertions: bool,
    ) -> Result<Run, String> {
        let vars = environment(overrides);
        configure_with(&|name| vars.get(name).cloned(), debug_assertions)
    }

    fn configured(overrides: &[(&str, Option<&str>)]) -> Result<Run, String> {
        configured_as(overrides, false)
    }

    fn refuses(overrides: &[(&str, &str)], expected: &str, debug_assertions: bool) {
        let all: Vec<(&str, Option<&str>)> = overrides
            .iter()
            .map(|(key, value)| (*key, Some(*value)))
            .collect();

        let error = configured_as(&all, debug_assertions).unwrap_err();

        assert!(error.contains(expected), "{expected}: {error}");
        assert!(!error.contains("secret"), "the URL leaked: {error}");
    }

    #[test]
    fn run_alone_the_child_fails_instead_of_passing_silently() {
        let error = configured(&[(TIMING_CHILD, None)]).unwrap_err();

        assert!(
            error.contains("STUBE_LATENCY_TIMING_CHILD is not set"),
            "{error}"
        );
        assert!(
            configured(&[(TIMING_RECORD, None)])
                .unwrap_err()
                .contains("is not set")
        );
        assert!(
            configured(&[(DATABASE_URL, None)])
                .unwrap_err()
                .contains("is not set")
        );
        assert!(
            configured(&[(TIMING_CHILD, Some(" "))])
                .unwrap_err()
                .contains("blank")
        );
    }

    #[test]
    fn a_timing_child_never_sees_proof_variables() {
        refuses(
            &[("STUBE_LATENCY_PROOF_CHILD", "n1")],
            "never sees proof variables",
            false,
        );
        refuses(
            &[("STUBE_LATENCY_PROOF_RECORD", "/x")],
            "never sees proof variables",
            false,
        );
    }

    #[test]
    fn a_guarded_child_reads_its_block_and_every_bound_input() {
        let run = configured(&[]).unwrap();

        assert_eq!(run.scenario, Scenario::HybridExact);
        assert_eq!((run.build, run.sequence), (Build::Candidate, 1));
        assert_eq!(run.record_path, PathBuf::from("/tmp/records/block.json"));
        assert_eq!(run.inputs["rustflags"], Input::Empty);
        assert_eq!(run.inputs["toolchain"], Input::Value(TOOLCHAIN.to_owned()));
        assert_eq!(run.inputs.len(), REQUIRED_INPUTS.len());
        assert_eq!(run.connection.database, "postgres", "the admin database");
    }

    #[test]
    fn a_guarded_child_refuses_anything_off() {
        let bad = |overrides: &[(&str, Option<&str>)]| configured(overrides).unwrap_err();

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
    fn a_connection_that_is_not_plainly_loopback_is_refused() {
        let at = |tail: &str| format!("postgres://u:secret@{tail}");
        for (tail, expected) in [
            (
                "127.0.0.1:5555/postgres?host=evil.example",
                "query parameters",
            ),
            (
                "127.0.0.1:5555/postgres?hostaddr=10.0.0.1",
                "query parameters",
            ),
            (
                "127.0.0.1:5555/postgres?options=-c%20x=1",
                "query parameters",
            ),
            (
                "127.0.0.1:5555/postgres?sslmode=disable",
                "query parameters",
            ),
            ("db.example.com:5432/postgres", "not a loopback"),
            ("127.0.0.1,10.0.0.1/postgres", "several or encoded"),
        ] {
            refuses(&[(DATABASE_URL, &at(tail))], expected, false);
        }
        refuses(
            &[(
                DATABASE_URL,
                "postgres://127.0.0.1@evil.example.com/postgres",
            )],
            "not a loopback",
            false,
        );
        refuses(&[("PGHOST", "evil.example.com")], "PGHOST overrides", false);
        refuses(
            &[("PGOPTIONS", "-c shared_preload_libraries=auto_explain")],
            "PGOPTIONS overrides",
            false,
        );
    }

    #[test]
    fn a_false_release_or_a_foreign_seed_is_refused() {
        refuses(
            &[("STUBE_LATENCY_BIND_SEED", "7")],
            "not the harness's seed",
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_PROFILE", "debug")],
            "release profile",
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_CARGO_COMMAND", "cargo test -p stube")],
            "--release",
            false,
        );
        refuses(&[], "debug assertions", true);
    }

    #[test]
    fn a_malformed_revision_or_tree_is_refused() {
        let upper = HASH.to_uppercase();
        let zeros = "0".repeat(40);
        let not_hex = "g".repeat(40);
        let revision = "revision is not a 40-digit lowercase";
        refuses(&[("STUBE_LATENCY_REVISION", &upper)], revision, false);
        refuses(&[("STUBE_LATENCY_REVISION", "abc123")], revision, false);
        refuses(
            &[("STUBE_LATENCY_REVISION", &zeros)],
            "revision is all zeros",
            false,
        );
        refuses(
            &[("STUBE_LATENCY_TREE", &not_hex)],
            "tree is not a 40-digit lowercase",
            false,
        );
        refuses(
            &[("STUBE_LATENCY_TREE", &zeros)],
            "tree is all zeros",
            false,
        );
    }

    #[test]
    fn weak_digests_and_hashes_are_refused_each_with_its_own_error() {
        let upper_digest = format!("sha256:{}", "D".repeat(64));
        let short_digest = format!("sha256:{}", "d".repeat(63));
        let zeros = "0".repeat(40);
        let upper = HASH.to_uppercase();
        let digest = "image_digest is not sha256: followed by 64 lowercase hex digits";
        refuses(
            &[("STUBE_LATENCY_BIND_IMAGE_DIGEST", "sha256:x")],
            digest,
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_IMAGE_DIGEST", &short_digest)],
            digest,
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_IMAGE_DIGEST", &upper_digest)],
            digest,
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_IMAGE_DIGEST", "md5:abc")],
            "image_digest is not a sha256 digest",
            false,
        );
        let hash = "is not a 40-digit lowercase hex hash";
        refuses(
            &[("STUBE_LATENCY_BIND_SUPPORT_HASH", &upper)],
            &format!("support_hash {hash}"),
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_SUPPORT_HASH", &zeros)],
            "support_hash is all zeros",
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_HARNESS_BLOB", &upper)],
            &format!("harness_blob {hash}"),
            false,
        );
        refuses(
            &[("STUBE_LATENCY_BIND_HARNESS_BLOB", &zeros)],
            "harness_blob is all zeros",
            false,
        );
    }

    fn facts() -> ServerFacts {
        ServerFacts {
            nonce_database_listed: true,
            shared_preload_libraries: String::new(),
            session_preload_libraries: String::new(),
            auto_explain_setting: None,
            proof_setting: None,
        }
    }

    /// Whether `guarded` started measuring: the measuring closure writes the record, so the
    /// file on disk is the evidence. Removing the gate makes the negative cases write it.
    async fn measured(run: &Run, facts: &ServerFacts) -> Result<bool, String> {
        let invoked = std::sync::atomic::AtomicBool::new(false);
        let result = guarded(run, facts, false, |_verified| async {
            invoked.store(true, std::sync::atomic::Ordering::SeqCst);
            let record = TimingRecord {
                nonce: run.nonce.clone(),
                build: run.build,
                revision: run.revision.clone(),
                tree: run.tree.clone(),
                scenario: run.scenario.name().to_owned(),
                sequence: run.sequence,
                warmups: WARMUPS,
                queries: Vec::new(),
                samples_us: Vec::new(),
                inputs: run.inputs.clone(),
                server: facts.clone(),
            };
            write_record(&run.record_path, &record)
        })
        .await;
        let written = run.record_path.exists();
        assert_eq!(written, invoked.load(std::sync::atomic::Ordering::SeqCst));
        result.map(|()| written)
    }

    fn run_in(dir: &Path) -> Run {
        let path = dir.join("block.json");
        let mut run = configured(&[]).unwrap();
        run.record_path = path;
        run
    }

    #[tokio::test]
    async fn a_clean_timing_server_measures_and_leaves_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let run = run_in(dir.path());

        assert_eq!(measured(&run, &facts()).await, Ok(true));
        let back: TimingRecord =
            serde_json::from_slice(&fs::read(&run.record_path).unwrap()).unwrap();
        assert_eq!(back.nonce, "n1");
    }

    #[tokio::test]
    async fn a_failed_server_check_stops_before_anything_is_measured_or_written() {
        let wrong = |change: fn(&mut ServerFacts), expected: &str| {
            let mut facts = facts();
            change(&mut facts);
            (facts, expected.to_owned())
        };
        let cases = [
            wrong(
                |f| f.nonce_database_listed = false,
                "pg_database does not list",
            ),
            wrong(
                |f| f.shared_preload_libraries = "pg_stat_statements,auto_explain".to_owned(),
                "shared_preload_libraries loads auto_explain",
            ),
            wrong(
                |f| f.session_preload_libraries = "auto_explain".to_owned(),
                "session_preload_libraries loads auto_explain",
            ),
            wrong(
                |f| f.auto_explain_setting = Some("-1".to_owned()),
                "auto_explain is loaded",
            ),
            wrong(|f| f.proof_setting = Some("abc".to_owned()), "proof server"),
            wrong(|f| f.proof_setting = Some(String::new()), "proof server"),
        ];
        for (facts, expected) in cases {
            let dir = tempfile::tempdir().unwrap();
            let run = run_in(dir.path());

            let error = measured(&run, &facts).await.unwrap_err();

            assert!(error.contains(&expected), "{expected}: {error}");
            assert!(
                !run.record_path.exists(),
                "{expected}: a record was written"
            );
        }
    }

    #[tokio::test]
    async fn a_run_that_fails_the_gate_is_not_measured_even_with_a_clean_server() {
        let corrupt: [Corruption; 4] = [
            (|r| r.revision = "0".repeat(40), "revision is all zeros"),
            (
                |r| {
                    r.inputs
                        .insert("seed".to_owned(), Input::Value("7".to_owned()));
                },
                "not the harness's seed",
            ),
            (
                |r| {
                    r.inputs.insert(
                        "image_digest".to_owned(),
                        Input::Value("sha256:x".to_owned()),
                    );
                },
                "image_digest",
            ),
            (
                |r| {
                    r.inputs
                        .insert("profile".to_owned(), Input::Value("debug".to_owned()));
                },
                "release profile",
            ),
        ];
        for (change, expected) in corrupt {
            let dir = tempfile::tempdir().unwrap();
            let mut run = run_in(dir.path());
            change(&mut run);

            let error = measured(&run, &facts()).await.unwrap_err();

            assert!(error.contains(expected), "{expected}: {error}");
            assert!(
                !run.record_path.exists(),
                "{expected}: a record was written"
            );
        }
    }

    /// `read_server_facts` against the plain test server (`STUBE_TEST_DATABASE_URL`, or a
    /// container): the catalog and setting reads decode, the proof marker is SQL NULL, and a
    /// run's database is seen once it exists.
    #[tokio::test]
    async fn the_real_facts_decode_on_a_plain_server_with_a_null_proof_marker() {
        use stube_sdk::db::sqlx::{self, Connection as _};
        let db = stube_db::testing::TestDb::new().await.unwrap();
        let nonce = format!("t{}", crate::docker::new_nonce());
        let absent = read_server_facts(db.admin_url(), &nonce).await.unwrap();
        assert!(!absent.nonce_database_listed);
        assert_eq!(absent.proof_setting, None, "NULL, not an empty string");
        assert_eq!(absent.auto_explain_setting, None);
        assert!(!absent.session_preload_libraries.contains("auto_explain"));
        assert!(!absent.shared_preload_libraries.contains("auto_explain"));

        let name = format!("{}{nonce}", crate::preflight::DATABASE_PREFIX);
        let mut admin = sqlx::postgres::PgConnection::connect(db.admin_url())
            .await
            .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
        let present = read_server_facts(db.admin_url(), &nonce).await;
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();

        assert!(present.unwrap().nonce_database_listed);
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
    fn loopback_hosts_are_judged_after_parsing() {
        let ok = |url: &str| parse_connection(url).is_ok();
        assert!(ok("postgres://u:p@127.0.0.1:5432/db"));
        assert!(ok("postgresql://127.0.0.1/db"));
        assert!(ok("postgres://u:p@localhost:5432/db"));
        assert!(ok("postgres://u:p@[::1]:5432/db"));
        assert!(!ok("postgres://u:p@10.0.0.1:5432/db"));
        assert!(!ok("postgres://127.0.0.1@evil.example.com/db"));
        assert!(!ok("postgres://127.0.0.1/db?host=evil.example.com"));
        assert!(!ok("not a url"));
        let parsed = parse_connection("postgres://u:p@127.0.0.1/db").unwrap();
        assert_eq!((parsed.host.as_str(), parsed.port), ("127.0.0.1", 5432));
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
            server: facts(),
        }
    }

    #[test]
    fn a_record_is_written_once_and_never_over_another() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("block.json");
        write_record(&path, &record()).unwrap();
        let first = fs::read(&path).unwrap();
        let mut again = record();
        again.nonce = "n2".to_owned();

        let error = write_record(&path, &again).unwrap_err();

        assert!(error.contains("was not written"), "{error}");
        assert_eq!(
            fs::read(&path).unwrap(),
            first,
            "the first record is intact"
        );
        let back: TimingRecord = serde_json::from_slice(&first).unwrap();
        assert_eq!(back, record());
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["block.json"], "no private file is left behind");
    }
}
