//! The proof child's record, its guard and what the outer test expects of the log (task 2.7,
//! proof steps 1 to 5). The child holds no container handle and reads no log: it records only
//! its own facts, and [`expectations`] turns them into what each logged plan must show.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::child::{DATABASE_URL, bound_inputs};
use crate::plan::{Expect, Statement};
use crate::preflight::{CONNECTION_ENVIRONMENT, Connection, ServerFacts, parse_connection};
use crate::record::{Build, Input};
use crate::seed::DEPTH;
use crate::stats::{QUERIES, Scenario};

/// Set by the outer proof test to the run's nonce; without it the proof child fails.
pub(crate) const PROOF_CHILD: &str = "STUBE_LATENCY_PROOF_CHILD";
/// The fresh file the outer test chose for the child's record.
pub(crate) const PROOF_RECORD: &str = "STUBE_LATENCY_PROOF_RECORD";
/// Timing-run variables, which a proof child must never see.
const TIMING_VARIABLES: [&str; 2] = ["STUBE_LATENCY_TIMING_CHILD", "STUBE_LATENCY_TIMING_RECORD"];

/// The bound `LIMIT` of a build: 200 on `main`, `200 + budget` (800 at the default) on the
/// candidate.
pub(crate) fn bound_of(build: Build) -> u64 {
    match build {
        Build::Baseline => 200,
        Build::Candidate => DEPTH as u64,
    }
}

/// One marked search request and the harness's own counts for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProofRequest {
    /// The query ordinal, `term00` to `term19`.
    pub(crate) query: usize,
    /// The unique never-seeded token the lexical text carries (`zq...`).
    pub(crate) token: String,
    /// The embedder call ordinal written into the vector, for hybrid requests.
    pub(crate) ordinal: Option<u16>,
    /// The visible documents of the caller, from the harness's own count of the explicit
    /// listing (never from logged parameters, which may be truncated).
    pub(crate) visible: u64,
    /// Visible documents matching the query's term.
    pub(crate) lexical_matches: u64,
    /// Visible embeddings within `max_distance` of the marked vector sent, by brute force
    /// (hybrid only).
    pub(crate) within_distance: Option<u64>,
    /// Items the HTTP response returned.
    pub(crate) returned: u64,
}

/// The completion record of one proof child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProofRecord {
    pub(crate) nonce: String,
    pub(crate) build: Build,
    pub(crate) scenario: String,
    pub(crate) revision: String,
    pub(crate) tree: String,
    pub(crate) inputs: BTreeMap<String, Input>,
    /// What the child observed of its server before the first request.
    pub(crate) server: ServerFacts,
    pub(crate) requests: Vec<ProofRequest>,
}

/// What one proof child has been told to prove.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProofRun {
    pub(crate) nonce: String,
    pub(crate) build: Build,
    pub(crate) scenario: Scenario,
    pub(crate) revision: String,
    pub(crate) tree: String,
    pub(crate) record_path: PathBuf,
    pub(crate) inputs: BTreeMap<String, Input>,
    pub(crate) connection: Connection,
}

/// Reads the proof child's instructions; anything missing or inconsistent is an error before
/// any fixture, database or record exists, so run alone the child fails and passes nothing.
pub(crate) fn configure_proof(get: &dyn Fn(&str) -> Option<String>) -> Result<ProofRun, String> {
    let nonce = get(PROOF_CHILD).ok_or_else(|| {
        format!("{PROOF_CHILD} is not set: this is the proof child of the outer proof test")
    })?;
    if nonce.trim().is_empty() {
        return Err(format!("{PROOF_CHILD} is blank"));
    }
    if let Some(name) = TIMING_VARIABLES
        .into_iter()
        .find(|name| get(name).is_some())
    {
        return Err(format!(
            "{name} is set: a proof child never sees timing variables"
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
    Ok(ProofRun {
        nonce,
        build,
        scenario,
        revision: need("STUBE_LATENCY_REVISION")?,
        tree: need("STUBE_LATENCY_TREE")?,
        record_path: PathBuf::from(need(PROOF_RECORD)?),
        inputs: bound_inputs(get)?,
        connection,
    })
}

/// The server the proof child may start on: the one this run's own proof container started,
/// carrying exactly the run's nonce in `stube.latency_proof` and loading `auto_explain`.
pub(crate) fn verify_proof_server(run: &ProofRun, facts: &ServerFacts) -> Result<(), String> {
    if facts.proof_setting.as_deref() != Some(run.nonce.as_str()) {
        return Err(
            "stube.latency_proof is not this run's nonce: not this run's container".to_owned(),
        );
    }
    if !facts.session_preload_libraries.contains("auto_explain") {
        return Err("auto_explain is not preloaded on the proof server".to_owned());
    }
    Ok(())
}

/// Checks a record against the run and the procedure: this run's identity, one request per
/// fixed query with unique markers, the depth every measured list needs, and the hybrid
/// fields exactly when the scenario is hybrid.
pub(crate) fn check_record(record: &ProofRecord, run: &ProofRun) -> Result<(), String> {
    let same = [
        ("nonce", record.nonce == run.nonce),
        ("build", record.build == run.build),
        ("scenario", record.scenario == run.scenario.name()),
        ("revision", record.revision == run.revision),
        ("tree", record.tree == run.tree),
        ("inputs", record.inputs == run.inputs),
    ];
    if let Some((field, _)) = same.iter().find(|(_, ok)| !ok) {
        return Err(format!("the proof record's {field} is not this run's"));
    }
    if record.requests.len() != QUERIES
        || record
            .requests
            .iter()
            .enumerate()
            .any(|(q, request)| request.query != q)
    {
        return Err(format!(
            "the proof record is not one request per query 0 to {}",
            QUERIES - 1
        ));
    }
    let hybrid = run.scenario != Scenario::Lexical;
    let mut tokens = std::collections::BTreeSet::new();
    let mut ordinals = std::collections::BTreeSet::new();
    for request in &record.requests {
        let at = format!("query {}", request.query);
        if !request.token.starts_with("zq") || !tokens.insert(request.token.as_str()) {
            return Err(format!("{at}: the lexical token is missing or reused"));
        }
        if request.ordinal.is_some() != hybrid || request.within_distance.is_some() != hybrid {
            return Err(format!(
                "{at}: hybrid fields are present exactly for hybrid scenarios"
            ));
        }
        if let Some(ordinal) = request.ordinal
            && !ordinals.insert(ordinal)
        {
            return Err(format!("{at}: the embedder ordinal {ordinal} is reused"));
        }
        let depth = DEPTH as u64;
        if request.lexical_matches < depth || request.visible < depth {
            return Err(format!(
                "{at}: fewer than {depth} lexical matches or visible documents"
            ));
        }
        if request.within_distance.is_some_and(|within| within < depth) {
            return Err(format!(
                "{at}: fewer than {depth} candidates within max_distance"
            ));
        }
        if request.returned == 0 {
            return Err(format!("{at}: the response returned nothing"));
        }
    }
    Ok(())
}

/// What each logged plan of this record must show, for [`crate::plan::bind`].
pub(crate) fn expectations(record: &ProofRecord, run: &ProofRun) -> Result<Vec<Expect>, String> {
    check_record(record, run)?;
    let bound = bound_of(run.build);
    let hnsw = run.scenario == Scenario::HybridHnsw;
    let mut expected = Vec::new();
    for request in &record.requests {
        expected.push(Expect {
            statement: Statement::Lexical,
            marker: request.token.clone(),
            bound,
            limit_rows: bound.min(request.lexical_matches),
            filtered_rows: None,
            hnsw: false,
        });
        if let (Some(ordinal), Some(within)) = (request.ordinal, request.within_distance) {
            expected.push(Expect {
                statement: Statement::Semantic,
                marker: ordinal.to_string(),
                bound,
                limit_rows: bound.min(request.visible),
                filtered_rows: (!hnsw).then(|| bound.min(within)),
                hnsw,
            });
        }
    }
    Ok(expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";

    fn environment(overrides: &[(&str, Option<&str>)]) -> BTreeMap<String, String> {
        let digest = format!("sha256:{}", "d".repeat(64));
        let mut vars: BTreeMap<String, String> = [
            (PROOF_CHILD, "n1"),
            (
                DATABASE_URL,
                "postgres://user:secret@127.0.0.1:5555/postgres",
            ),
            (PROOF_RECORD, "/tmp/records/proof.json"),
            ("STUBE_LATENCY_BUILD", "candidate"),
            ("STUBE_LATENCY_SCENARIO", "hybrid-exact"),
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

    fn configured(overrides: &[(&str, Option<&str>)]) -> Result<ProofRun, String> {
        let vars = environment(overrides);
        configure_proof(&|name| vars.get(name).cloned())
    }

    #[test]
    fn the_proof_child_alone_or_with_a_wrong_environment_fails_with_a_reason() {
        let run = configured(&[]).unwrap();
        assert_eq!(run.connection.port, 5555);
        assert_eq!(run.record_path, PathBuf::from("/tmp/records/proof.json"));
        let cases: [(&str, Option<&str>, &str); 8] = [
            (PROOF_CHILD, None, "is not set"),
            (PROOF_CHILD, Some(" "), "is blank"),
            (
                "STUBE_LATENCY_TIMING_CHILD",
                Some("n"),
                "never sees timing variables",
            ),
            (DATABASE_URL, None, "STUBE_TEST_DATABASE_URL is not set"),
            (
                DATABASE_URL,
                Some("postgres://u:p@evil.example/postgres"),
                "loopback",
            ),
            (PROOF_RECORD, None, "STUBE_LATENCY_PROOF_RECORD is not set"),
            ("PGHOST", Some("evil.example"), "overrides the connection"),
            ("STUBE_LATENCY_SCENARIO", Some("nope"), "unknown scenario"),
        ];
        for (name, value, expected) in cases {
            let error = configured(&[(name, value)]).unwrap_err();

            assert!(error.contains(expected), "{name}: {error}");
            assert!(!error.contains("secret"), "the URL leaked: {error}");
        }
    }

    fn server(nonce: &str) -> ServerFacts {
        ServerFacts {
            nonce_database_listed: false,
            shared_preload_libraries: String::new(),
            session_preload_libraries: "auto_explain".to_owned(),
            auto_explain_setting: Some("0".to_owned()),
            proof_setting: Some(nonce.to_owned()),
        }
    }

    #[test]
    fn only_this_runs_proof_container_is_accepted() {
        let run = configured(&[]).unwrap();
        assert!(verify_proof_server(&run, &server("n1")).is_ok());

        for (label, facts) in [
            ("another nonce", server("n2")),
            ("empty marker", server("")),
            (
                "no marker",
                ServerFacts {
                    proof_setting: None,
                    ..server("n1")
                },
            ),
            (
                "no auto_explain",
                ServerFacts {
                    session_preload_libraries: String::new(),
                    ..server("n1")
                },
            ),
        ] {
            assert!(verify_proof_server(&run, &facts).is_err(), "{label}");
        }
    }

    fn record_for(run: &ProofRun) -> ProofRecord {
        let hybrid = run.scenario != Scenario::Lexical;
        ProofRecord {
            nonce: run.nonce.clone(),
            build: run.build,
            scenario: run.scenario.name().to_owned(),
            revision: run.revision.clone(),
            tree: run.tree.clone(),
            inputs: run.inputs.clone(),
            server: server(&run.nonce),
            requests: (0..QUERIES)
                .map(|q| ProofRequest {
                    query: q,
                    token: format!("zq{q:02}abc"),
                    ordinal: hybrid.then(|| u16::try_from(q).unwrap()),
                    visible: 2_000,
                    lexical_matches: 900,
                    within_distance: hybrid.then_some(850),
                    returned: 20,
                })
                .collect(),
        }
    }

    type Change = (&'static str, fn(&mut ProofRecord));

    #[test]
    fn a_record_that_is_not_this_runs_or_not_complete_is_refused() {
        let run = configured(&[]).unwrap();
        assert!(check_record(&record_for(&run), &run).is_ok());
        let cases: [Change; 14] = [
            ("nonce", |r| r.nonce = "x".to_owned()),
            ("build", |r| r.build = Build::Baseline),
            ("scenario", |r| r.scenario = "lexical".to_owned()),
            ("revision", |r| r.revision = "1".repeat(40)),
            ("tree", |r| r.tree = "2".repeat(40)),
            ("inputs", |r| {
                r.inputs.remove("seed");
            }),
            ("a missing request", |r| {
                r.requests.pop();
            }),
            ("a misplaced query", |r| r.requests[3].query = 4),
            ("a reused token", |r| {
                r.requests[1].token = r.requests[0].token.clone();
            }),
            ("a token not from the harness", |r| {
                r.requests[0].token = "plain".to_owned();
            }),
            ("a reused ordinal", |r| {
                r.requests[1].ordinal = r.requests[0].ordinal;
            }),
            ("too few matches", |r| r.requests[2].lexical_matches = 799),
            ("too few candidates", |r| {
                r.requests[2].within_distance = Some(799);
            }),
            ("nothing returned", |r| r.requests[2].returned = 0),
        ];
        for (name, change) in cases {
            let mut record = record_for(&run);
            change(&mut record);

            assert!(check_record(&record, &run).is_err(), "{name}");
        }
        let mut lexical_with_vector = record_for(&run);
        let lexical = configured(&[("STUBE_LATENCY_SCENARIO", Some("lexical"))]).unwrap();
        lexical_with_vector.scenario = "lexical".to_owned();
        assert!(check_record(&lexical_with_vector, &lexical).is_err());
    }

    #[test]
    fn the_expectations_follow_the_build_the_scenario_and_the_harnesss_own_counts() {
        let exact = configured(&[]).unwrap();
        let expected = expectations(&record_for(&exact), &exact).unwrap();
        assert_eq!(expected.len(), 2 * QUERIES);
        assert_eq!(
            expected[0],
            Expect {
                statement: Statement::Lexical,
                marker: "zq00abc".to_owned(),
                bound: 800,
                limit_rows: 800,
                filtered_rows: None,
                hnsw: false,
            }
        );
        assert_eq!(
            expected[1],
            Expect {
                statement: Statement::Semantic,
                marker: "0".to_owned(),
                bound: 800,
                limit_rows: 800,
                filtered_rows: Some(800),
                hnsw: false,
            }
        );

        let baseline = configured(&[("STUBE_LATENCY_BUILD", Some("baseline"))]).unwrap();
        let on_main = expectations(&record_for(&baseline), &baseline).unwrap();
        assert!(
            on_main
                .iter()
                .all(|e| e.bound == 200 && e.limit_rows == 200)
        );
        assert!(
            on_main
                .iter()
                .all(|e| e.filtered_rows.is_none_or(|rows| rows == 200))
        );

        let hnsw = configured(&[("STUBE_LATENCY_SCENARIO", Some("hybrid-hnsw"))]).unwrap();
        let on_hnsw = expectations(&record_for(&hnsw), &hnsw).unwrap();
        assert!(
            on_hnsw
                .iter()
                .filter(|e| e.statement == Statement::Semantic)
                .all(|e| e.hnsw && e.filtered_rows.is_none())
        );

        let lexical = configured(&[("STUBE_LATENCY_SCENARIO", Some("lexical"))]).unwrap();
        let only = expectations(&record_for(&lexical), &lexical).unwrap();
        assert_eq!(only.len(), QUERIES);
        assert!(only.iter().all(|e| e.statement == Statement::Lexical));

        let mut short = record_for(&exact);
        short.requests[0].lexical_matches = 810;
        short.requests[0].within_distance = Some(805);
        let tuned = expectations(&short, &exact).unwrap();
        assert_eq!(
            (tuned[0].limit_rows, tuned[1].filtered_rows),
            (800, Some(800))
        );
    }
}
