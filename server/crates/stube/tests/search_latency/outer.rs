//! The outer timing test (task 2.7, step 6): one block of one scenario on one build, in a
//! plain container of its own, and the gate over the accepted records.
//!
//! Order of events: the run's bound inputs and plan are verified with
//! [`verify_timing_run`] against the facts the container *would* have, and only then does a
//! container start; once the server is up its real settings are verified again before the
//! child is spawned. A failed check at either point starts nothing further and writes no
//! record. The container is removed by its own id on every path.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use stube_sdk::BoxFuture;
use stube_sdk::db::sqlx;

use crate::child::{
    BIND_PREFIX, DATABASE_URL, Run, TIMING_CHILD, TIMING_RECORD, configure_with, write_record,
};
use crate::container::{Container, Docker};
use crate::docker::{Kind, run_args};
use crate::outer_proof::PROOF_DIR;
use crate::preflight::{DATABASE_PREFIX, ServerFacts, read_server_facts, verify_timing_run};
use crate::proof::{ProofRecord, check_proofs};
use crate::record::{Input, REQUIRED_INPUTS, TimingRecord, gate, markdown, raw_csv, result_json};
use crate::stats::GateVerdict;

/// The hard limit, in seconds, on one timing child.
const CHILD_TIMEOUT: &str = "STUBE_LATENCY_CHILD_TIMEOUT_SECS";
/// The hard limit on one timing child: required, whole seconds, positive; no default.
pub(crate) fn child_timeout(get: &dyn Fn(&str) -> Option<String>) -> Result<Duration, String> {
    let limit = get(CHILD_TIMEOUT)
        .and_then(|seconds| seconds.parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
        .ok_or_else(|| format!("{CHILD_TIMEOUT} is not set to a positive number of seconds"))?;
    deadline_after(&SystemClock, limit)?;
    Ok(limit)
}

/// Where the gate writes its report.
const OUT_DIR: &str = "STUBE_LATENCY_OUT_DIR";
/// The directory accepted records are copied into.
pub(crate) const RECORD_DIR: &str = "STUBE_LATENCY_RECORD_DIR";

/// The block's identity, passed through unchanged from the outer test's environment.
pub(crate) const PASS_THROUGH: [&str; 5] = [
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

/// Runs the timing child with exactly the environment given, for at most `timeout`.
pub(crate) trait ChildRunner: Send + Sync {
    fn run(
        &self,
        environment: &BTreeMap<String, String>,
        timeout: Duration,
    ) -> Result<ChildOutcome, String>;
}

/// How much of the end of a child's output is read back: libtest's summary is at the end.
const OUTPUT_TAIL: u64 = 64 * 1024;
/// How often a waiting runner looks at its child.
const POLL: Duration = Duration::from_millis(10);

/// The time a runner waits against, replaceable in tests.
pub(crate) trait Clock {
    fn now(&self) -> Instant;
    fn sleep(&self, duration: Duration);
}

/// The real monotonic clock.
pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// The instant `limit` from now, refused when it is zero or cannot be represented, so the
/// check happens before a child exists and never as a panic after one does.
pub(crate) fn deadline_after(clock: &dyn Clock, limit: Duration) -> Result<Instant, String> {
    if limit.is_zero() {
        return Err("the child limit leaves no time".to_owned());
    }
    clock
        .now()
        .checked_add(limit)
        .ok_or_else(|| "the child limit is too large to be a deadline".to_owned())
}

/// What the supervisor needs of a child process.
pub(crate) trait Process {
    fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>>;
    /// Kills the child through its own handle; errors are ignored, it may have exited.
    fn kill(&mut self);
    /// Reaps the child after a kill.
    fn reap(&mut self);
}

impl Process for std::process::Child {
    fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        Self::try_wait(self)
    }
    fn kill(&mut self) {
        let _ = Self::kill(self);
    }
    fn reap(&mut self) {
        let _ = self.wait();
    }
}

/// Waits for `child` until `deadline`. An exit is accepted only when it is observed strictly
/// before the deadline; at or after it the child counts as timed out, so a late exit with a
/// valid record is never evidence. Each sleep is clipped to the time left. On expiry or a wait
/// error only this child is killed and reaped.
pub(crate) fn supervise(
    child: &mut dyn Process,
    deadline: Instant,
    clock: &dyn Clock,
) -> Result<ExitStatus, String> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) if clock.now() < deadline => return Ok(status),
            Ok(Some(_)) => return Err("the timing child finished after its limit".to_owned()),
            Ok(None) => {
                let now = clock.now();
                if now >= deadline {
                    child.kill();
                    child.reap();
                    return Err("the timing child timed out and was killed".to_owned());
                }
                clock.sleep(POLL.min(deadline - now));
            }
            Err(error) => {
                child.kill();
                child.reap();
                return Err(format!("cannot wait for the timing child: {error}"));
            }
        }
    }
}

/// Runs a program as the child, with a cleared environment. Its output goes to files in a
/// private directory, never a pipe, so a child that writes more than a pipe holds cannot block
/// the wait or the kill.
#[derive(Debug)]
pub(crate) struct ProcessRunner {
    program: PathBuf,
    args: Vec<String>,
}

impl ProcessRunner {
    /// This test binary, run as the timing child.
    pub(crate) fn current_test_binary() -> Result<Self, String> {
        Self::for_test("search_latency_timing_child")
    }

    /// This test binary, run as the one ignored test `name` and nothing else.
    pub(crate) fn for_test(name: &str) -> Result<Self, String> {
        Ok(Self {
            program: std::env::current_exe().map_err(|error| format!("no current exe: {error}"))?,
            args: ["--ignored", "--exact", name, "--test-threads=1"]
                .map(str::to_owned)
                .to_vec(),
        })
    }
}

fn tail(path: &Path) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let length = file.metadata().map_or(0, |metadata| metadata.len());
    let _ = file.seek(SeekFrom::Start(length.saturating_sub(OUTPUT_TAIL)));
    let mut bytes = Vec::new();
    let _ = file.take(OUTPUT_TAIL).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

impl ChildRunner for ProcessRunner {
    fn run(
        &self,
        environment: &BTreeMap<String, String>,
        timeout: Duration,
    ) -> Result<ChildOutcome, String> {
        let clock = SystemClock;
        let deadline = deadline_after(&clock, timeout)?;
        let private = tempfile::tempdir().map_err(|_| "cannot create the child's directory")?;
        let (stdout, stderr) = (private.path().join("stdout"), private.path().join("stderr"));
        let mut command = Command::new(&self.program);
        command.args(&self.args).env_clear();
        for name in ["PATH", "HOME", "TMPDIR", "LANG", "TZ"] {
            if let Ok(value) = std::env::var(name) {
                command.env(name, value);
            }
        }
        let mut child = command
            .envs(environment)
            .stdin(Stdio::null())
            .stdout(File::create(&stdout).map_err(|_| "cannot create the child's output")?)
            .stderr(File::create(&stderr).map_err(|_| "cannot create the child's output")?)
            .spawn()
            .map_err(|error| format!("cannot run the timing child: {error}"))?;
        let status = supervise(&mut child, deadline, &clock)?;
        Ok(ChildOutcome {
            success: status.success(),
            stdout: tail(&stdout),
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
pub(crate) fn planned_facts(args: &[String]) -> ServerFacts {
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
    pass_environment(outer, &PASS_THROUGH)
}

/// [`child_environment`] for a child that is told only the identity `names`.
pub(crate) fn pass_environment(
    outer: &dyn Fn(&str) -> Option<String>,
    names: &[&str],
) -> Result<BTreeMap<String, String>, String> {
    let mut environment = BTreeMap::new();
    for name in names {
        let value = outer(name).ok_or_else(|| format!("{name} is not set"))?;
        environment.insert((*name).to_owned(), value);
    }
    for (key, _) in REQUIRED_INPUTS {
        let name = format!("{BIND_PREFIX}{}", key.to_uppercase());
        if let Some(value) = outer(&name) {
            environment.insert(name, value);
        }
    }
    Ok(environment)
}

/// Whether libtest's output says exactly one test ran and passed: a wrong, filtered-out or
/// renamed test name runs none and still exits 0, so the exit status alone is never evidence.
pub(crate) fn ran_one_passing_test(stdout: &str) -> bool {
    stdout.lines().any(|line| line.trim() == "running 1 test")
        && stdout.contains("test result: ok. 1 passed; 0 failed")
}

/// Accepts the child's work only if it exited 0, ran exactly one test that passed, and left
/// the record of exactly this block.
pub(crate) fn accept_child(
    outcome: &ChildOutcome,
    run: &Run,
    observed: &ServerFacts,
) -> Result<TimingRecord, String> {
    if !outcome.success {
        return Err("the timing child failed".to_owned());
    }
    if !ran_one_passing_test(&outcome.stdout) {
        return Err("the timing child did not run exactly one passing test".to_owned());
    }
    let bytes =
        fs::read(&run.record_path).map_err(|_| "the timing child left no record".to_owned())?;
    let record: TimingRecord =
        serde_json::from_slice(&bytes).map_err(|_| "the record is not readable".to_owned())?;
    match differing_field(&record, run, observed) {
        None => Ok(record),
        Some(field) => Err(format!("the record's {field} is not this block's")),
    }
}

/// The first field of `record` that differs from what `run` asked for, if any.
fn differing_field(record: &TimingRecord, run: &Run, observed: &ServerFacts) -> Option<String> {
    let identity = [
        ("nonce", record.nonce == run.nonce),
        ("build", record.build == run.build),
        ("scenario", record.scenario == run.scenario.name()),
        ("sequence", record.sequence == run.sequence),
        ("revision", record.revision == run.revision),
        ("tree", record.tree == run.tree),
        ("server", record.server == *observed),
    ];
    if let Some((name, _)) = identity.iter().find(|(_, same)| !same) {
        return Some((*name).to_owned());
    }
    let keys: std::collections::BTreeSet<&String> =
        record.inputs.keys().chain(run.inputs.keys()).collect();
    keys.into_iter()
        .find(|key| record.inputs.get(*key) != run.inputs.get(*key))
        .map(|key| format!("inputs.{key}"))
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
    /// The hard limit on the child; the spec gives none, so the workflow supplies it.
    pub(crate) child_timeout: Duration,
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
    deadline_after(&SystemClock, block.child_timeout)?;
    verify_timing_run(&run, &planned_facts(&args), block.debug_assertions)?;

    let container = Container::start(
        Arc::clone(&block.docker),
        block.kind,
        block.nonce,
        block.image,
    )?;
    container.wait_ready(block.ready_attempts, block.ready_interval)?;
    // The image the container really runs is the bound one, before anything is measured.
    let observed = container.image_digest()?;
    match run.inputs.get("image_digest") {
        Some(Input::Value(bound)) if *bound == observed => {}
        _ => return Err("the container does not run the bound image".to_owned()),
    }
    let admin_url = container.url("postgres")?;
    block
        .database
        .create_database(&admin_url, &database)
        .await?;
    let facts = block.database.facts(&admin_url, block.nonce).await?;
    verify_timing_run(&run, &facts, block.debug_assertions)?;

    environment.insert(DATABASE_URL.to_owned(), admin_url);
    let outcome = block.runner.run(&environment, block.child_timeout)?;
    let record = accept_child(&outcome, &run, &facts)?;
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
    let child_timeout = child_timeout(&get)?;
    let runner = ProcessRunner::current_test_binary()?;
    let nonce = crate::docker::new_nonce();
    let block = Block {
        docker: Arc::new(crate::container::Cli),
        database: &Postgres,
        runner: &runner,
        kind: Kind::Timing,
        nonce: &nonce,
        image: &image,
        debug_assertions: cfg!(debug_assertions),
        ready_attempts: 60,
        ready_interval: Duration::from_secs(1),
        child_timeout,
    };
    run_timing_block(&block, &get).await.map(Some)
}

/// The gate over `STUBE_LATENCY_RECORD_DIR`, reported to `STUBE_LATENCY_OUT_DIR`. Both are
/// required: a gate that is not told where its records or its report are is not a pass.
pub(crate) fn gate_from_environment() -> Result<GateVerdict, String> {
    gate_with(&|name| std::env::var(name).ok())
}

fn gate_with(get: &dyn Fn(&str) -> Option<String>) -> Result<GateVerdict, String> {
    let named = |name: &str| get(name).filter(|value| !value.is_empty());
    match (named(RECORD_DIR), named(PROOF_DIR), named(OUT_DIR)) {
        (Some(records), Some(proofs), Some(out)) => {
            aggregate_proved(Path::new(&records), Path::new(&proofs), Path::new(&out))
        }
        _ => Err(format!(
            "the gate needs {RECORD_DIR}, {PROOF_DIR} and {OUT_DIR}"
        )),
    }
}

/// [`aggregate`] only for a set of timing records that every build and scenario's proof
/// record binds to: a block that was not proved is not a gate.
pub(crate) fn aggregate_proved(
    records_dir: &Path,
    proof_dir: &Path,
    out_dir: &Path,
) -> Result<GateVerdict, String> {
    check_proofs(&load_records(records_dir)?, &load_proofs(proof_dir)?)?;
    aggregate(records_dir, out_dir)
}

/// Every proof record file in `dir`, in name order.
pub(crate) fn load_proofs(dir: &Path) -> Result<Vec<ProofRecord>, String> {
    json_files(dir)?
        .iter()
        .map(|name| {
            let bytes = fs::read(dir.join(name)).map_err(|_| format!("cannot read {name}"))?;
            serde_json::from_slice(&bytes).map_err(|_| format!("{name} is not a proof record"))
        })
        .collect()
}

/// The names of the record files in `dir` (hidden private files are not records), sorted.
fn json_files(dir: &Path) -> Result<Vec<String>, String> {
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
    Ok(names)
}

/// Every record file in `dir` (hidden private files are not records), in name order.
pub(crate) fn load_records(dir: &Path) -> Result<Vec<TimingRecord>, String> {
    json_files(dir)?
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
pub(crate) mod tests {
    use std::fmt::Write as _;
    use std::sync::Mutex;

    use super::*;
    use crate::child::{write_record, write_record_as};
    use crate::container::Output;
    use crate::record::{BLOCK_ORDER, Build, WARMUPS};
    use crate::seed::Corpus;
    use crate::stats::{MEASURED_PER_BLOCK, QUERIES, Scenario};

    const HASH: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";
    pub(crate) const IMAGE: &str = "pgvector/pgvector:test";
    const LIMIT: Duration = Duration::from_secs(7);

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
    pub(crate) struct FakeDocker {
        pub(crate) calls: Mutex<Vec<Vec<String>>>,
        /// What `docker inspect` prints; the bound image id when unset.
        pub(crate) inspected: Mutex<Option<String>>,
        /// What `docker logs` prints on stderr, the stream PostgreSQL logs to.
        pub(crate) logged: Mutex<String>,
    }

    pub(crate) fn id_of(name: &str) -> String {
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
                "logs" => {
                    return Ok(Output {
                        stdout: String::new(),
                        stderr: self.logged.lock().unwrap().clone(),
                    });
                }
                "inspect" => format!(
                    "{}\n",
                    self.inspected
                        .lock()
                        .unwrap()
                        .clone()
                        .unwrap_or_else(|| format!("sha256:{}", "d".repeat(64)))
                ),
                _ => String::new(),
            };
            Ok(Output {
                stdout,
                stderr: String::new(),
            })
        }
    }

    impl FakeDocker {
        pub(crate) fn started(&self) -> usize {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c[0] == "run")
                .count()
        }
        pub(crate) fn removed(&self) -> Vec<String> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c[0] == "rm")
                .map(|c| c[2].clone())
                .collect()
        }
    }

    pub(crate) struct FakeDatabase {
        pub(crate) facts: ServerFacts,
        pub(crate) created: Mutex<Vec<String>>,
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
        TimeOut,
    }

    struct FakeRunner {
        behavior: Behavior,
        spawned: Mutex<usize>,
        seen: Mutex<Vec<BTreeMap<String, String>>>,
        limits: Mutex<Vec<Duration>>,
    }

    impl FakeRunner {
        fn new(behavior: Behavior) -> Self {
            Self {
                behavior,
                spawned: Mutex::new(0),
                seen: Mutex::new(Vec::new()),
                limits: Mutex::new(Vec::new()),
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
            server: clean_facts(),
        }
    }

    pub(crate) const ONE_PASSED: &str =
        "running 1 test\ntest x ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored\n";

    impl ChildRunner for FakeRunner {
        fn run(
            &self,
            environment: &BTreeMap<String, String>,
            timeout: Duration,
        ) -> Result<ChildOutcome, String> {
            *self.spawned.lock().unwrap() += 1;
            self.seen.lock().unwrap().push(environment.clone());
            self.limits.lock().unwrap().push(timeout);
            match self.behavior {
                Behavior::TimeOut => Err("the timing child timed out and was killed".to_owned()),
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
            self.run_limited(nonce, kind, runner, overrides, LIMIT)
                .await
        }

        async fn run_limited(
            &self,
            nonce: &str,
            kind: Kind,
            runner: &dyn ChildRunner,
            overrides: &[(&str, &str)],
            limit: Duration,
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
                child_timeout: limit,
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
            child_timeout: LIMIT,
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

        assert!(
            accept_child(&good, &run, &clean_facts())
                .unwrap_err()
                .contains("no record")
        );
        write_record(&run.record_path, &record_for(&run)).unwrap();
        assert!(accept_child(&good, &run, &clean_facts()).is_ok());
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
            assert!(accept_child(&bad, &run, &clean_facts()).is_err());
        }
    }

    /// A run in a fresh directory, and the outcome of one passing test.
    fn accepted_run() -> (tempfile::TempDir, Run, ChildOutcome) {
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
        (dir, run, good)
    }

    type RecordChange = (&'static str, fn(&mut TimingRecord));

    #[test]
    fn a_record_that_differs_in_any_one_field_is_not_this_blocks() {
        let mut cases: Vec<RecordChange> = vec![
            ("nonce", |r| r.nonce = "other".to_owned()),
            ("build", |r| r.build = Build::Baseline),
            ("scenario", |r| r.scenario = "lexical".to_owned()),
            ("sequence", |r| r.sequence += 1),
            ("revision", |r| r.revision = "1".repeat(40)),
            ("tree", |r| r.tree = "2".repeat(40)),
            ("server", |r| r.server.proof_setting = Some(String::new())),
        ];
        let (_, run, _) = accepted_run();
        let keys: Vec<String> = run.inputs.keys().cloned().collect();
        assert_eq!(keys.len(), REQUIRED_INPUTS.len());

        {
            let (dir, run, good) = accepted_run();
            write_record(&run.record_path, &record_for(&run)).unwrap();
            assert!(
                accept_child(&good, &run, &clean_facts()).is_ok(),
                "the control is accepted"
            );
            drop(dir);
        }
        for (field, change) in cases.drain(..) {
            let (_dir, run, good) = accepted_run();
            let mut record = record_for(&run);
            change(&mut record);
            write_record(&run.record_path, &record).unwrap();

            let error = accept_child(&good, &run, &clean_facts()).unwrap_err();

            assert_eq!(error, format!("the record's {field} is not this block's"));
        }
        for key in keys {
            for how in ["changed", "missing"] {
                let (_dir, run, good) = accepted_run();
                let mut record = record_for(&run);
                if how == "changed" {
                    record
                        .inputs
                        .insert(key.clone(), Input::Value("changed".to_owned()));
                } else {
                    record.inputs.remove(&key);
                }
                write_record(&run.record_path, &record).unwrap();

                let error = accept_child(&good, &run, &clean_facts()).unwrap_err();

                assert_eq!(
                    error,
                    format!("the record's inputs.{key} is not this block's"),
                    "{how}"
                );
            }
        }
        let (_dir, run, good) = accepted_run();
        let mut record = record_for(&run);
        record
            .inputs
            .insert("extra".to_owned(), Input::Value("x".to_owned()));
        write_record(&run.record_path, &record).unwrap();
        assert_eq!(
            accept_child(&good, &run, &clean_facts()).unwrap_err(),
            "the record's inputs.extra is not this block's"
        );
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

    #[tokio::test]
    async fn the_child_runs_under_the_blocks_hard_limit() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new(Behavior::WriteRecord);

        fixture.run("n1", Kind::Timing, &runner, &[]).await.unwrap();

        assert_eq!(runner.limits.lock().unwrap().as_slice(), [LIMIT]);
    }

    #[tokio::test]
    async fn a_child_that_times_out_records_nothing_and_releases_the_container() {
        let fixture = Fixture::new();
        let runner = FakeRunner::new(Behavior::TimeOut);

        let error = fixture
            .run("n1", Kind::Timing, &runner, &[])
            .await
            .unwrap_err();

        assert!(error.contains("timed out"), "{error}");
        assert_eq!(fixture.records_written(), 0);
        assert_eq!(fixture.docker.removed(), [id_of("stube-latency-timing-n1")]);
    }

    #[test]
    fn the_child_limit_is_required_whole_positive_seconds() {
        let with = |value: Option<&'static str>| {
            child_timeout(&move |name| {
                (name == CHILD_TIMEOUT)
                    .then(|| value.map(str::to_owned))
                    .flatten()
            })
        };

        assert_eq!(with(Some("900")), Ok(Duration::from_secs(900)));
        for bad in [
            None,
            Some(""),
            Some("0"),
            Some("-5"),
            Some("1.5"),
            Some("soon"),
            Some("18446744073709551615"),
        ] {
            assert!(with(bad).is_err(), "{bad:?}");
        }
    }

    async fn refused_for_image(observed: &str) {
        let fixture = Fixture::new();
        *fixture.docker.inspected.lock().unwrap() = Some(observed.to_owned());
        let runner = FakeRunner::new(Behavior::WriteRecord);

        let error = fixture
            .run("n1", Kind::Timing, &runner, &[])
            .await
            .unwrap_err();

        assert!(!error.is_empty(), "{observed}");
        assert_eq!(runner.spawned(), 0, "{observed} spawned the child");
        assert!(fixture.database.created.lock().unwrap().is_empty());
        assert_eq!(fixture.records_written(), 0);
        assert_eq!(fixture.docker.removed(), [id_of("stube-latency-timing-n1")]);
    }

    #[tokio::test]
    async fn a_container_running_another_image_measures_nothing_and_is_released() {
        refused_for_image(&format!("sha256:{}", "e".repeat(64))).await;
    }

    #[tokio::test]
    async fn an_image_identity_of_another_kind_is_never_silently_equal() {
        refused_for_image(&format!("pgvector/pgvector@sha256:{}", "d".repeat(64))).await;
        refused_for_image(&"d".repeat(64)).await;
    }

    /// A real child under a real limit: only a program of this test's own making.
    mod process {
        use super::*;
        use std::cell::{Cell, RefCell};
        use std::os::unix::process::ExitStatusExt as _;
        use std::sync::mpsc;

        fn runner(script: &str, extra: &str) -> ProcessRunner {
            ProcessRunner {
                program: PathBuf::from("/bin/sh"),
                args: vec![
                    "-c".to_owned(),
                    script.to_owned(),
                    "child".to_owned(),
                    extra.to_owned(),
                ],
            }
        }

        fn alive(pid: &str) -> bool {
            Command::new("kill")
                .args(["-0", pid])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        }

        /// Runs `runner` on its own thread so a runner that never returns fails the test.
        fn run_within(
            runner: ProcessRunner,
            limit: Duration,
        ) -> (Result<ChildOutcome, String>, Duration) {
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let started = Instant::now();
                let outcome = runner.run(&BTreeMap::new(), limit);
                let _ = sender.send((outcome, started.elapsed()));
            });
            receiver
                .recv_timeout(Duration::from_secs(30))
                .expect("the runner returned within its limit")
        }

        fn hanging_pid(
            dir: &Path,
            script: &str,
        ) -> (String, Result<ChildOutcome, String>, Duration) {
            let pidfile = dir.join("pid");
            let (outcome, took) = run_within(
                runner(script, pidfile.to_str().unwrap()),
                Duration::from_millis(500),
            );
            let pid = fs::read_to_string(&pidfile).unwrap().trim().to_owned();
            (pid, outcome, took)
        }

        #[test]
        fn a_hung_child_is_killed_reaped_and_reported_promptly() {
            let dir = tempfile::tempdir().unwrap();
            let mut sibling = Command::new("sleep").arg("120").spawn().unwrap();

            let (pid, outcome, took) = hanging_pid(dir.path(), "echo $$ > \"$1\"; exec sleep 120");

            let error = outcome.unwrap_err();
            let survived = sibling.try_wait().unwrap().is_none();
            let _ = sibling.kill();
            let _ = sibling.wait();
            assert!(error.contains("timed out"), "{error}");
            assert!(took < Duration::from_secs(20), "{took:?}");
            assert!(!alive(&pid), "the child {pid} is still there");
            assert!(survived, "an unrelated process was killed");
        }

        #[test]
        fn a_child_flooding_its_output_cannot_block_the_limit() {
            let dir = tempfile::tempdir().unwrap();

            let (pid, outcome, _) = hanging_pid(
                dir.path(),
                "echo $$ > \"$1\"; head -c 5000000 /dev/zero; exec sleep 120",
            );

            assert!(outcome.unwrap_err().contains("timed out"));
            assert!(!alive(&pid), "the child {pid} is still there");
        }

        #[test]
        fn a_child_that_finishes_in_time_reports_its_status_and_the_end_of_its_output() {
            let ok = run_within(
                runner("echo running 1 test; echo test result: ok. 1 passed", ""),
                Duration::from_secs(20),
            )
            .0
            .unwrap();
            let failed = run_within(runner("echo nope; exit 3", ""), Duration::from_secs(20))
                .0
                .unwrap();

            assert!(ok.success && ok.stdout.contains("1 passed"), "{ok:?}");
            assert!(!failed.success);
        }

        /// The helper below, run as a child of this test with a known marker in its own
        /// environment: this process is the "known parent" of the code under test.
        #[test]
        fn only_the_clean_environment_reaches_the_child() {
            let private = tempfile::tempdir().unwrap();
            let (stdout, stderr) = (private.path().join("out"), private.path().join("err"));
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "outer::tests::process::the_marked_parent_launches_the_runner",
                    "--test-threads=1",
                ])
                .env("STUBE_TEST_MARKER", "present-in-the-parent")
                .env("TZ", "Pacific/Auckland")
                .stdin(Stdio::null())
                .stdout(File::create(&stdout).unwrap())
                .stderr(File::create(&stderr).unwrap())
                .status()
                .unwrap();

            let report = tail(&stdout);
            assert!(status.success(), "the helper failed: {}", tail(&stderr));
            assert!(
                report.contains("test result: ok. 1 passed"),
                "the helper did not run exactly its one test"
            );
        }

        /// Inert unless the test above launches it with the marker; run alone it fails.
        #[test]
        #[ignore = "launched by only_the_clean_environment_reaches_the_child"]
        fn the_marked_parent_launches_the_runner() {
            assert!(
                std::env::var_os("STUBE_TEST_MARKER").is_some(),
                "this helper is launched with a marker by its parent test"
            );
            let mut environment = BTreeMap::new();
            environment.insert("STUBE_LATENCY_ONLY".to_owned(), "exactly-this".to_owned());
            let outcome = runner(
                "env | cut -d= -f1; echo \"value=$STUBE_LATENCY_ONLY\"; echo \"tz=$TZ\"",
                "",
            )
            .run(&environment, Duration::from_secs(20))
            .unwrap();

            let lines: Vec<&str> = outcome.stdout.lines().collect();
            assert!(outcome.success);
            assert!(
                !lines.contains(&"STUBE_TEST_MARKER"),
                "the parent's marker reached the child"
            );
            assert!(lines.contains(&"STUBE_LATENCY_ONLY"));
            assert!(
                lines.contains(&"PATH"),
                "an allowlisted variable is passed on"
            );
            assert!(lines.contains(&"value=exactly-this"));
            assert!(
                lines.contains(&"tz=Pacific/Auckland"),
                "the allowlisted TZ keeps exactly the parent's value"
            );
        }

        fn sentinel_runner(sentinel: &Path) -> ProcessRunner {
            runner("echo spawned > \"$1\"", sentinel.to_str().unwrap())
        }

        #[test]
        fn a_limit_that_cannot_be_a_deadline_spawns_no_child() {
            let dir = tempfile::tempdir().unwrap();
            let sentinel = dir.path().join("spawned");
            for limit in [Duration::ZERO, Duration::MAX, Duration::from_secs(u64::MAX)] {
                let error = sentinel_runner(&sentinel)
                    .run(&BTreeMap::new(), limit)
                    .unwrap_err();

                assert!(!error.is_empty(), "{limit:?}");
                assert!(!sentinel.exists(), "{limit:?} spawned the child");
            }
            let outcome = sentinel_runner(&sentinel)
                .run(&BTreeMap::new(), Duration::from_secs(900))
                .unwrap();
            assert!(outcome.success, "a normal limit still starts the child");
            assert!(sentinel.exists());
        }

        #[tokio::test]
        async fn a_block_with_an_unrepresentable_limit_starts_nothing_and_records_nothing() {
            let fixture = Fixture::new();
            let dir = tempfile::tempdir().unwrap();
            let sentinel = dir.path().join("spawned");

            let error = fixture
                .run_limited(
                    "n1",
                    Kind::Timing,
                    &sentinel_runner(&sentinel),
                    &[],
                    Duration::from_secs(u64::MAX),
                )
                .await
                .unwrap_err();

            assert!(error.contains("deadline"), "{error}");
            assert!(!sentinel.exists());
            assert_eq!(fixture.docker.started(), 0);
            assert_eq!(fixture.records_written(), 0);
        }

        /// A clock that only moves when the supervisor sleeps, so no timing is left to chance.
        struct FakeClock {
            start: Instant,
            elapsed: Cell<Duration>,
            slept: RefCell<Vec<Duration>>,
        }

        impl FakeClock {
            fn new() -> Self {
                Self {
                    start: Instant::now(),
                    elapsed: Cell::new(Duration::ZERO),
                    slept: RefCell::new(Vec::new()),
                }
            }
        }

        impl Clock for FakeClock {
            fn now(&self) -> Instant {
                self.start + self.elapsed.get()
            }
            fn sleep(&self, duration: Duration) {
                self.slept.borrow_mut().push(duration);
                self.elapsed.set(self.elapsed.get() + duration);
            }
        }

        /// Exits once the fake clock has reached `exits_at`.
        struct FakeChild<'a> {
            clock: &'a FakeClock,
            exits_at: Duration,
            fails: bool,
            killed: bool,
            reaped: bool,
        }

        impl Process for FakeChild<'_> {
            fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
                if self.fails {
                    return Err(std::io::Error::other("wait failed"));
                }
                Ok((self.clock.elapsed.get() >= self.exits_at).then(|| ExitStatus::from_raw(0)))
            }
            fn kill(&mut self) {
                self.killed = true;
            }
            fn reap(&mut self) {
                self.reaped = true;
            }
        }

        fn supervised(
            limit_ms: u64,
            exits_at_ms: u64,
            fails: bool,
        ) -> (
            Result<ExitStatus, String>,
            FakeChild<'static>,
            &'static FakeClock,
        ) {
            let clock: &'static FakeClock = Box::leak(Box::new(FakeClock::new()));
            let mut child = FakeChild {
                clock,
                exits_at: Duration::from_millis(exits_at_ms),
                fails,
                killed: false,
                reaped: false,
            };
            let deadline = deadline_after(clock, Duration::from_millis(limit_ms)).unwrap();
            let outcome = supervise(&mut child, deadline, clock);
            (outcome, child, clock)
        }

        #[test]
        fn a_deadline_exists_only_for_a_limit_that_is_positive_and_representable() {
            let clock = FakeClock::new();

            assert!(deadline_after(&clock, Duration::ZERO).is_err());
            assert!(deadline_after(&clock, Duration::MAX).is_err());
            assert_eq!(
                deadline_after(&clock, Duration::from_millis(5)).unwrap(),
                clock.now() + Duration::from_millis(5)
            );
        }

        #[test]
        fn an_exit_is_evidence_only_when_observed_before_the_deadline() {
            // A 95 ms limit polled every 10 ms is looked at on 0, 10, ..., 90 and then, the
            // last sleep being clipped, exactly at 95: the deadline.
            let (before, child, _) = supervised(95, 90, false);
            assert!(before.is_ok(), "an exit seen at 90 ms of 95 ms is accepted");
            assert!(!child.killed && !child.reaped);

            let (at, child, clock) = supervised(95, 91, false);
            assert!(
                at.unwrap_err().contains("after its limit"),
                "an exit first seen exactly at the deadline is not evidence"
            );
            assert_eq!(clock.elapsed.get(), Duration::from_millis(95));
            assert!(!child.killed, "an exited child needs no kill");

            let (late, _, _) = supervised(95, 10_000, false);
            assert!(late.unwrap_err().contains("timed out"));
        }

        #[test]
        fn a_poll_never_sleeps_past_the_deadline() {
            let (outcome, child, clock) = supervised(95, 10_000, false);

            assert!(outcome.is_err());
            assert_eq!(clock.elapsed.get(), Duration::from_millis(95));
            let slept = clock.slept.borrow();
            assert_eq!(
                slept.last(),
                Some(&Duration::from_millis(5)),
                "the last sleep is clipped"
            );
            assert!(slept.iter().all(|nap| *nap <= POLL));
            assert!(
                child.killed && child.reaped,
                "an expired child is killed and reaped"
            );
        }

        #[test]
        fn a_failed_wait_kills_and_reaps_only_that_child() {
            let (outcome, child, _) = supervised(95, 0, true);

            assert!(outcome.unwrap_err().contains("cannot wait"));
            assert!(child.killed && child.reaped);
        }
    }

    #[test]
    fn a_gate_missing_either_directory_fails_and_writes_no_verdict() {
        let records = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        write_all_records(records.path(), |_| 1_000);
        let (records_path, out_path) = (
            records.path().to_str().unwrap().to_owned(),
            out.path().join("report").to_str().unwrap().to_owned(),
        );
        let only = |name: &'static str, value: String| {
            move |asked: &str| (asked == name).then(|| value.clone())
        };

        let first_only = gate_with(&only(RECORD_DIR, records_path.clone()));
        let second_only = gate_with(&only(OUT_DIR, records_path.clone()));
        let neither = gate_with(&|_| None);
        let empty = gate_with(&|_| Some(String::new()));

        for (label, outcome) in [
            ("records only", first_only),
            ("out only", second_only),
            ("neither", neither),
            ("empty", empty),
        ] {
            assert!(outcome.is_err(), "{label} produced a verdict");
        }
        assert_eq!(
            fs::read_dir(out.path()).unwrap().count(),
            0,
            "a report appeared"
        );
        let proofs = tempfile::tempdir().unwrap();
        write_all_proofs(proofs.path(), records.path());
        let proofs_path = proofs.path().to_str().unwrap().to_owned();
        let without_proofs = gate_with(&|name| match name {
            RECORD_DIR => Some(records_path.clone()),
            OUT_DIR => Some(out_path.clone()),
            _ => None,
        });
        assert!(without_proofs.unwrap_err().contains(PROOF_DIR));
        let all = gate_with(&|name| match name {
            RECORD_DIR => Some(records_path.clone()),
            PROOF_DIR => Some(proofs_path.clone()),
            OUT_DIR => Some(out_path.clone()),
            _ => None,
        });
        assert!(all.unwrap().passed());
    }

    /// One proof record per build and scenario the timing records in `records` cover.
    fn write_all_proofs(dir: &Path, records: &Path) {
        for timing in load_records(records).unwrap() {
            let name = format!(
                "{}-{}.json",
                format!("{:?}", timing.build).to_lowercase(),
                timing.scenario
            );
            let proof = crate::proof::tests::proof_of(&timing);
            if !dir.join(&name).exists() {
                write_record_as(&dir.join(name), &proof.nonce, &proof).unwrap();
            }
        }
    }

    #[test]
    fn a_block_whose_proof_is_missing_or_not_its_own_is_not_a_gate() {
        let records = tempfile::tempdir().unwrap();
        let proofs = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        write_all_records(records.path(), |_| 1_000);
        write_all_proofs(proofs.path(), records.path());
        let gate = || aggregate_proved(records.path(), proofs.path(), &out.path().join("report"));
        assert!(gate().unwrap().passed());
        let out_entries = || fs::read_dir(out.path()).unwrap().count();
        assert_eq!(out_entries(), 1);
        fs::remove_dir_all(out.path().join("report")).unwrap();

        fs::remove_file(proofs.path().join("candidate-lexical.json")).unwrap();
        assert!(gate().unwrap_err().contains("has no proof"));
        write_all_proofs(proofs.path(), records.path());
        let tampered = proofs.path().join("baseline-hybrid-exact.json");
        let mut proof: ProofRecord = serde_json::from_slice(&fs::read(&tampered).unwrap()).unwrap();
        proof.revision = "f".repeat(40);
        fs::remove_file(&tampered).unwrap();
        write_record_as(&tampered, &proof.nonce, &proof).unwrap();
        assert!(gate().unwrap_err().contains("timed revision"));
        fs::write(proofs.path().join("stray.json"), "{}").unwrap();
        assert!(gate().unwrap_err().contains("is not a proof record"));
        assert_eq!(out_entries(), 0, "no report was written");
    }
}
