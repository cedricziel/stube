//! The outer timing test (task 2.7, step 6): one block of one scenario on one build, in a
//! plain container of its own, and the gate over the accepted records.
//!
//! Order of events: the run's bound inputs and plan are verified with
//! [`verify_timing_run`] against the facts the container *would* have, and only then does a
//! container start; once the server is up its real settings are verified again before the
//! child is spawned. A failed check at either point starts nothing further and writes no
//! record. The container is removed by its own id on every path.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use stube_sdk::BoxFuture;
use stube_sdk::db::sqlx;

use crate::child::{
    BIND_PREFIX, DATABASE_URL, Run, TIMING_CHILD, TIMING_RECORD, configure_with, write_record,
};
use crate::container::{Container, Docker};
use crate::docker::{Kind, run_args};
use crate::preflight::{DATABASE_PREFIX, ServerFacts, read_server_facts, verify_timing_run};
use crate::record::{REQUIRED_INPUTS, TimingRecord, gate, markdown, raw_csv, result_json};
use crate::stats::GateVerdict;

/// The directory accepted records are copied into.
const RECORD_DIR: &str = "STUBE_LATENCY_RECORD_DIR";

/// The block's identity, passed through unchanged from the outer test's environment.
const PASS_THROUGH: [&str; 5] = [
    "STUBE_LATENCY_BUILD",
    "STUBE_LATENCY_SCENARIO",
    "STUBE_LATENCY_SEQUENCE",
    "STUBE_LATENCY_REVISION",
    "STUBE_LATENCY_TREE",
];

/// What a child process left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildOutcome {
    pub(crate) success: bool,
    pub(crate) stdout: String,
}

/// Runs the timing child with exactly the environment given.
pub(crate) trait ChildRunner: Send + Sync {
    fn run(&self, environment: &BTreeMap<String, String>) -> Result<ChildOutcome, String>;
}

/// Re-runs this test binary as the child, with a cleared environment.
#[derive(Debug)]
pub(crate) struct ProcessRunner;

impl ChildRunner for ProcessRunner {
    fn run(&self, environment: &BTreeMap<String, String>) -> Result<ChildOutcome, String> {
        let exe = std::env::current_exe().map_err(|error| format!("no current exe: {error}"))?;
        let mut command = Command::new(exe);
        command
            .args([
                "--ignored",
                "--exact",
                "search_latency_timing_child",
                "--test-threads=1",
            ])
            .env_clear();
        for name in ["PATH", "HOME", "TMPDIR", "LANG", "TZ"] {
            if let Ok(value) = std::env::var(name) {
                command.env(name, value);
            }
        }
        let output = command
            .envs(environment)
            .output()
            .map_err(|error| format!("cannot run the timing child: {error}"))?;
        Ok(ChildOutcome {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        })
    }
}

/// The database operations of a run, replaceable in tests.
pub(crate) trait Database: Send + Sync {
    fn create_database<'a>(
        &'a self,
        admin_url: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn facts<'a>(
        &'a self,
        admin_url: &'a str,
        nonce: &'a str,
    ) -> BoxFuture<'a, Result<ServerFacts, String>>;
}

/// The real server.
#[derive(Debug)]
pub(crate) struct Postgres;

impl Database for Postgres {
    fn create_database<'a>(
        &'a self,
        admin_url: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            use sqlx::Connection as _;
            let mut connection = sqlx::postgres::PgConnection::connect(admin_url)
                .await
                .map_err(|_| "cannot connect to the timing server".to_owned())?;
            sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
                .execute(&mut connection)
                .await
                .map_err(|_| "cannot create the run's database".to_owned())?;
            Ok(())
        })
    }

    fn facts<'a>(
        &'a self,
        admin_url: &'a str,
        nonce: &'a str,
    ) -> BoxFuture<'a, Result<ServerFacts, String>> {
        Box::pin(read_server_facts(admin_url, nonce))
    }
}

/// The facts a container started with `args` will report, read off its arguments, so a
/// block can be verified before the container exists. The run's database is created right
/// after start, so it is planned as listed; the live check reads the real catalog.
fn planned_facts(args: &[String]) -> ServerFacts {
    let settings: Vec<&str> = args
        .windows(2)
        .filter(|pair| pair[0] == "-c")
        .map(|pair| pair[1].as_str())
        .collect();
    let value = |name: &str| {
        settings
            .iter()
            .find_map(|setting| setting.strip_prefix(name)?.strip_prefix('='))
    };
    ServerFacts {
        nonce_database_listed: true,
        shared_preload_libraries: value("shared_preload_libraries")
            .unwrap_or_default()
            .to_owned(),
        session_preload_libraries: value("session_preload_libraries")
            .unwrap_or_default()
            .to_owned(),
        auto_explain_setting: settings
            .iter()
            .find(|setting| setting.starts_with("auto_explain."))
            .map(|setting| (*setting).to_owned()),
        proof_setting: value("stube.latency_proof").map(str::to_owned),
    }
}

/// The environment the child gets, from the outer test's own: the block identity and every
/// bound input, verbatim (a set but empty variable stays set).
fn child_environment(
    outer: &dyn Fn(&str) -> Option<String>,
) -> Result<BTreeMap<String, String>, String> {
    let mut environment = BTreeMap::new();
    for name in PASS_THROUGH {
        let value = outer(name).ok_or_else(|| format!("{name} is not set"))?;
        environment.insert(name.to_owned(), value);
    }
    for (key, _) in REQUIRED_INPUTS {
        let name = format!("{BIND_PREFIX}{}", key.to_uppercase());
        if let Some(value) = outer(&name) {
            environment.insert(name, value);
        }
    }
    Ok(environment)
}

/// Accepts the child's work only if it exited 0, ran exactly one test that passed, and left
/// the record of exactly this block.
pub(crate) fn accept_child(outcome: &ChildOutcome, run: &Run) -> Result<TimingRecord, String> {
    if !outcome.success {
        return Err("the timing child failed".to_owned());
    }
    let ran_one = outcome
        .stdout
        .lines()
        .any(|line| line.trim() == "running 1 test");
    let passed = outcome
        .stdout
        .contains("test result: ok. 1 passed; 0 failed");
    if !ran_one || !passed {
        return Err("the timing child did not run exactly one passing test".to_owned());
    }
    let bytes =
        fs::read(&run.record_path).map_err(|_| "the timing child left no record".to_owned())?;
    let record: TimingRecord =
        serde_json::from_slice(&bytes).map_err(|_| "the record is not readable".to_owned())?;
    let same = record.nonce == run.nonce
        && record.build == run.build
        && record.scenario == run.scenario.name()
        && record.sequence == run.sequence
        && record.revision == run.revision
        && record.tree == run.tree
        && record.inputs == run.inputs;
    if same {
        Ok(record)
    } else {
        Err("the record is not this block's".to_owned())
    }
}

/// Everything one block needs besides its environment.
pub(crate) struct Block<'a> {
    pub(crate) docker: Arc<dyn Docker>,
    pub(crate) database: &'a dyn Database,
    pub(crate) runner: &'a dyn ChildRunner,
    pub(crate) kind: Kind,
    pub(crate) nonce: &'a str,
    pub(crate) image: &'a str,
    pub(crate) debug_assertions: bool,
    pub(crate) ready_attempts: u32,
    pub(crate) ready_interval: Duration,
}

/// Verifies, starts the plain container, verifies the live server, runs the child and accepts
/// its record. Returns the accepted record.
pub(crate) async fn run_timing_block(
    block: &Block<'_>,
    outer: &dyn Fn(&str) -> Option<String>,
) -> Result<TimingRecord, String> {
    if block.nonce.is_empty() || !block.nonce.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("the nonce is not alphanumeric".to_owned());
    }
    let database = format!("{DATABASE_PREFIX}{}", block.nonce);
    let record_dir =
        PathBuf::from(outer(RECORD_DIR).ok_or_else(|| format!("{RECORD_DIR} is not set"))?);
    // The child's record is a fresh file in a private directory the run owns; only an
    // accepted record is copied on into the record directory.
    let private = tempfile::tempdir().map_err(|_| "cannot create the private directory")?;
    let mut environment = child_environment(outer)?;
    environment.insert(TIMING_CHILD.to_owned(), block.nonce.to_owned());
    environment.insert(
        TIMING_RECORD.to_owned(),
        private
            .path()
            .join("record.json")
            .to_string_lossy()
            .into_owned(),
    );

    // Before any container: the block as it is planned, on the server it would get.
    let mut planned = environment.clone();
    planned.insert(
        DATABASE_URL.to_owned(),
        "postgres://postgres:postgres@127.0.0.1:5432/postgres".to_owned(),
    );
    let run = configure_with(&|name| planned.get(name).cloned(), block.debug_assertions)?;
    let args = run_args(block.kind, block.nonce, block.image);
    verify_timing_run(&run, &planned_facts(&args), block.debug_assertions)?;

    let container = Container::start(
        Arc::clone(&block.docker),
        block.kind,
        block.nonce,
        block.image,
    )?;
    container.wait_ready(block.ready_attempts, block.ready_interval)?;
    let admin_url = container.url("postgres")?;
    block
        .database
        .create_database(&admin_url, &database)
        .await?;
    let facts = block.database.facts(&admin_url, block.nonce).await?;
    verify_timing_run(&run, &facts, block.debug_assertions)?;

    environment.insert(DATABASE_URL.to_owned(), admin_url);
    let outcome = block.runner.run(&environment)?;
    let record = accept_child(&outcome, &run)?;
    let name = format!("{}-{}.json", run.scenario.name(), run.sequence);
    write_record(&record_dir.join(name), &record)?;
    Ok(record)
}

/// Runs the block named by the process environment; `None` when no block is named, so a
/// stray `--ignored` run does nothing.
pub(crate) async fn timing_from_environment() -> Result<Option<TimingRecord>, String> {
    let get = |name: &str| std::env::var(name).ok();
    if get("STUBE_LATENCY_BUILD").is_none() {
        return Ok(None);
    }
    let image = crate::docker::current_image().ok_or("stube-db names no pgvector image")?;
    if get("STUBE_LATENCY_BIND_IMAGE_TAG").as_deref() != Some(image.as_str()) {
        return Err("the recorded image tag is not the image that will run".to_owned());
    }
    let nonce = crate::docker::new_nonce();
    let block = Block {
        docker: Arc::new(crate::container::Cli),
        database: &Postgres,
        runner: &ProcessRunner,
        kind: Kind::Timing,
        nonce: &nonce,
        image: &image,
        debug_assertions: cfg!(debug_assertions),
        ready_attempts: 60,
        ready_interval: Duration::from_secs(1),
    };
    run_timing_block(&block, &get).await.map(Some)
}

/// The gate over `STUBE_LATENCY_RECORD_DIR`, reported to `STUBE_LATENCY_OUT_DIR`; `None`
/// when no record directory is named.
pub(crate) fn gate_from_environment() -> Result<Option<GateVerdict>, String> {
    let (Ok(records), Ok(out)) = (
        std::env::var("STUBE_LATENCY_RECORD_DIR"),
        std::env::var("STUBE_LATENCY_OUT_DIR"),
    ) else {
        return Ok(None);
    };
    aggregate(Path::new(&records), Path::new(&out)).map(Some)
}

/// Every record file in `dir` (hidden private files are not records), in name order.
pub(crate) fn load_records(dir: &Path) -> Result<Vec<TimingRecord>, String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(|_| "cannot read the record directory".to_owned())?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            !name.starts_with('.')
                && Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        })
        .collect();
    names.sort();
    names
        .iter()
        .map(|name| {
            let bytes = fs::read(dir.join(name)).map_err(|_| format!("cannot read {name}"))?;
            serde_json::from_slice(&bytes).map_err(|_| format!("{name} is not a record"))
        })
        .collect()
}

/// The gate over the records in `records_dir`, with its JSON, markdown table and raw samples
/// written to `out_dir`. The caller decides what a failing verdict means.
pub(crate) fn aggregate(records_dir: &Path, out_dir: &Path) -> Result<GateVerdict, String> {
    let records = load_records(records_dir)?;
    let verdict = gate(&records).map_err(|error| error.to_string())?;
    fs::create_dir_all(out_dir).map_err(|_| "cannot create the output directory".to_owned())?;
    let json = serde_json::to_vec_pretty(&result_json(&verdict, &records[0].inputs))
        .map_err(|error| error.to_string())?;
    for (name, bytes) in [
        ("result.json", json),
        ("p95.md", markdown(&verdict).into_bytes()),
        ("samples.csv", raw_csv(&records).into_bytes()),
    ] {
        fs::write(out_dir.join(name), bytes).map_err(|_| format!("cannot write {name}"))?;
    }
    Ok(verdict)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::sync::Mutex;

    use super::*;
    use crate::child::write_record;
    use crate::container::Output;
    use crate::record::{BLOCK_ORDER, Build, WARMUPS};
    use crate::seed::Corpus;
    use crate::stats::{MEASURED_PER_BLOCK, QUERIES, Scenario};

    const HASH: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";
    const IMAGE: &str = "pgvector/pgvector:test";

    /// The outer environment of a candidate hybrid-exact block, with `dir` as record dir.
    fn outer_env(dir: &Path, overrides: &[(&str, &str)]) -> BTreeMap<String, String> {
        let digest = format!("sha256:{}", "d".repeat(64));
        let mut vars: BTreeMap<String, String> = [
            ("STUBE_LATENCY_BUILD", "candidate"),
            ("STUBE_LATENCY_SCENARIO", "hybrid-exact"),
            ("STUBE_LATENCY_SEQUENCE", "1"),
            ("STUBE_LATENCY_REVISION", HASH),
            ("STUBE_LATENCY_TREE", HASH),
            ("STUBE_LATENCY_BIND_IMAGE_TAG", IMAGE),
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
        vars.insert(
            "STUBE_LATENCY_RECORD_DIR".to_owned(),
            dir.to_str().unwrap().to_owned(),
        );
        for (key, value) in overrides {
            vars.insert((*key).to_owned(), (*value).to_owned());
        }
        vars
    }

    /// A fake Docker: every call recorded, container ids derived from the container name.
    #[derive(Default)]
    struct FakeDocker {
        calls: Mutex<Vec<Vec<String>>>,
    }

    fn id_of(name: &str) -> String {
        let hex = name.bytes().fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        });
        format!("{hex:0<64}")[..64].to_owned()
    }

    impl Docker for FakeDocker {
        fn run(&self, args: &[String]) -> Result<Output, String> {
            self.calls.lock().unwrap().push(args.to_vec());
            let stdout = match args[0].as_str() {
                "run" => {
                    let at = args.iter().position(|a| a == "--name").unwrap();
                    format!("{}\n", id_of(&args[at + 1]))
                }
                "port" => "127.0.0.1:49153\n".to_owned(),
                _ => String::new(),
            };
            Ok(Output {
                stdout,
                stderr: String::new(),
            })
        }
    }

    impl FakeDocker {
        fn started(&self) -> usize {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c[0] == "run")
                .count()
        }
        fn removed(&self) -> Vec<String> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c[0] == "rm")
                .map(|c| c[2].clone())
                .collect()
        }
    }

    struct FakeDatabase {
        facts: ServerFacts,
        created: Mutex<Vec<String>>,
    }

    fn clean_facts() -> ServerFacts {
        ServerFacts {
            nonce_database_listed: true,
            shared_preload_libraries: String::new(),
            session_preload_libraries: String::new(),
            auto_explain_setting: None,
            proof_setting: None,
        }
    }

    impl Database for FakeDatabase {
        fn create_database<'a>(
            &'a self,
            _: &'a str,
            name: &'a str,
        ) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async move {
                self.created.lock().unwrap().push(name.to_owned());
                Ok(())
            })
        }
        fn facts<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> BoxFuture<'a, Result<ServerFacts, String>> {
            Box::pin(async move { Ok(self.facts.clone()) })
        }
    }

    enum Behavior {
        WriteRecord,
        Fail,
    }

    struct FakeRunner {
        behavior: Behavior,
        spawned: Mutex<usize>,
        seen: Mutex<Vec<BTreeMap<String, String>>>,
    }

    impl FakeRunner {
        fn new(behavior: Behavior) -> Self {
            Self {
                behavior,
                spawned: Mutex::new(0),
                seen: Mutex::new(Vec::new()),
            }
        }
        fn spawned(&self) -> usize {
            *self.spawned.lock().unwrap()
        }
    }

    fn record_for(run: &Run) -> TimingRecord {
        TimingRecord {
            nonce: run.nonce.clone(),
            build: run.build,
            revision: run.revision.clone(),
            tree: run.tree.clone(),
            scenario: run.scenario.name().to_owned(),
            sequence: run.sequence,
            warmups: WARMUPS,
            queries: (0..QUERIES).map(Corpus::term).collect(),
            samples_us: vec![vec![1_000; MEASURED_PER_BLOCK]; QUERIES],
            inputs: run.inputs.clone(),
        }
    }

    const ONE_PASSED: &str =
        "running 1 test\ntest x ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored\n";

    impl ChildRunner for FakeRunner {
        fn run(&self, environment: &BTreeMap<String, String>) -> Result<ChildOutcome, String> {
            *self.spawned.lock().unwrap() += 1;
            self.seen.lock().unwrap().push(environment.clone());
            match self.behavior {
                Behavior::Fail => Ok(ChildOutcome {
                    success: false,
                    stdout: String::new(),
                }),
                Behavior::WriteRecord => {
                    let get = |name: &str| environment.get(name).cloned();
                    let run = configure_with(&get, false).unwrap();
                    write_record(&run.record_path, &record_for(&run)).unwrap();
                    Ok(ChildOutcome {
                        success: true,
                        stdout: ONE_PASSED.to_owned(),
                    })
                }
            }
        }
    }

    struct Fixture {
        docker: Arc<FakeDocker>,
        database: FakeDatabase,
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                docker: Arc::new(FakeDocker::default()),
                database: FakeDatabase {
                    facts: clean_facts(),
                    created: Mutex::new(Vec::new()),
                },
                dir: tempfile::tempdir().unwrap(),
            }
        }

        async fn run(
            &self,
            nonce: &str,
            kind: Kind,
            runner: &dyn ChildRunner,
            overrides: &[(&str, &str)],
        ) -> Result<TimingRecord, String> {
            let block = Block {
                docker: self.docker.clone(),
                database: &self.database,
                runner,
                kind,
                nonce,
                image: IMAGE,
                debug_assertions: false,
                ready_attempts: 3,
                ready_interval: Duration::ZERO,
            };
            let vars = outer_env(self.dir.path(), overrides);
            run_timing_block(&block, &|name| vars.get(name).cloned()).await
        }

        fn records_written(&self) -> usize {
            fs::read_dir(self.dir.path()).unwrap().count()
        }
    }

    #[tokio::test]
    async fn a_verified_block_runs_one_child_and_removes_only_its_own_container() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new(Behavior::WriteRecord);

        let record = fixture.run("n1", Kind::Timing, &runner, &[]).await.unwrap();

        assert_eq!((record.build, record.sequence), (Build::Candidate, 1));
        assert_eq!(
            fixture.database.created.lock().unwrap().as_slice(),
            ["stube_latency_timing_n1"]
        );
        assert_eq!(runner.spawned(), 1);
        let seen = runner.seen.lock().unwrap();
        assert_eq!(seen[0][TIMING_CHILD], "n1");
        assert!(seen[0][DATABASE_URL].ends_with("127.0.0.1:49153/postgres"));
        let private = Path::new(&seen[0][TIMING_RECORD]);
        assert!(
            !private.starts_with(fixture.dir.path()),
            "the child writes privately"
        );
        assert_eq!(
            fixture.records_written(),
            1,
            "the accepted record is copied on"
        );
        assert!(fixture.dir.path().join("hybrid-exact-1.json").exists());
        assert_eq!(fixture.docker.removed(), [id_of("stube-latency-timing-n1")]);
    }

    #[tokio::test]
    async fn two_blocks_never_remove_each_others_containers() {
        let fixture = Fixture::new();
        let other = FakeDatabase {
            facts: clean_facts(),
            created: Mutex::new(Vec::new()),
        };
        let runner = FakeRunner::new(Behavior::WriteRecord);
        fixture.run("n1", Kind::Timing, &runner, &[]).await.unwrap();
        let second = Block {
            docker: fixture.docker.clone(),
            database: &other,
            runner: &runner,
            kind: Kind::Timing,
            nonce: "n2",
            image: IMAGE,
            debug_assertions: false,
            ready_attempts: 3,
            ready_interval: Duration::ZERO,
        };
        let vars = outer_env(
            fixture.dir.path(),
            &[
                ("STUBE_LATENCY_SCENARIO", "lexical"),
                ("STUBE_LATENCY_SEQUENCE", "2"),
            ],
        );

        run_timing_block(&second, &|name| vars.get(name).cloned())
            .await
            .unwrap();

        assert_eq!(
            fixture.docker.removed(),
            [
                id_of("stube-latency-timing-n1"),
                id_of("stube-latency-timing-n2")
            ]
        );
    }

    #[tokio::test]
    async fn every_failed_check_before_the_container_starts_nothing() {
        let overrides: [(&str, &str); 6] = [
            ("STUBE_LATENCY_BIND_SEED", "9"),
            ("STUBE_LATENCY_BIND_PROFILE", "debug"),
            ("STUBE_LATENCY_BIND_CARGO_COMMAND", "cargo test"),
            ("STUBE_LATENCY_BIND_TOOLCHAIN", "stable"),
            (
                "STUBE_LATENCY_REVISION",
                "0000000000000000000000000000000000000000",
            ),
            ("STUBE_LATENCY_TREE", "NOT-A-HASH"),
        ];
        for (key, value) in overrides {
            let fixture = Fixture::new();
            let runner = FakeRunner::new(Behavior::WriteRecord);

            let error = fixture
                .run("n1", Kind::Timing, &runner, &[(key, value)])
                .await
                .unwrap_err();

            assert!(!error.is_empty(), "{key}");
            assert_eq!(fixture.docker.started(), 0, "{key} started a container");
            assert_eq!(runner.spawned(), 0, "{key} spawned the child");
            assert_eq!(fixture.records_written(), 0, "{key} wrote a record");
        }
    }

    #[tokio::test]
    async fn a_proof_container_is_refused_for_timing_before_it_starts() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new(Behavior::WriteRecord);

        let error = fixture
            .run("n1", Kind::Proof, &runner, &[])
            .await
            .unwrap_err();

        assert!(error.contains("auto_explain"), "{error}");
        assert_eq!(fixture.docker.started(), 0);
        assert_eq!(fixture.records_written(), 0);
    }

    #[tokio::test]
    async fn a_live_server_that_fails_the_check_never_spawns_the_child_and_is_removed() {
        let mut fixture = Fixture::new();
        fixture.database.facts.session_preload_libraries = "auto_explain".to_owned();
        let runner = FakeRunner::new(Behavior::WriteRecord);

        let error = fixture
            .run("n1", Kind::Timing, &runner, &[])
            .await
            .unwrap_err();

        assert!(error.contains("session_preload_libraries"), "{error}");
        assert_eq!(runner.spawned(), 0);
        assert_eq!(fixture.records_written(), 0);
        assert_eq!(fixture.docker.removed(), [id_of("stube-latency-timing-n1")]);
    }

    #[tokio::test]
    async fn a_failed_child_is_not_accepted_and_the_container_is_removed() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new(Behavior::Fail);

        let error = fixture
            .run("n1", Kind::Timing, &runner, &[])
            .await
            .unwrap_err();

        assert!(error.contains("child failed"), "{error}");
        assert_eq!(fixture.docker.removed(), [id_of("stube-latency-timing-n1")]);
    }

    #[test]
    fn a_panic_still_removes_the_container() {
        let docker = Arc::new(FakeDocker::default());
        let outcome = std::panic::catch_unwind(|| {
            let _container = Container::start(docker.clone(), Kind::Timing, "n9", IMAGE).unwrap();
            panic!("the test body panicked");
        });

        assert!(outcome.is_err());
        assert_eq!(docker.removed(), [id_of("stube-latency-timing-n9")]);
    }

    #[test]
    fn a_child_is_accepted_only_for_exactly_one_passing_test_and_its_own_record() {
        let dir = tempfile::tempdir().unwrap();
        let vars = outer_env(dir.path(), &[]);
        let mut env = child_environment(&|name| vars.get(name).cloned()).unwrap();
        env.insert(TIMING_CHILD.to_owned(), "n1".to_owned());
        env.insert(
            DATABASE_URL.to_owned(),
            "postgres://u:p@127.0.0.1:1/postgres".to_owned(),
        );
        env.insert(
            TIMING_RECORD.to_owned(),
            dir.path().join("record.json").to_str().unwrap().to_owned(),
        );
        let run = configure_with(&|name| env.get(name).cloned(), false).unwrap();
        let good = ChildOutcome {
            success: true,
            stdout: ONE_PASSED.to_owned(),
        };

        assert!(accept_child(&good, &run).unwrap_err().contains("no record"));
        write_record(&run.record_path, &record_for(&run)).unwrap();
        assert!(accept_child(&good, &run).is_ok());
        let none = ChildOutcome {
            success: true,
            stdout: "running 0 tests\n\ntest result: ok. 0 passed; 0 failed\n".to_owned(),
        };
        let two = ChildOutcome {
            success: true,
            stdout: "running 2 tests\n\ntest result: ok. 2 passed; 0 failed\n".to_owned(),
        };
        for bad in [
            none,
            two,
            ChildOutcome {
                success: false,
                ..good.clone()
            },
        ] {
            assert!(accept_child(&bad, &run).is_err());
        }
    }

    #[test]
    fn the_planned_facts_see_every_auto_explain_flag_of_a_proof_container() {
        let proof = planned_facts(&run_args(Kind::Proof, "n1", IMAGE));
        let plain = planned_facts(&run_args(Kind::Timing, "n1", IMAGE));

        assert_eq!(proof.session_preload_libraries, "auto_explain");
        assert!(proof.auto_explain_setting.is_some());
        assert_eq!(proof.proof_setting.as_deref(), Some("n1"));
        assert_eq!(plain, clean_facts());
    }

    /// Twelve records, `micros(build)` per sample, in the gate's block order.
    fn write_all_records(dir: &Path, micros: impl Fn(Build) -> u64) {
        let vars = outer_env(dir, &[]);
        for (ordinal, scenario) in Scenario::ALL.into_iter().enumerate() {
            for (sequence, build) in BLOCK_ORDER.into_iter().enumerate() {
                let mut env = child_environment(&|name| vars.get(name).cloned()).unwrap();
                let nonce = format!("n{ordinal}{sequence}");
                env.insert(TIMING_CHILD.to_owned(), nonce.clone());
                env.insert(
                    DATABASE_URL.to_owned(),
                    "postgres://u:p@127.0.0.1:1/postgres".to_owned(),
                );
                let path = dir.join(format!("{}-{sequence}.json", scenario.name()));
                env.insert(TIMING_RECORD.to_owned(), path.to_str().unwrap().to_owned());
                env.insert(
                    "STUBE_LATENCY_SCENARIO".to_owned(),
                    scenario.name().to_owned(),
                );
                env.insert("STUBE_LATENCY_SEQUENCE".to_owned(), sequence.to_string());
                env.insert(
                    "STUBE_LATENCY_BUILD".to_owned(),
                    format!("{build:?}").to_lowercase(),
                );
                let revision = if build == Build::Baseline {
                    "a".repeat(40)
                } else {
                    "b".repeat(40)
                };
                env.insert("STUBE_LATENCY_REVISION".to_owned(), revision.clone());
                env.insert("STUBE_LATENCY_TREE".to_owned(), revision);
                let run = configure_with(&|name| env.get(name).cloned(), false).unwrap();
                let mut record = record_for(&run);
                record.samples_us = vec![vec![micros(build); MEASURED_PER_BLOCK]; QUERIES];
                write_record(&run.record_path, &record).unwrap();
            }
        }
    }

    #[test]
    fn the_gate_reads_twelve_records_and_writes_its_report() {
        let records = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        write_all_records(records.path(), |_| 1_000);

        let verdict = aggregate(records.path(), out.path()).unwrap();

        assert!(verdict.passed());
        let names: Vec<_> = {
            let mut names: Vec<String> = fs::read_dir(out.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names, ["p95.md", "result.json", "samples.csv"]);
        let csv = fs::read_to_string(out.path().join("samples.csv")).unwrap();
        assert_eq!(
            csv.lines().count(),
            1 + 3 * 4 * QUERIES * MEASURED_PER_BLOCK
        );
        assert!(
            fs::read_to_string(out.path().join("p95.md"))
                .unwrap()
                .contains("lexical")
        );
    }

    #[test]
    fn a_slow_candidate_fails_the_gate_and_an_incomplete_set_is_not_a_gate() {
        let records = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        write_all_records(records.path(), |build| {
            if build == Build::Candidate {
                2_000
            } else {
                1_000
            }
        });

        assert!(!aggregate(records.path(), out.path()).unwrap().passed());

        fs::remove_file(records.path().join("lexical-3.json")).unwrap();
        assert!(aggregate(records.path(), out.path()).is_err());
    }
}
