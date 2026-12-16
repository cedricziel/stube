//! The proof child's record, its guard and what the outer test expects of the log (task 2.7,
//! proof steps 1 to 5). The child holds no container handle and reads no log: it records only
//! its own facts, and [`expectations`] turns them into what each logged plan must show.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::child::{DATABASE_URL, bound_inputs};
use crate::fixture::SPACE;
use crate::plan::{Expect, Statement, plain_marker};
use crate::preflight::{CONNECTION_ENVIRONMENT, Connection, ServerFacts, parse_connection};
use crate::record::{Build, Input, TimingRecord};
use crate::seed::{Corpus, DEPTH, EXACT_TOTAL, HNSW_TOTAL, VISIBLE};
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

/// The unmarked form of a lexical request, sent once to the same data and compared with the
/// marked one: the marker must change neither the order nor the scores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LexicalProbe {
    /// The unmarked query text: the term alone.
    pub(crate) text: String,
    /// The unmarked request returned the marked request's ids in the same order.
    pub(crate) same_order: bool,
    /// ... and the same score for each.
    pub(crate) same_scores: bool,
}

/// Items on a page of the semantic-only ordering proof: the most a page holds.
pub(crate) const ORDER_PAGE: usize = 100;
/// Pages followed: the ranked list is capped at 200.
pub(crate) const ORDER_PAGES: usize = 2;

/// One page of the semantic-only ordering proof (scenario (b)): the page's own marked vector
/// and whether the ids it returned are the brute-force ranking's slice for that page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OrderingPage {
    pub(crate) query: usize,
    /// 0 for the first page, 1 for the page the sealed cursor led to.
    pub(crate) page: usize,
    /// The embedder call ordinal written into this page's vector.
    pub(crate) ordinal: u16,
    /// Visible embeddings within `max_distance` of this page's marked vector, by brute force.
    pub(crate) within_distance: u64,
    /// Items the page returned.
    pub(crate) returned: u64,
    /// The returned ids equal the brute-force ranking's items for this page, in order.
    pub(crate) same_ids: bool,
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
    /// The same count for the vector without the marker (hybrid only). The marker must leave
    /// the candidates within `max_distance` as they were, so the two counts must be equal.
    pub(crate) within_distance_unmarked: Option<u64>,
    /// The same request without the marker (lexical scenario only): the lexical order and
    /// scores must not depend on the marked form.
    pub(crate) unmarked_lexical: Option<LexicalProbe>,
    /// Items the HTTP response returned.
    pub(crate) returned: u64,
}

/// What the seeded database holds for one household and space, read back from it (never
/// taken from the fixture's constants).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SeededCounts {
    pub(crate) household: String,
    pub(crate) space: String,
    pub(crate) documents: u64,
    pub(crate) embeddings: u64,
    /// Viewer tuples of the measured account.
    pub(crate) viewer_tuples: u64,
}

/// The kind of page a `list_objects` listing returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ListingKind {
    /// Explicit object ids.
    Explicit,
    /// `all_objects`: the post-filter path, never the one measured.
    AllObjects,
}

/// The measured account's `list_objects` listing, followed to its last page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listing {
    pub(crate) household: String,
    pub(crate) kind: ListingKind,
    /// Distinct objects the listing returned.
    pub(crate) items: u64,
    /// Of those, the objects that exist in the seeded set as visible documents.
    pub(crate) matching: u64,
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
    /// The seeded counts per household and space, exactly the entries the scenario expects.
    pub(crate) seeded: Vec<SeededCounts>,
    /// The measured account's explicit listing; every request's `visible` derives from it.
    pub(crate) listing: Listing,
    pub(crate) requests: Vec<ProofRequest>,
    /// The semantic-only ordering proof, two pages per query: exactly for the exact arm.
    pub(crate) ordering: Vec<OrderingPage>,
}

/// The documents (and embeddings) the scenario seeds.
fn total_of(scenario: Scenario) -> u64 {
    if scenario == Scenario::HybridHnsw {
        HNSW_TOTAL as u64
    } else {
        EXACT_TOTAL as u64
    }
}

/// The readback must hold exactly the measured household's seeded totals and an empty
/// second household, one entry each in the harness space; the listing must be explicit and
/// list exactly the visible set the tuples grant. A count that is absent does not parse, so
/// no later layer can fill one in.
fn check_seeded(record: &ProofRecord, scenario: Scenario) -> Result<(), String> {
    let total = total_of(scenario);
    let visible = VISIBLE as u64;
    let [first, second] = record.seeded.as_slice() else {
        return Err(format!(
            "the readback has {} household entries, expected 2",
            record.seeded.len()
        ));
    };
    if first.household == second.household {
        return Err("the readback names one household twice".to_owned());
    }
    if record.seeded.iter().any(|entry| entry.space != SPACE) {
        return Err(format!(
            "the readback has an entry outside the space {SPACE}"
        ));
    }
    let measured = record
        .seeded
        .iter()
        .find(|entry| entry.household == record.listing.household)
        .ok_or("the readback has no entry for the listed household")?;
    let other = record
        .seeded
        .iter()
        .find(|entry| entry.household != record.listing.household)
        .ok_or("the readback has no second household")?;
    if (
        measured.documents,
        measured.embeddings,
        measured.viewer_tuples,
    ) != (total, total, visible)
    {
        return Err(format!(
            "the seeded counts are {} documents, {} embeddings, {} viewer tuples; expected {total}, {total}, {visible}",
            measured.documents, measured.embeddings, measured.viewer_tuples
        ));
    }
    if (other.documents, other.embeddings, other.viewer_tuples) != (0, 0, 0) {
        return Err("the second household holds seeded rows".to_owned());
    }
    if record.listing.kind != ListingKind::Explicit {
        return Err("the listing is all_objects, not explicit items".to_owned());
    }
    if record.listing.items != visible || record.listing.matching != visible {
        return Err(format!(
            "the listing returned {} objects, {} of them seeded visible documents; expected {visible}",
            record.listing.items, record.listing.matching
        ));
    }
    Ok(())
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
    check_seeded(record, run.scenario)?;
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
        if request.within_distance != request.within_distance_unmarked {
            return Err(format!(
                "{at}: the marker changes the candidates within max_distance"
            ));
        }
        check_probe(request, hybrid).map_err(|why| format!("{at}: {why}"))?;
        if let Some(ordinal) = request.ordinal
            && !ordinals.insert(ordinal)
        {
            return Err(format!("{at}: the embedder ordinal {ordinal} is reused"));
        }
        if request.visible != record.listing.matching {
            return Err(format!("{at}: visible is not the listing's count"));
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
    check_ordering(record, run.scenario, &ordinals)
}

/// The gate's own check that every timed block was proved: exactly one proof per build and
/// scenario that was timed, each under the revision, tree and bound inputs the timing records
/// of that build carry, and no proof from a run that was also timed.
pub(crate) fn check_proofs(records: &[TimingRecord], proofs: &[ProofRecord]) -> Result<(), String> {
    for (at, proof) in proofs.iter().enumerate() {
        let same_block =
            |build: Build, scenario: &str| build == proof.build && scenario == proof.scenario;
        let name = format!("{:?} {}", proof.build, proof.scenario);
        if proofs[..at]
            .iter()
            .any(|earlier| earlier.build == proof.build && earlier.scenario == proof.scenario)
        {
            return Err(format!("{name} has more than one proof"));
        }
        if !records.iter().any(|r| same_block(r.build, &r.scenario)) {
            return Err(format!(
                "the proof of {name} is of a block that was not timed"
            ));
        }
        if records.iter().any(|r| r.nonce == proof.nonce) {
            return Err(format!("the proof of {name} reuses a timing run's nonce"));
        }
    }
    for record in records {
        let name = format!("{:?} {}", record.build, record.scenario);
        let proof = proofs
            .iter()
            .find(|p| p.build == record.build && p.scenario == record.scenario)
            .ok_or_else(|| format!("{name} was timed but has no proof"))?;
        for (field, same) in [
            ("revision", proof.revision == record.revision),
            ("tree", proof.tree == record.tree),
            ("inputs", proof.inputs == record.inputs),
        ] {
            if !same {
                return Err(format!("the proof of {name} is not of the timed {field}"));
            }
        }
    }
    Ok(())
}

/// The semantic-only ordering proof is present exactly for the exact arm: two pages of 100
/// per query, each on an embedder ordinal of its own, each with the brute-force ids.
fn check_ordering(
    record: &ProofRecord,
    scenario: Scenario,
    hybrid_ordinals: &std::collections::BTreeSet<u16>,
) -> Result<(), String> {
    if scenario != Scenario::HybridExact {
        return if record.ordering.is_empty() {
            Ok(())
        } else {
            Err("the ordering proof belongs to the exact arm".to_owned())
        };
    }
    if record.ordering.len() != QUERIES * ORDER_PAGES {
        return Err(format!(
            "the ordering proof is not {ORDER_PAGES} pages of each of {QUERIES} queries"
        ));
    }
    let mut ordinals = hybrid_ordinals.clone();
    for (position, page) in record.ordering.iter().enumerate() {
        let at = format!("ordering query {} page {}", page.query, page.page);
        if (page.query, page.page) != (position / ORDER_PAGES, position % ORDER_PAGES) {
            return Err(format!("{at}: out of order"));
        }
        if !ordinals.insert(page.ordinal) {
            return Err(format!(
                "{at}: the embedder ordinal {} is reused",
                page.ordinal
            ));
        }
        if page.returned != ORDER_PAGE as u64 {
            return Err(format!("{at}: the page did not hold {ORDER_PAGE} items"));
        }
        if page.within_distance < (ORDER_PAGE * ORDER_PAGES) as u64 {
            return Err(format!(
                "{at}: fewer than 200 candidates within max_distance"
            ));
        }
        if !page.same_ids {
            return Err(format!("{at}: the ids are not the brute-force ranking's"));
        }
    }
    Ok(())
}

/// The unmarked lexical probe is present exactly in the lexical scenario, is of this query's
/// term, and found the order and the scores of the marked request unchanged.
fn check_probe(request: &ProofRequest, hybrid: bool) -> Result<(), String> {
    let Some(probe) = &request.unmarked_lexical else {
        return if hybrid {
            Ok(())
        } else {
            Err("the lexical scenario has no unmarked lexical probe".to_owned())
        };
    };
    if hybrid {
        return Err("an unmarked lexical probe belongs to the lexical scenario".to_owned());
    }
    if probe.text != Corpus::term(request.query) {
        return Err("the unmarked lexical probe is not this query's term".to_owned());
    }
    if !probe.same_order {
        return Err("the marker changes the lexical order".to_owned());
    }
    if !probe.same_scores {
        return Err("the marker changes the lexical scores".to_owned());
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
        if let Some(probe) = &request.unmarked_lexical {
            expected.push(Expect {
                statement: Statement::Lexical,
                marker: plain_marker(&probe.text),
                bound,
                limit_rows: bound.min(request.lexical_matches),
                filtered_rows: None,
                hnsw: false,
            });
        }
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
    for page in &record.ordering {
        expected.push(Expect {
            statement: Statement::Semantic,
            marker: page.ordinal.to_string(),
            bound,
            limit_rows: bound.min(record.listing.matching),
            filtered_rows: Some(bound.min(page.within_distance)),
            hnsw: false,
        });
    }
    Ok(expected)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const HASH: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const TOOLCHAIN: &str = "rustc 1.95.0 (aaaaaaaaa 2026-04-14)\nbinary: rustc\ncommit-hash: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncommit-date: 2026-04-14\nhost: x86_64-unknown-linux-gnu\nrelease: 1.95.0\nLLVM version: 21.1.1";

    pub(crate) fn environment(overrides: &[(&str, Option<&str>)]) -> BTreeMap<String, String> {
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

    pub(crate) fn configured(overrides: &[(&str, Option<&str>)]) -> Result<ProofRun, String> {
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

    pub(crate) fn server(nonce: &str) -> ServerFacts {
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

    const HOME: &str = "00000000-0000-7000-8000-000000000001";
    const OTHER: &str = "00000000-0000-7000-8000-000000000002";

    fn counts(household: &str, documents: u64, viewer_tuples: u64) -> SeededCounts {
        SeededCounts {
            household: household.to_owned(),
            space: SPACE.to_owned(),
            documents,
            embeddings: documents,
            viewer_tuples,
        }
    }

    fn seeded_for(scenario: Scenario) -> Vec<SeededCounts> {
        vec![
            counts(HOME, total_of(scenario), VISIBLE as u64),
            counts(OTHER, 0, 0),
        ]
    }

    fn listing() -> Listing {
        Listing {
            household: HOME.to_owned(),
            kind: ListingKind::Explicit,
            items: VISIBLE as u64,
            matching: VISIBLE as u64,
        }
    }

    /// A faithful ordering proof: two full pages of every query, on ordinals after the hybrid
    /// requests'.
    fn ordering_for(scenario: Scenario) -> Vec<OrderingPage> {
        if scenario != Scenario::HybridExact {
            return Vec::new();
        }
        (0..QUERIES * ORDER_PAGES)
            .map(|position| OrderingPage {
                query: position / ORDER_PAGES,
                page: position % ORDER_PAGES,
                ordinal: u16::try_from(QUERIES + position).unwrap(),
                within_distance: 850,
                returned: ORDER_PAGE as u64,
                same_ids: true,
            })
            .collect()
    }

    pub(crate) fn record_for(run: &ProofRun) -> ProofRecord {
        let hybrid = run.scenario != Scenario::Lexical;
        ProofRecord {
            nonce: run.nonce.clone(),
            build: run.build,
            scenario: run.scenario.name().to_owned(),
            revision: run.revision.clone(),
            tree: run.tree.clone(),
            inputs: run.inputs.clone(),
            server: server(&run.nonce),
            seeded: seeded_for(run.scenario),
            listing: listing(),
            ordering: ordering_for(run.scenario),
            requests: (0..QUERIES)
                .map(|q| ProofRequest {
                    query: q,
                    token: format!("zq{q:02}abc"),
                    ordinal: hybrid.then(|| u16::try_from(q).unwrap()),
                    visible: 2_000,
                    lexical_matches: 900,
                    within_distance: hybrid.then_some(850),
                    within_distance_unmarked: hybrid.then_some(850),
                    unmarked_lexical: (!hybrid).then(|| LexicalProbe {
                        text: Corpus::term(q),
                        same_order: true,
                        same_scores: true,
                    }),
                    returned: 20,
                })
                .collect(),
        }
    }

    /// A proof that matches `timing`: the same build, scenario and bound identity.
    pub(crate) fn proof_of(timing: &TimingRecord) -> ProofRecord {
        let run = ProofRun {
            nonce: format!("proof-{}", timing.nonce),
            build: timing.build,
            scenario: Scenario::ALL
                .into_iter()
                .find(|scenario| scenario.name() == timing.scenario)
                .unwrap(),
            revision: timing.revision.clone(),
            tree: timing.tree.clone(),
            record_path: PathBuf::from("/nonexistent/proof.json"),
            inputs: timing.inputs.clone(),
            connection: parse_connection("postgres://u:p@127.0.0.1:5432/db").unwrap(),
        };
        record_for(&run)
    }

    fn timed(build: Build, scenario: &str) -> TimingRecord {
        let run = configured(&[]).unwrap();
        let proof = record_for(&run);
        TimingRecord {
            nonce: format!("t-{build:?}-{scenario}"),
            build,
            revision: "a".repeat(40),
            tree: "b".repeat(40),
            scenario: scenario.to_owned(),
            sequence: 0,
            warmups: 10,
            queries: Vec::new(),
            samples_us: Vec::new(),
            inputs: proof.inputs,
            server: proof.server,
        }
    }

    fn timed_blocks() -> Vec<TimingRecord> {
        [Build::Baseline, Build::Candidate]
            .into_iter()
            .flat_map(|build| {
                ["lexical", "hybrid-exact", "hybrid-hnsw"]
                    .into_iter()
                    .map(move |scenario| timed(build, scenario))
            })
            .collect()
    }

    #[test]
    fn the_gate_accepts_one_bound_proof_for_each_timed_block() {
        let records = timed_blocks();
        let proofs: Vec<ProofRecord> = records.iter().map(proof_of).collect();

        assert_eq!(check_proofs(&records, &proofs), Ok(()));
    }

    /// A change a test makes to the proofs of a gate before it checks them.
    type ProofChange = Box<dyn Fn(&mut Vec<ProofRecord>)>;

    #[test]
    fn the_gate_refuses_a_block_without_its_proof_or_with_one_that_is_not_its_own() {
        let records = timed_blocks();
        let proofs: Vec<ProofRecord> = records.iter().map(proof_of).collect();
        let cases: [(&str, ProofChange, &str); 8] = [
            (
                "a missing proof",
                Box::new(|p| {
                    p.pop();
                }),
                "has no proof",
            ),
            ("no proofs", Box::new(Vec::clear), "has no proof"),
            (
                "a second proof of one block",
                Box::new(|p| {
                    let again = p[0].clone();
                    p.push(again);
                }),
                "more than one proof",
            ),
            (
                "a proof of a block never timed",
                Box::new(|p| p[0].scenario = "semantic".to_owned()),
                "was not timed",
            ),
            (
                "another revision",
                Box::new(|p| p[0].revision = "c".repeat(40)),
                "timed revision",
            ),
            (
                "another tree",
                Box::new(|p| p[0].tree = "c".repeat(40)),
                "timed tree",
            ),
            (
                "other bound inputs",
                Box::new(|p| {
                    p[0].inputs
                        .insert("seed".to_owned(), Input::Value("9".to_owned()));
                }),
                "timed inputs",
            ),
            (
                "a timing run's nonce",
                Box::new(|p| p[0].nonce = "t-Baseline-lexical".to_owned()),
                "reuses a timing run's nonce",
            ),
        ];
        for (label, change, message) in cases {
            let mut changed = proofs.clone();
            change(&mut changed);

            let error = check_proofs(&records, &changed).unwrap_err();

            assert!(error.contains(message), "{label}: {error}");
        }
    }

    type Change = (&'static str, fn(&mut ProofRecord));

    #[test]
    fn a_record_that_is_not_this_runs_or_not_complete_is_refused() {
        let run = configured(&[]).unwrap();
        assert!(check_record(&record_for(&run), &run).is_ok());
        let cases: [Change; 16] = [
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
                r.requests[2].within_distance_unmarked = Some(799);
            }),
            ("a marker that changes the candidates", |r| {
                r.requests[2].within_distance_unmarked = Some(851);
            }),
            ("no count without the marker", |r| {
                r.requests[2].within_distance_unmarked = None;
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
    fn a_readback_or_listing_that_differs_from_the_scenario_is_refused() {
        let run = configured(&[]).unwrap();
        let cases: [Change; 12] = [
            ("fewer documents", |r| r.seeded[0].documents = 3_999),
            ("more documents", |r| r.seeded[0].documents = 4_001),
            ("fewer embeddings", |r| r.seeded[0].embeddings = 3_999),
            ("fewer tuples", |r| r.seeded[0].viewer_tuples = 1_999),
            ("more tuples", |r| r.seeded[0].viewer_tuples = 2_001),
            ("a missing household", |r| {
                r.seeded.pop();
            }),
            ("an extra household", |r| {
                r.seeded.push(counts(HOME, 0, 0));
            }),
            ("one household twice", |r| {
                r.seeded[1].household = HOME.to_owned();
            }),
            ("a foreign space", |r| {
                r.seeded[0].space = "elsewhere".to_owned();
            }),
            ("rows in the second household", |r| {
                r.seeded[1].documents = 1;
            }),
            ("a listing of another household", |r| {
                r.listing.household = "00000000-0000-7000-8000-000000000003".to_owned();
            }),
            ("an all_objects listing", |r| {
                r.listing.kind = ListingKind::AllObjects;
            }),
        ];
        for (name, change) in cases {
            let mut record = record_for(&run);
            change(&mut record);

            assert!(check_record(&record, &run).is_err(), "{name}");
        }
        let listed: [Change; 5] = [
            ("a shorter listing", |r| r.listing.items = 1_999),
            ("a longer listing", |r| r.listing.items = 2_001),
            ("a listing of unseeded objects", |r| {
                r.listing.matching = 1_999;
            }),
            ("a visible length that is not the listing's", |r| {
                r.requests[4].visible = 2_001;
            }),
            ("the tuples right but the listing short", |r| {
                r.listing.items = 1_990;
                r.listing.matching = 1_990;
                for request in &mut r.requests {
                    request.visible = 1_990;
                }
            }),
        ];
        for (name, change) in listed {
            let mut record = record_for(&run);
            change(&mut record);

            assert!(check_record(&record, &run).is_err(), "{name}");
        }
        let hnsw = configured(&[("STUBE_LATENCY_SCENARIO", Some("hybrid-hnsw"))]).unwrap();
        let mut record = record_for(&hnsw);
        assert!(
            check_record(&record, &hnsw).is_ok(),
            "the 50,001-document totals"
        );
        record.seeded[0].documents = 4_000;
        assert!(
            check_record(&record, &hnsw).is_err(),
            "exact totals on the hnsw arm"
        );
    }

    #[test]
    fn a_record_without_its_counts_does_not_parse() {
        let run = configured(&[]).unwrap();
        let whole = serde_json::to_value(record_for(&run)).unwrap();
        assert!(serde_json::from_value::<ProofRecord>(whole.clone()).is_ok());
        for (path, name) in [("seeded", "seeded"), ("listing", "listing")] {
            let mut value = whole.clone();
            value.as_object_mut().unwrap().remove(path);

            assert!(
                serde_json::from_value::<ProofRecord>(value).is_err(),
                "{name}"
            );
        }
        let mut value = whole.clone();
        value["requests"][0]
            .as_object_mut()
            .unwrap()
            .remove("visible");
        assert!(serde_json::from_value::<ProofRecord>(value).is_err());
        let mut value = whole;
        value["listing"].as_object_mut().unwrap().remove("matching");
        assert!(serde_json::from_value::<ProofRecord>(value).is_err());
    }

    #[test]
    fn the_expectations_follow_the_build_the_scenario_and_the_harnesss_own_counts() {
        let exact = configured(&[]).unwrap();
        let expected = expectations(&record_for(&exact), &exact).unwrap();
        assert_eq!(expected.len(), 2 * QUERIES + QUERIES * ORDER_PAGES);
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
        assert_eq!(
            only.len(),
            QUERIES * 2,
            "each request and its unmarked probe"
        );
        assert!(only.iter().all(|e| e.statement == Statement::Lexical));

        let mut short = record_for(&exact);
        short.requests[0].lexical_matches = 810;
        short.requests[0].within_distance = Some(805);
        short.requests[0].within_distance_unmarked = Some(805);
        let tuned = expectations(&short, &exact).unwrap();
        assert_eq!(
            (tuned[0].limit_rows, tuned[1].filtered_rows),
            (800, Some(800))
        );
    }

    fn lexical_run() -> ProofRun {
        configured(&[("STUBE_LATENCY_SCENARIO", Some("lexical"))]).unwrap()
    }

    #[test]
    fn a_lexical_proof_must_show_the_marker_changes_neither_order_nor_scores() {
        let run = lexical_run();
        assert!(check_record(&record_for(&run), &run).is_ok());
        let cases: [Change; 5] = [
            ("no unmarked probe", |r| {
                r.requests[3].unmarked_lexical = None;
            }),
            ("a probe of another term", |r| {
                r.requests[3].unmarked_lexical.as_mut().unwrap().text = "term04".to_owned();
            }),
            ("another order", |r| {
                r.requests[3].unmarked_lexical.as_mut().unwrap().same_order = false;
            }),
            ("other scores", |r| {
                r.requests[3].unmarked_lexical.as_mut().unwrap().same_scores = false;
            }),
            ("a hybrid field in a lexical record", |r| {
                r.requests[3].ordinal = Some(3);
            }),
        ];
        for (name, change) in cases {
            let mut record = record_for(&run);
            change(&mut record);

            assert!(check_record(&record, &run).is_err(), "{name}");
        }
        let exact = configured(&[]).unwrap();
        let mut hybrid = record_for(&exact);
        hybrid.requests[3].unmarked_lexical = Some(LexicalProbe {
            text: Corpus::term(3),
            same_order: true,
            same_scores: true,
        });
        assert!(
            check_record(&hybrid, &exact).is_err(),
            "a probe on a hybrid run"
        );
    }

    #[test]
    fn a_lexical_proof_also_expects_the_plan_of_each_unmarked_probe() {
        let run = lexical_run();
        let expected = expectations(&record_for(&run), &run).unwrap();

        let plain: Vec<&Expect> = expected
            .iter()
            .filter(|e| e.marker.starts_with(crate::plan::PLAIN_PREFIX))
            .collect();

        assert_eq!(plain.len(), QUERIES);
        assert_eq!(plain.len() * 2, expected.len());
        assert_eq!(plain[3].marker, plain_marker("term03"));
        assert_eq!(plain[3].statement, Statement::Lexical);
        let bound = bound_of(run.build);
        assert_eq!(
            (plain[3].bound, plain[3].limit_rows),
            (bound, bound.min(900))
        );
        let exact = configured(&[]).unwrap();
        let hybrid = expectations(&record_for(&exact), &exact).unwrap();
        assert!(
            hybrid
                .iter()
                .all(|e| !e.marker.starts_with(crate::plan::PLAIN_PREFIX))
        );
    }

    #[test]
    fn the_exact_arm_needs_two_correct_ordering_pages_per_query_and_no_other_arm_has_any() {
        let run = configured(&[]).unwrap();
        assert!(check_record(&record_for(&run), &run).is_ok());
        let cases: [Change; 9] = [
            ("no ordering proof", |r| r.ordering.clear()),
            ("a missing page", |r| {
                r.ordering.pop();
            }),
            ("ids that are not the ranking's", |r| {
                r.ordering[7].same_ids = false;
            }),
            ("an ordinal a hybrid request used", |r| {
                r.ordering[0].ordinal = 3;
            }),
            ("an ordinal two pages share", |r| {
                r.ordering[1].ordinal = r.ordering[0].ordinal;
            }),
            ("a short page", |r| r.ordering[5].returned = 99),
            ("too few candidates", |r| {
                r.ordering[5].within_distance = 199;
            }),
            ("pages out of order", |r| r.ordering.swap(0, 1)),
            ("another page's query", |r| r.ordering[2].query = 0),
        ];
        for (name, change) in cases {
            let mut record = record_for(&run);
            change(&mut record);

            assert!(check_record(&record, &run).is_err(), "{name}");
        }
        for scenario in ["lexical", "hybrid-hnsw"] {
            let other = configured(&[("STUBE_LATENCY_SCENARIO", Some(scenario))]).unwrap();
            let mut record = record_for(&other);
            record.ordering = ordering_for(Scenario::HybridExact);

            assert!(check_record(&record, &other).is_err(), "{scenario}");
        }
    }

    #[test]
    fn each_ordering_page_expects_its_own_semantic_plan() {
        let run = configured(&[]).unwrap();
        let record = record_for(&run);
        let expected = expectations(&record, &run).unwrap();

        let pages: Vec<&Expect> = expected
            .iter()
            .filter(|e| {
                record
                    .ordering
                    .iter()
                    .any(|page| page.ordinal.to_string() == e.marker)
            })
            .collect();

        assert_eq!(expected.len(), QUERIES * 2 + QUERIES * ORDER_PAGES);
        assert_eq!(pages.len(), QUERIES * ORDER_PAGES);
        let bound = bound_of(run.build);
        for want in pages {
            assert_eq!(want.statement, Statement::Semantic);
            assert_eq!(
                (want.bound, want.limit_rows, want.filtered_rows, want.hnsw),
                (bound, bound, Some(bound.min(850)), false)
            );
        }
        let lexical = lexical_run();
        assert_eq!(
            expectations(&record_for(&lexical), &lexical).unwrap().len(),
            QUERIES * 2
        );
    }
}
