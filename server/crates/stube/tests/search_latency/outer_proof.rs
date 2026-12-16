//! The outer proof test (task 2.7, proof steps 1 to 5): one proof run of one scenario on one
//! build, on a container of its own that logs every plan, and the binding of that log to the
//! proof child's record. It makes no measurement: it times nothing and thresholds nothing.
//!
//! Order of events: the run's bound inputs and the container it would start are verified
//! first, and only then does the container start; once the server is up its real settings are
//! verified again, then the child is spawned. After a successful child the whole log is read
//! and every logged plan is bound to the record and back. A failed check at any point writes
//! no record. The container is removed by its own id on every path.

use std::path::PathBuf;
use std::sync::Arc;

use crate::child::{BIND_PREFIX, DATABASE_URL, write_record_as};
use crate::container::Container;
use crate::docker::{Kind, run_args};
use crate::outer::{
    Block, ChildOutcome, ChildRunner, Postgres, ProcessRunner, SystemClock, child_timeout,
    deadline_after, pass_environment, planned_facts,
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
    let _ = (outcome, run, observed);
    Err("not implemented".to_owned())
}

/// Binds every plan in `log` to `record` and back; any gap is "not recorded".
pub(crate) fn bind_log(record: &ProofRecord, run: &ProofRun, log: &str) -> Result<(), String> {
    let _ = (record, run, log);
    Err("not implemented".to_owned())
}

/// Verifies, starts the proof container, verifies the live server, runs the child, accepts its
/// record and binds the log to it. Returns the accepted record.
pub(crate) async fn run_proof_block(
    block: &Block<'_>,
    outer: &dyn Fn(&str) -> Option<String>,
) -> Result<ProofRecord, String> {
    let _ = (block, outer);
    Err("not implemented".to_owned())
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
    let _ = get;
    Err("not implemented".to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;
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
                        "$1 = '{{a,b}}', $2 = 'simple', $3 = 'term05 or {}', $8 = '{}'",
                        want.marker, want.bound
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

    enum Behavior {
        /// Writes the record of the run, changed by the given function.
        Record(fn(&mut ProofRecord)),
        Fail,
        TimeOut,
        /// Exits 0 having run no test, as a wrong `--exact` name does.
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
                Behavior::Fail => Ok(ChildOutcome {
                    success: false,
                    stdout: String::new(),
                }),
                Behavior::NoTest => Ok(passed(
                    "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored\n",
                )),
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
            let block = Block {
                docker: self.docker.clone(),
                database: &self.database,
                runner,
                kind,
                nonce: "n1",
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
        let cases: [(&str, fn(&mut ProofRecord)); 4] = [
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
        }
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

        let rig = Rig::new();
        let runner = FakeRunner::new(Behavior::Record(|_| {}));
        let no_dir =
            |name: &str| (name != PROOF_DIR).then(|| outer_env(rig.dir.path(), &[])[name].clone());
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
}
