//! The outer proof test (task 2.7, proof steps 1 to 5): one proof run of one scenario on one
//! build, on a container of its own that logs every plan, and the binding of that log to the
//! proof child's record. It makes no measurement: it times nothing and thresholds nothing.
//!
//! Order of events: the run's bound inputs and the container it would start are verified
//! first, and only then does the container start; once the server is up its real settings are
//! verified again, then the child is spawned. After a successful child the whole log is read
//! and every logged plan is bound to the record and back. A failed check at any point writes
//! no record. The container is removed by its own id on every path.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::child::{DATABASE_URL, write_record_as};
use crate::container::Container;
use crate::docker::Kind;
use crate::outer::{
    Block, ChildOutcome, Postgres, ProcessRunner, SystemClock, child_timeout, deadline_after,
    pass_environment, ran_one_passing_test,
};
use crate::plan::{bind, extract_plans};
use crate::preflight::ServerFacts;
use crate::proof::{
    PROOF_CHILD, PROOF_RECORD, ProofRecord, ProofRun, check_record, configure_proof, expectations,
    verify_proof_server,
};
use crate::record::{Build, Input};

/// The directory proof records are written into; never the timing record directory, which
/// the gate reads as timing records.
pub(crate) const PROOF_DIR: &str = "STUBE_LATENCY_PROOF_DIR";

/// The identity a proof child is told: the block, never a timing sequence.
const PROOF_IDENTITY: [&str; 4] = [
    "STUBE_LATENCY_BUILD",
    "STUBE_LATENCY_SCENARIO",
    "STUBE_LATENCY_REVISION",
    "STUBE_LATENCY_TREE",
];

/// Accepts the child's work only if it exited 0, ran exactly one test that passed, and left a
/// complete record of exactly this run whose server facts are the ones the outer test read.
pub(crate) fn accept_proof_child(
    outcome: &ChildOutcome,
    run: &ProofRun,
    observed: &ServerFacts,
) -> Result<ProofRecord, String> {
    if !outcome.success {
        return Err("the proof child failed".to_owned());
    }
    if !ran_one_passing_test(&outcome.stdout) {
        return Err("the proof child did not run exactly one passing test".to_owned());
    }
    let bytes =
        fs::read(&run.record_path).map_err(|_| "the proof child left no record".to_owned())?;
    let record: ProofRecord = serde_json::from_slice(&bytes)
        .map_err(|_| "the proof record is not readable".to_owned())?;
    check_record(&record, run)?;
    if record.server != *observed {
        return Err("the proof record's server is not the server the outer test read".to_owned());
    }
    Ok(record)
}

/// Binds every plan in `log` to `record` and back; any gap is "not recorded".
pub(crate) fn bind_log(record: &ProofRecord, run: &ProofRun, log: &str) -> Result<(), String> {
    bind(&extract_plans(log)?, &expectations(record, run)?)
}

/// Verifies, starts the proof container, verifies the live server, runs the child, accepts its
/// record and binds the log to it. Returns the accepted record.
pub(crate) async fn run_proof_block(
    block: &Block<'_>,
    outer: &dyn Fn(&str) -> Option<String>,
) -> Result<ProofRecord, String> {
    if block.kind != Kind::Proof {
        return Err("a proof run needs a proof container".to_owned());
    }
    if block.nonce.is_empty() || !block.nonce.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("the nonce is not alphanumeric".to_owned());
    }
    let proof_dir =
        PathBuf::from(outer(PROOF_DIR).ok_or_else(|| format!("{PROOF_DIR} is not set"))?);
    // The child's record is a fresh file in a private directory the run owns; only an
    // accepted, bound record is written on into the proof directory.
    let private = tempfile::tempdir().map_err(|_| "cannot create the private directory")?;
    let mut environment = pass_environment(outer, &PROOF_IDENTITY)?;
    environment.insert(PROOF_CHILD.to_owned(), block.nonce.to_owned());
    environment.insert(
        PROOF_RECORD.to_owned(),
        private
            .path()
            .join("record.json")
            .to_string_lossy()
            .into_owned(),
    );

    // Before any container: the run as it is planned, which a proof child would refuse
    // before it touches a database.
    let mut planned = environment.clone();
    planned.insert(
        DATABASE_URL.to_owned(),
        "postgres://postgres:postgres@127.0.0.1:5432/postgres".to_owned(),
    );
    let run = configure_proof(&|name| planned.get(name).cloned())?;
    deadline_after(&SystemClock, block.child_timeout)?;

    let container = Container::start(
        Arc::clone(&block.docker),
        block.kind,
        block.nonce,
        block.image,
    )?;
    container.wait_ready(block.ready_attempts, block.ready_interval)?;
    // The image the container really runs is the bound one, before anything is proved.
    let observed_image = container.image_digest()?;
    match run.inputs.get("image_digest") {
        Some(Input::Value(bound)) if *bound == observed_image => {}
        _ => return Err("the container does not run the bound image".to_owned()),
    }
    let admin_url = container.url("postgres")?;
    let facts = block.database.facts(&admin_url, block.nonce).await?;
    verify_proof_server(&run, &facts)?;

    environment.insert(DATABASE_URL.to_owned(), admin_url);
    let outcome = block.runner.run(&environment, block.child_timeout)?;
    let record = accept_proof_child(&outcome, &run, &facts)?;
    bind_log(&record, &run, &container.logs()?)?;
    let build = match run.build {
        Build::Baseline => "baseline",
        Build::Candidate => "candidate",
    };
    write_record_as(
        &proof_dir.join(format!("{build}-{}.json", run.scenario.name())),
        block.nonce,
        &record,
    )?;
    Ok(record)
}

/// Runs the proof block named by the process environment; `None` when no block is named, so
/// a stray `--ignored` run does nothing.
pub(crate) async fn proof_from_environment() -> Result<Option<ProofRecord>, String> {
    proof_with(&|name| std::env::var(name).ok()).await
}

/// [`proof_from_environment`] over `get`.
pub(crate) async fn proof_with(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<ProofRecord>, String> {
    if get("STUBE_LATENCY_BUILD").is_none() {
        return Ok(None);
    }
    let image = crate::docker::current_image().ok_or("stube-db names no pgvector image")?;
    if get("STUBE_LATENCY_BIND_IMAGE_TAG").as_deref() != Some(image.as_str()) {
        return Err("the recorded image tag is not the image that will run".to_owned());
    }
    let child_timeout = child_timeout(get)?;
    let runner = ProcessRunner::for_test("search_latency_proof_child")?;
    let nonce = crate::docker::new_nonce();
    let block = Block {
        docker: Arc::new(crate::container::Cli),
        database: &Postgres,
        runner: &runner,
        kind: Kind::Proof,
        nonce: &nonce,
        image: &image,
        debug_assertions: cfg!(debug_assertions),
        ready_attempts: 60,
        ready_interval: Duration::from_secs(1),
        child_timeout,
    };
    run_proof_block(&block, get).await.map(Some)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;
    use crate::child::BIND_PREFIX;
    use crate::outer::ChildRunner;
    use crate::outer::tests::{FakeDatabase, FakeDocker, IMAGE, ONE_PASSED};
    use crate::plan::tests::{LEXICAL, SEMANTIC, entry, lexical_plan, semantic_plan, vector};
    use crate::plan::{Expect, Statement};
    use crate::proof::tests::{configured, environment, record_for, server};

    const LIMIT: Duration = Duration::from_secs(7);

    /// What the outer proof test is given: the child's own environment less what the outer test
    /// itself adds, and the proof directory.
    fn outer_env(dir: &Path, overrides: &[(&str, &str)]) -> BTreeMap<String, String> {
        let mut vars = environment(&[
            (PROOF_CHILD, None),
            (PROOF_RECORD, None),
            (DATABASE_URL, None),
        ]);
        vars.insert(PROOF_DIR.to_owned(), dir.to_str().unwrap().to_owned());
        for (key, value) in overrides {
            vars.insert((*key).to_owned(), (*value).to_owned());
        }
        vars
    }

    /// The log a faithful run of `expected` leaves: one plan per expectation.
    fn log_for(expected: &[Expect]) -> String {
        expected
            .iter()
            .map(|want| match want.statement {
                Statement::Lexical => entry(
                    LEXICAL,
                    &format!(
                        "$1 = '{{a,b}}', $2 = 'simple', $3 = '{}', $8 = '{}'",
                        want.marker
                            .strip_prefix(crate::plan::PLAIN_PREFIX)
                            .map_or_else(|| format!("term05 or {}", want.marker), str::to_owned),
                        want.bound
                    ),
                    &lexical_plan(want.limit_rows),
                ),
                Statement::Semantic => entry(
                    SEMANTIC,
                    &format!(
                        "$3 = '{}', $4 = '{{a,b}}', $9 = '0.3', $10 = '{}'",
                        vector(want.marker.parse().unwrap()),
                        want.bound
                    ),
                    &semantic_plan(
                        want.limit_rows,
                        want.filtered_rows.unwrap_or(want.limit_rows),
                        want.hnsw,
                    ),
                ),
            })
            .collect()
    }

    /// The record of the run these tests configure, and the expectations it implies.
    fn template() -> (ProofRecord, Vec<Expect>) {
        let run = configured(&[]).unwrap();
        let record = record_for(&run);
        let expected = expectations(&record, &run).unwrap();
        (record, expected)
    }

    /// A change a fake child makes to its record before it writes it.
    type Change = fn(&mut ProofRecord);

    enum Behavior {
        /// Writes the record of the run, changed by the given function.
        Record(Change),
        /// Leaves a faithful record and a passing test line, yet exits non-zero.
        Fail,
        TimeOut,
        /// Exits 0 having run no test, as a wrong `--exact` name does, yet leaves a faithful
        /// record: only libtest's own count can refuse it.
        NoTest,
        /// Exits 0 with one passed test but leaves no record.
        NoRecord,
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

    impl ChildRunner for FakeRunner {
        fn run(
            &self,
            environment: &BTreeMap<String, String>,
            _: Duration,
        ) -> Result<ChildOutcome, String> {
            *self.spawned.lock().unwrap() += 1;
            self.seen.lock().unwrap().push(environment.clone());
            let passed = |stdout: &str| ChildOutcome {
                success: true,
                stdout: stdout.to_owned(),
            };
            match &self.behavior {
                Behavior::TimeOut => Err("the timing child timed out and was killed".to_owned()),
                Behavior::Fail => {
                    let get = |name: &str| environment.get(name).cloned();
                    let run = configure_proof(&get).unwrap();
                    write_record_as(&run.record_path, &run.nonce, &record_for(&run)).unwrap();
                    Ok(ChildOutcome {
                        success: false,
                        stdout: ONE_PASSED.to_owned(),
                    })
                }
                Behavior::NoTest => {
                    let get = |name: &str| environment.get(name).cloned();
                    let run = configure_proof(&get).unwrap();
                    write_record_as(&run.record_path, &run.nonce, &record_for(&run)).unwrap();
                    Ok(passed(
                        "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored\n",
                    ))
                }
                Behavior::NoRecord => Ok(passed(ONE_PASSED)),
                Behavior::Record(change) => {
                    let get = |name: &str| environment.get(name).cloned();
                    let run = configure_proof(&get).unwrap();
                    let mut record = record_for(&run);
                    change(&mut record);
                    write_record_as(&run.record_path, &run.nonce, &record).unwrap();
                    Ok(passed(ONE_PASSED))
                }
            }
        }
    }

    struct Rig {
        docker: Arc<FakeDocker>,
        database: FakeDatabase,
        dir: tempfile::TempDir,
    }

    impl Rig {
        /// A rig whose container logs exactly what a faithful run leaves.
        fn new() -> Self {
            let (_, expected) = template();
            Self::logging(&log_for(&expected))
        }

        fn logging(log: &str) -> Self {
            let docker = Arc::new(FakeDocker::default());
            *docker.logged.lock().unwrap() = log.to_owned();
            Self {
                docker,
                database: FakeDatabase {
                    facts: server("n1"),
                    created: Mutex::new(Vec::new()),
                },
                dir: tempfile::tempdir().unwrap(),
            }
        }

        async fn run(
            &self,
            kind: Kind,
            runner: &dyn ChildRunner,
            overrides: &[(&str, &str)],
        ) -> Result<ProofRecord, String> {
            self.run_as("n1", kind, runner, overrides).await
        }

        async fn run_as(
            &self,
            nonce: &str,
            kind: Kind,
            runner: &dyn ChildRunner,
            overrides: &[(&str, &str)],
        ) -> Result<ProofRecord, String> {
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
                child_timeout: LIMIT,
            };
            let vars = outer_env(self.dir.path(), overrides);
            run_proof_block(&block, &|name| vars.get(name).cloned()).await
        }

        fn records(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    #[tokio::test]
    async fn a_verified_run_binds_the_log_to_the_record_and_writes_it_once() {
        let rig = Rig::new();
        let runner = FakeRunner::new(Behavior::Record(|_| {}));

        let record = rig.run(Kind::Proof, &runner, &[]).await.unwrap();

        assert_eq!(record.scenario, "hybrid-exact");
        assert_eq!(rig.records(), ["candidate-hybrid-exact.json"]);
        let written: ProofRecord =
            serde_json::from_slice(&fs::read(rig.dir.path().join(&rig.records()[0])).unwrap())
                .unwrap();
        assert_eq!(written, record);
        assert_eq!(runner.spawned(), 1);
        assert_eq!(rig.docker.started(), 1);
        let started = rig.docker.calls.lock().unwrap()[0].clone();
        assert!(started.contains(&"stube.latency_proof=n1".to_owned()));
        assert_eq!(
            rig.docker.removed(),
            [crate::outer::tests::id_of("stube-latency-proof-n1")]
        );
    }

    #[tokio::test]
    async fn a_baseline_run_is_bound_to_its_own_bound_and_named_as_a_baseline() {
        let run = configured(&[("STUBE_LATENCY_BUILD", Some("baseline"))]).unwrap();
        let expected = expectations(&record_for(&run), &run).unwrap();
        assert!(expected.iter().all(|want| want.bound == 200));
        let rig = Rig::logging(&log_for(&expected));
        let runner = FakeRunner::new(Behavior::Record(|_| {}));

        let overrides = [("STUBE_LATENCY_BUILD", "baseline")];
        let record = rig.run(Kind::Proof, &runner, &overrides).await.unwrap();

        assert_eq!(record.build, Build::Baseline);
        assert_eq!(rig.records(), ["baseline-hybrid-exact.json"]);
    }

    #[tokio::test]
    async fn the_child_is_told_the_proof_and_nothing_of_a_timing_run() {
        let rig = Rig::new();
        let runner = FakeRunner::new(Behavior::Record(|_| {}));

        rig.run(Kind::Proof, &runner, &[]).await.unwrap();

        let seen = runner.seen.lock().unwrap()[0].clone();
        assert_eq!(seen[PROOF_CHILD], "n1");
        assert!(seen[DATABASE_URL].starts_with("postgres://postgres:postgres@127.0.0.1:49153/"));
        let record_path = PathBuf::from(&seen[PROOF_RECORD]);
        assert!(!record_path.starts_with(rig.dir.path()), "{record_path:?}");
        for name in seen.keys() {
            let known = PROOF_IDENTITY.contains(&name.as_str())
                || name.starts_with(BIND_PREFIX)
                || [PROOF_CHILD, PROOF_RECORD, DATABASE_URL].contains(&name.as_str());
            assert!(known, "{name} is not told to a proof child");
        }
    }

    #[tokio::test]
    async fn a_child_that_did_not_prove_exactly_one_passing_test_leaves_nothing() {
        let cases: [(&str, Behavior); 5] = [
            ("failed", Behavior::Fail),
            ("timed out", Behavior::TimeOut),
            ("ran no test", Behavior::NoTest),
            ("left no record", Behavior::NoRecord),
            (
                "another nonce",
                Behavior::Record(|record| "another".clone_into(&mut record.nonce)),
            ),
        ];
        for (label, behavior) in cases {
            let rig = Rig::new();
            let runner = FakeRunner::new(behavior);

            let result = rig.run(Kind::Proof, &runner, &[]).await;

            assert!(result.is_err(), "{label}");
            assert!(rig.records().is_empty(), "{label}");
            assert_eq!(rig.docker.removed().len(), 1, "{label}");
        }
    }

    #[tokio::test]
    async fn a_record_that_is_incomplete_or_claims_another_server_is_not_recorded() {
        let cases: [(&str, Change); 4] = [
            ("a missing request", |record| {
                record.requests.pop();
            }),
            ("another build", |record| record.build = Build::Baseline),
            ("a claimed server that is not the observed one", |record| {
                record.server.auto_explain_setting = None;
            }),
            ("an empty listing", |record| record.listing.items = 0),
        ];
        for (label, change) in cases {
            let rig = Rig::new();
            let runner = FakeRunner::new(Behavior::Record(change));

            let result = rig.run(Kind::Proof, &runner, &[]).await;

            assert!(result.is_err(), "{label}");
            assert!(rig.records().is_empty(), "{label}");
            let calls = rig.docker.calls.lock().unwrap();
            assert!(
                calls.iter().all(|call| call[0] != "logs"),
                "{label}: the log is read only for a record that holds"
            );
        }
    }

    #[test]
    fn a_lexical_run_leaves_the_plan_of_each_unmarked_probe_and_none_may_be_missing() {
        let run = configured(&[("STUBE_LATENCY_SCENARIO", Some("lexical"))]).unwrap();
        let record = record_for(&run);
        let expected = expectations(&record, &run).unwrap();
        let (marked, plain): (Vec<Expect>, Vec<Expect>) = expected
            .iter()
            .cloned()
            .partition(|e| !e.marker.starts_with(crate::plan::PLAIN_PREFIX));

        assert_eq!(bind_log(&record, &run, &log_for(&expected)), Ok(()));
        assert!(
            bind_log(&record, &run, &log_for(&marked)).is_err(),
            "no probe plans at all"
        );
        assert!(
            bind_log(&record, &run, &log_for(&expected[1..])).is_err(),
            "one probe plan missing"
        );
        let mut shallow = plain.clone();
        shallow[0].limit_rows -= 160;
        let faulty = [marked, shallow].concat();
        assert!(
            bind_log(&record, &run, &log_for(&faulty)).is_err(),
            "a probe plan with fewer rows than the bound allows"
        );
    }

    #[tokio::test]
    async fn a_log_that_does_not_bind_to_the_record_is_not_recorded() {
        let (_, expected) = template();
        let faithful = log_for(&expected);
        let mut other = expected.clone();
        other[0].marker = "zqotherx00".to_owned();
        let mut shallow = expected.clone();
        shallow[0].limit_rows -= 160;
        let cases: [(&str, String); 6] = [
            ("an empty log", String::new()),
            (
                "a plan nobody recorded",
                format!("{faithful}{}", log_for(&other[..1])),
            ),
            (
                "a request without its lexical plan",
                log_for(&expected[1..]),
            ),
            (
                "a request without its semantic plan",
                log_for(&expected[..expected.len() - 1]),
            ),
            ("fewer rows than the bound allows", log_for(&shallow)),
            (
                "a plan that cannot be read",
                format!("{faithful}LOG:  duration: 1 ms  plan:\n\t{{ truncated"),
            ),
        ];
        for (label, log) in cases {
            let rig = Rig::logging(&log);
            let runner = FakeRunner::new(Behavior::Record(|_| {}));

            let result = rig.run(Kind::Proof, &runner, &[]).await;

            assert!(result.is_err(), "{label}");
            assert!(rig.records().is_empty(), "{label}");
            assert_eq!(runner.spawned(), 1, "{label}");
            assert_eq!(rig.docker.removed().len(), 1, "{label}");
        }
    }

    #[tokio::test]
    async fn nothing_starts_unless_the_block_is_a_proof_block_of_the_bound_image_on_a_proof_server()
    {
        let rig = Rig::new();
        let runner = FakeRunner::new(Behavior::Record(|_| {}));
        assert!(rig.run(Kind::Timing, &runner, &[]).await.is_err());
        assert_eq!(
            rig.docker.started(),
            0,
            "a timing container is never a proof"
        );
        let error = rig
            .run_as("n 1", Kind::Proof, &runner, &[])
            .await
            .unwrap_err();
        assert!(error.contains("alphanumeric"), "{error}");
        assert_eq!(rig.docker.started(), 0);

        let rig = Rig::new();
        let runner = FakeRunner::new(Behavior::Record(|_| {}));
        let vars = outer_env(rig.dir.path(), &[]);
        let no_dir = |name: &str| {
            (name != PROOF_DIR)
                .then(|| vars.get(name).cloned())
                .flatten()
        };
        let block = Block {
            docker: rig.docker.clone(),
            database: &rig.database,
            runner: &runner,
            kind: Kind::Proof,
            nonce: "n1",
            image: IMAGE,
            debug_assertions: false,
            ready_attempts: 3,
            ready_interval: Duration::ZERO,
            child_timeout: LIMIT,
        };
        let error = run_proof_block(&block, &no_dir).await.unwrap_err();
        assert!(error.contains(PROOF_DIR), "{error}");
        assert_eq!(rig.docker.started(), 0);

        let rig = Rig::new();
        *rig.docker.inspected.lock().unwrap() = Some(format!("sha256:{}", "e".repeat(64)));
        let runner = FakeRunner::new(Behavior::Record(|_| {}));
        let error = rig.run(Kind::Proof, &runner, &[]).await.unwrap_err();
        assert!(error.contains("bound image"), "{error}");
        assert_eq!(runner.spawned(), 0);
        assert_eq!(rig.docker.removed().len(), 1);

        let mut wrong_server = Rig::new();
        wrong_server.database.facts.proof_setting = Some("another".to_owned());
        let runner = FakeRunner::new(Behavior::Record(|_| {}));
        assert!(wrong_server.run(Kind::Proof, &runner, &[]).await.is_err());
        assert_eq!(runner.spawned(), 0, "not this run's container");
    }

    #[tokio::test]
    async fn a_record_already_there_is_never_overwritten() {
        let rig = Rig::new();
        let taken = rig.dir.path().join("candidate-hybrid-exact.json");
        fs::write(&taken, "earlier").unwrap();
        let runner = FakeRunner::new(Behavior::Record(|_| {}));

        let result = rig.run(Kind::Proof, &runner, &[]).await;

        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&taken).unwrap(), "earlier");
    }

    #[tokio::test]
    async fn without_a_named_block_nothing_runs() {
        assert!(proof_with(&|_| None).await.unwrap().is_none());
    }

    #[test]
    fn an_exact_arm_run_leaves_a_semantic_plan_for_each_ordering_page() {
        let (record, expected) = template();
        let pages = record.ordering.len();

        assert_eq!(pages, 40);
        assert_eq!(
            bind_log(&record, &configured(&[]).unwrap(), &log_for(&expected)),
            Ok(())
        );
        let run = configured(&[]).unwrap();
        for dropped in [0, pages / 2, pages - 1] {
            let marker = record.ordering[dropped].ordinal.to_string();
            let without: Vec<Expect> = expected
                .iter()
                .filter(|e| !(e.statement == Statement::Semantic && e.marker == marker))
                .cloned()
                .collect();

            assert!(
                bind_log(&record, &run, &log_for(&without)).is_err(),
                "ordering page {dropped} has no plan"
            );
        }
    }
}
