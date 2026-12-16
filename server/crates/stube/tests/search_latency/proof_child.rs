//! The proof child (task 2.7, proof steps 2 to 5): on this run's own proof container it seeds
//! the scenario's corpus and sends **one marked request per query**, then writes the harness's
//! own counts for each as one record. It never reads a log and holds no container handle; the
//! outer proof test binds the markers to the logged plans.
//!
//! A lexical request carries the text `<term> or zq<nonce>x<query>`: the token is never seeded,
//! so it matches nothing and only marks the logged `Query Text` parameter. A hybrid request
//! also consumes one embedder call, whose ordinal the embedder wrote into the leading
//! components of the vector it returned, so the logged vector names the request.

use std::sync::Arc;

use crate::child::{DATABASE_URL, write_record_as};
use crate::fixture::{EmbedderState, LatencyNotes, Mode, Seeded, search, seed};
use crate::parity::Fixture;
use crate::preflight::read_server_facts;
use crate::proof::{ProofRecord, ProofRequest, ProofRun, check_record, verify_proof_server};
use crate::seed::{Corpus, Doc, EXACT_TOTAL, HNSW_TOTAL, mark, rank_visible};
use crate::stats::{QUERIES, Scenario};

/// The marker token of query `query` in this run: `zq`, the nonce's letters and digits, then
/// the query. Unique per query and per run, and never part of a seeded document.
pub(crate) fn token_for(nonce: &str, query: usize) -> String {
    let compact: String = nonce
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    format!("zq{compact}x{query:02}")
}

/// The request text: the query's term, then the marker token.
pub(crate) fn text_for(query: usize, token: &str) -> String {
    format!("{} or {token}", Corpus::term(query))
}

/// The visible documents the harness's own database read-back reports. A corpus and a
/// database that disagree are not a proof.
pub(crate) fn visible_of(corpus: &Corpus, seeded: &Seeded) -> Result<(Vec<Doc>, u64), String> {
    let visible = corpus.visible_docs();
    let listed = u64::try_from(seeded.viewer_tuples).map_err(|_| "negative viewer tuples")?;
    if listed != visible.len() as u64 {
        return Err(format!(
            "the database lists {listed} visible documents, the corpus has {}",
            visible.len()
        ));
    }
    Ok((visible, listed))
}

/// Visible documents whose body holds the term of `query`.
pub(crate) fn lexical_matches(visible: &[Doc], query: usize) -> u64 {
    visible
        .iter()
        .filter(|doc| doc.terms.contains(&query))
        .count() as u64
}

/// One marked request per query, in order, against a seeded fixture whose embedder marks.
pub(crate) fn prove(
    f: &Fixture,
    token: &str,
    state: &EmbedderState,
    corpus: &Corpus,
    nonce: &str,
    scenario: Scenario,
    seeded: &Seeded,
) -> Result<Vec<ProofRequest>, String> {
    let (visible_docs, visible) = visible_of(corpus, seeded)?;
    let hybrid = scenario != Scenario::Lexical;
    let mode = if hybrid { Mode::Hybrid } else { Mode::Lexical };
    (0..QUERIES)
        .map(|query| {
            let marker = token_for(nonce, query);
            let ordinal = state.calls();
            let answer = search(f, token, &text_for(query, &marker), mode)?;
            let consumed = state.calls() - ordinal;
            if consumed != u32::from(hybrid) {
                return Err(format!(
                    "query {query}: the request consumed {consumed} embedder calls"
                ));
            }
            let ordinal = u16::try_from(ordinal).map_err(|_| "the ordinal left u16")?;
            Ok(ProofRequest {
                query,
                token: marker,
                ordinal: hybrid.then_some(ordinal),
                visible,
                lexical_matches: lexical_matches(&visible_docs, query),
                within_distance: hybrid.then(|| {
                    let sent = mark(corpus.query_vector(query), ordinal);
                    rank_visible(&visible_docs, &sent).len() as u64
                }),
                returned: answer.ids.len() as u64,
            })
        })
        .collect()
}

/// Verifies the proof server, seeds, sends the marked requests and writes the record.
pub(crate) async fn run(run: &ProofRun) -> Result<(), String> {
    let url = std::env::var(DATABASE_URL).map_err(|_| format!("{DATABASE_URL} is not set"))?;
    let facts = read_server_facts(&url, &run.nonce).await?;
    verify_proof_server(run, &facts)?;
    let total = if run.scenario == Scenario::HybridHnsw {
        HNSW_TOTAL
    } else {
        EXACT_TOTAL
    };
    let corpus = Corpus::new(total);
    let state = EmbedderState::new(&corpus, true);
    let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
    let token = f.token("user", "core:read notes:read", "/api", f.home);
    let requests = match seed(&f, &corpus).await {
        Ok(seeded) => prove(
            &f,
            &token,
            &state,
            &corpus,
            &run.nonce,
            run.scenario,
            &seeded,
        ),
        Err(error) => Err(error),
    };
    f.stop().await;
    let record = ProofRecord {
        nonce: run.nonce.clone(),
        build: run.build,
        scenario: run.scenario.name().to_owned(),
        revision: run.revision.clone(),
        tree: run.tree.clone(),
        inputs: run.inputs.clone(),
        server: facts,
        requests: requests?,
    };
    check_record(&record, run)?;
    write_record_as(&run.record_path, &run.nonce, &record)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::fixture::query_ordinal;
    use crate::preflight::parse_connection;
    use crate::record::Build;
    use crate::seed::BlobManifest;

    fn proof_run(scenario: Scenario) -> ProofRun {
        ProofRun {
            nonce: "0192f3a4-7b1c-7d2e-8f90-a1b2c3d4e5f6".to_owned(),
            build: Build::Candidate,
            scenario,
            revision: "c".repeat(40),
            tree: "c".repeat(40),
            record_path: std::path::PathBuf::from("/nonexistent/proof.json"),
            inputs: std::collections::BTreeMap::new(),
            connection: parse_connection("postgres://u:p@127.0.0.1:5432/db").unwrap(),
        }
    }

    #[test]
    fn a_token_is_unique_per_query_and_run_and_is_a_plain_word_the_corpus_never_holds() {
        let one = "0192f3a4-7b1c-7d2e-8f90-a1b2c3d4e5f6";
        let tokens: BTreeSet<String> = (0..QUERIES).map(|q| token_for(one, q)).collect();

        assert_eq!(tokens.len(), QUERIES);
        assert!(tokens.iter().all(|t| t.starts_with("zq")));
        assert!(tokens.iter().all(|t| {
            t.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        }));
        assert_ne!(token_for(one, 3), token_for("another-run", 3));
        let corpus = Corpus::new(EXACT_TOTAL);
        assert!(
            corpus
                .docs()
                .all(|doc| !doc.body.contains("zq") && !doc.title.contains("zq"))
        );
    }

    #[test]
    fn the_text_names_its_query_to_the_embedder_and_carries_its_token() {
        for query in [0, 5, 19] {
            let token = token_for("n1", query);
            let text = text_for(query, &token);

            assert_eq!(query_ordinal(&text), Some(query));
            assert!(text.ends_with(&format!(" or {token}")));
        }
    }

    #[test]
    fn the_visible_count_must_be_the_databases_own() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let agreeing = Seeded {
            documents: 4_000,
            embeddings: 4_000,
            viewer_tuples: 2_000,
        };
        assert_eq!(visible_of(&corpus, &agreeing).unwrap().1, 2_000);
        for tuples in [0, 1_999, 2_001, -1] {
            let seeded = Seeded {
                viewer_tuples: tuples,
                ..agreeing.clone()
            };
            assert!(visible_of(&corpus, &seeded).is_err(), "{tuples}");
        }
    }

    #[test]
    fn the_lexical_counts_are_the_corpus_manifests_own() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let visible = corpus.visible_docs();
        let manifest = BlobManifest::of(&corpus);

        assert_eq!(manifest.lexical_matches.len(), QUERIES);
        for (query, expected) in manifest.lexical_matches.iter().enumerate() {
            assert_eq!(
                lexical_matches(&visible, query),
                *expected as u64,
                "query {query}"
            );
        }
    }

    /// The seeding SQL and both modes over the real server: one marked request per query,
    /// every hybrid ordinal the embedder's own call count, and a record the guard accepts.
    #[tokio::test(flavor = "multi_thread")]
    async fn each_scenario_sends_one_marked_request_per_query_and_yields_an_acceptable_record() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let state = EmbedderState::new(&corpus, true);
        let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
        let token = f.token("user", "core:read notes:read", "/api", f.home);
        let seeded = seed(&f, &corpus).await.unwrap();

        for scenario in [Scenario::Lexical, Scenario::HybridExact] {
            let run = proof_run(scenario);
            let before = state.calls();

            let requests = prove(&f, &token, &state, &corpus, &run.nonce, scenario, &seeded)
                .unwrap_or_else(|error| panic!("{}: {error}", scenario.name()));

            let hybrid = scenario != Scenario::Lexical;
            assert_eq!(requests.len(), QUERIES, "{}", scenario.name());
            assert_eq!(
                state.calls() - before,
                if hybrid {
                    u32::try_from(QUERIES).unwrap()
                } else {
                    0
                },
                "{}",
                scenario.name()
            );
            if hybrid {
                let ordinals: Vec<u16> = requests.iter().filter_map(|r| r.ordinal).collect();
                let expected: Vec<u16> = (before..)
                    .take(QUERIES)
                    .map(|n| u16::try_from(n).unwrap())
                    .collect();
                assert_eq!(ordinals, expected);
            }
            let record = ProofRecord {
                nonce: run.nonce.clone(),
                build: run.build,
                scenario: scenario.name().to_owned(),
                revision: run.revision.clone(),
                tree: run.tree.clone(),
                inputs: run.inputs.clone(),
                server: crate::preflight::ServerFacts {
                    nonce_database_listed: false,
                    shared_preload_libraries: String::new(),
                    session_preload_libraries: "auto_explain".to_owned(),
                    auto_explain_setting: None,
                    proof_setting: Some(run.nonce.clone()),
                },
                requests,
            };
            check_record(&record, &run)
                .unwrap_or_else(|error| panic!("{}: {error}", scenario.name()));
        }
        f.stop().await;
    }
}
