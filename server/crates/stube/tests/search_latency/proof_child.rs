//! The proof child (task 2.7, proof steps 2 to 5): on this run's own proof container it seeds
//! the scenario's corpus and sends **one marked request per query**, then writes the harness's
//! own counts for each as one record. It never reads a log and holds no container handle; the
//! outer proof test binds the markers to the logged plans.
//!
//! A lexical request carries the text `<term> or zq<nonce>x<query>`: the token is never seeded,
//! so it matches nothing and only marks the logged `Query Text` parameter. A hybrid request
//! also consumes one embedder call, whose ordinal the embedder wrote into the leading
//! components of the vector it returned, so the logged vector names the request.

use std::collections::BTreeSet;
use std::sync::Arc;

use stube_db::ModuleTxSource;
use stube_sdk::authz::ListedObjects;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{HouseholdId, Jti, Principal, PrincipalKind, Role};
use uuid::Uuid;

use crate::child::{DATABASE_URL, write_record_as};
use crate::fixture::{Answer, EmbedderState, LatencyNotes, Mode, SPACE, search, search_page, seed};
use crate::parity::Fixture;
use crate::preflight::read_server_facts;
use crate::proof::{
    LexicalProbe, Listing, ListingKind, ORDER_PAGE, ORDER_PAGES, OrderingPage, ProofRecord,
    ProofRequest, ProofRun, SeededCounts, check_record, verify_proof_server,
};
use crate::seed::{Corpus, Doc, EXACT_TOTAL, HNSW_TOTAL, Hit, mark, rank_visible};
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

/// The listing of the measured account from its `list_objects` pages: explicit items only.
/// An `all_objects` page is an error, so a run on the post-filter path never goes on, and
/// `matching` counts only the listed objects that exist in `seeded`, the visible documents.
pub(crate) fn listing_from_pages(
    household: &str,
    pages: &[ListedObjects],
    seeded: &BTreeSet<Uuid>,
) -> Result<Listing, String> {
    let mut items = BTreeSet::new();
    for page in pages {
        if page.all_objects {
            return Err(
                "list_objects returned all_objects: the measured account must hold explicit items"
                    .to_owned(),
            );
        }
        items.extend(page.items.iter().copied());
    }
    Ok(Listing {
        household: household.to_owned(),
        kind: ListingKind::Explicit,
        items: items.len() as u64,
        matching: items.intersection(seeded).count() as u64,
    })
}

fn failed(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

/// The measured account's `view` listing of `notes/note`, followed to its last page through
/// the harness module's own `authz` capability.
pub(crate) async fn measure_listing(
    f: &Fixture,
    state: &EmbedderState,
    corpus: &Corpus,
) -> Result<Listing, String> {
    let ctx = state
        .ctx()
        .ok_or("the harness module was not started by the server")?;
    let authz = ctx.authz().map_err(failed)?;
    let principal = Principal::mint(
        PrincipalKind::User,
        Jti::new("latency-proof"),
        ["core:read", "notes:read"].into_iter().collect(),
    )
    .with_account_id(f.account)
    .with_household_id(f.home)
    .with_membership_role(Role::Member);
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .map_err(failed)?;
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = authz
            .list_objects(
                &mut tx,
                &principal,
                "view",
                "notes/note",
                cursor.as_deref(),
                1_000,
            )
            .await
            .map_err(failed)?;
        cursor.clone_from(&page.next_cursor);
        pages.push(page);
        if cursor.is_none() {
            break;
        }
    }
    let seeded: BTreeSet<Uuid> = corpus.visible_docs().iter().map(|d| d.object_id).collect();
    listing_from_pages(&f.home.to_string(), &pages, &seeded)
}

/// What the database holds for `household`, read back in its own transaction: documents,
/// embeddings per space (any space but the harness's is an error) and the account's viewer
/// tuples.
pub(crate) async fn read_counts(
    f: &Fixture,
    household: HouseholdId,
) -> Result<SeededCounts, String> {
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(household, "search.test"))
        .await
        .map_err(failed)?;
    let documents: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.search_documents WHERE household_id = $1")
            .bind(household)
            .fetch_one(tx.conn())
            .await
            .map_err(failed)?;
    let spaces: Vec<(String, i64)> = sqlx::query_as(
        "SELECT space, count(*) FROM core.search_embeddings WHERE household_id = $1 GROUP BY space",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .map_err(failed)?;
    if let Some((space, _)) = spaces.iter().find(|(space, _)| space != SPACE) {
        return Err(format!(
            "the household holds embeddings in the space {space}"
        ));
    }
    let viewer_tuples: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_tuples \
         WHERE household_id = $1 AND subject_id = $2 AND relation = 'viewer'",
    )
    .bind(household)
    .bind(f.account)
    .fetch_one(tx.conn())
    .await
    .map_err(failed)?;
    let count = |value: i64| u64::try_from(value).map_err(|_| "a negative count".to_owned());
    Ok(SeededCounts {
        household: household.to_string(),
        space: SPACE.to_owned(),
        documents: count(documents)?,
        embeddings: count(spaces.first().map_or(0, |(_, n)| *n))?,
        viewer_tuples: count(viewer_tuples)?,
    })
}

/// Visible documents whose body holds the term of `query`.
pub(crate) fn lexical_matches(visible: &[Doc], query: usize) -> u64 {
    visible
        .iter()
        .filter(|doc| doc.terms.contains(&query))
        .count() as u64
}

/// The unmarked form's answer against the marked one: the same ids in the same order, and the
/// same score for each.
pub(crate) fn compare_unmarked(text: String, marked: &Answer, plain: &Answer) -> LexicalProbe {
    LexicalProbe {
        same_order: plain.ids == marked.ids,
        same_scores: plain.scores == marked.scores,
        text,
    }
}

/// One marked request per query, in order, against a seeded fixture whose embedder marks.
pub(crate) fn prove(
    f: &Fixture,
    token: &str,
    state: &EmbedderState,
    corpus: &Corpus,
    nonce: &str,
    scenario: Scenario,
    listing: &Listing,
) -> Result<Vec<ProofRequest>, String> {
    let visible_docs = corpus.visible_docs();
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
            let unmarked_lexical = if hybrid {
                None
            } else {
                let text = Corpus::term(query);
                let plain = search(f, token, &text, Mode::Lexical)?;
                Some(compare_unmarked(text, &answer, &plain))
            };
            Ok(ProofRequest {
                query,
                token: marker,
                ordinal: hybrid.then_some(ordinal),
                visible: listing.matching,
                lexical_matches: lexical_matches(&visible_docs, query),
                within_distance: hybrid.then(|| {
                    let sent = mark(corpus.query_vector(query), ordinal);
                    rank_visible(&visible_docs, &sent).len() as u64
                }),
                within_distance_unmarked: hybrid
                    .then(|| rank_visible(&visible_docs, corpus.query_vector(query)).len() as u64),
                unmarked_lexical,
                returned: answer.ids.len() as u64,
            })
        })
        .collect()
}

/// The ids page `page` of the brute-force ranking holds: its items `page * 100` on, at most 100.
pub(crate) fn expected_page(corpus: &Corpus, ranked: &[Hit], page: usize) -> Vec<Uuid> {
    ranked
        .iter()
        .skip(page * ORDER_PAGE)
        .take(ORDER_PAGE)
        .map(|hit| corpus.doc(hit.index).object_id)
        .collect()
}

/// What one ordering page found: its counts and whether `ids` are the ranking's page.
pub(crate) fn ordering_page(
    corpus: &Corpus,
    ranked: &[Hit],
    (query, page): (usize, usize),
    ordinal: u16,
    ids: &[Uuid],
) -> OrderingPage {
    OrderingPage {
        query,
        page,
        ordinal,
        within_distance: ranked.len() as u64,
        returned: ids.len() as u64,
        same_ids: ids == expected_page(corpus, ranked, page),
    }
}

/// The semantic-only ordering proof: per query, `GET /api/v1/search?mode=semantic` for the first
/// page of 100 and then the page the sealed cursor leads to, each page's ids against the
/// brute-force ranking of that page's own marked vector. A rejected cursor is an error, never
/// a pass.
pub(crate) fn prove_ordering(
    f: &Fixture,
    token: &str,
    state: &EmbedderState,
    corpus: &Corpus,
) -> Result<Vec<OrderingPage>, String> {
    let visible = corpus.visible_docs();
    let mut pages = Vec::new();
    for query in 0..QUERIES {
        let text = Corpus::term(query);
        let mut cursor: Option<String> = None;
        for page in 0..ORDER_PAGES {
            let at = format!("ordering query {query} page {page}");
            let before = state.calls();
            let limit = u32::try_from(ORDER_PAGE).map_err(|_| "the page size left u32")?;
            let answer = search_page(f, token, &text, Mode::Semantic, limit, cursor.as_deref())
                .map_err(|why| format!("{at}: {why}"))?;
            let consumed = state.calls() - before;
            if consumed != 1 {
                return Err(format!(
                    "{at}: the request consumed {consumed} embedder calls"
                ));
            }
            let ordinal = u16::try_from(before).map_err(|_| "the ordinal left u16")?;
            let ranked = rank_visible(&visible, &mark(corpus.query_vector(query), ordinal));
            pages.push(ordering_page(
                corpus,
                &ranked,
                (query, page),
                ordinal,
                &answer.ids,
            ));
            cursor = answer.next_cursor;
            if page + 1 < ORDER_PAGES && cursor.is_none() {
                return Err(format!("{at}: the first page has no cursor to a second"));
            }
        }
    }
    Ok(pages)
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
    let proved = prove_seeded(&f, &token, &state, &corpus, run).await;
    f.stop().await;
    let Proved {
        seeded,
        listing,
        requests,
        ordering,
    } = proved?;
    let record = ProofRecord {
        nonce: run.nonce.clone(),
        build: run.build,
        scenario: run.scenario.name().to_owned(),
        revision: run.revision.clone(),
        tree: run.tree.clone(),
        inputs: run.inputs.clone(),
        server: facts,
        seeded,
        listing,
        requests,
        ordering,
    };
    check_record(&record, run)?;
    write_record_as(&run.record_path, &run.nonce, &record)
}

/// What a proof run found out, before it is made a record.
struct Proved {
    seeded: Vec<SeededCounts>,
    listing: Listing,
    requests: Vec<ProofRequest>,
    ordering: Vec<OrderingPage>,
}

/// Seeds, reads the seeded counts of both households back, measures the explicit listing
/// (an `all_objects` listing stops the run here) and sends the marked requests.
async fn prove_seeded(
    f: &Fixture,
    token: &str,
    state: &EmbedderState,
    corpus: &Corpus,
    run: &ProofRun,
) -> Result<Proved, String> {
    seed(f, corpus).await?;
    let seeded = vec![
        read_counts(f, f.home).await?,
        read_counts(f, f.other).await?,
    ];
    let listing = measure_listing(f, state, corpus).await?;
    let requests = prove(f, token, state, corpus, &run.nonce, run.scenario, &listing)?;
    let ordering = if run.scenario == Scenario::HybridExact {
        prove_ordering(f, token, state, corpus)?
    } else {
        Vec::new()
    };
    Ok(Proved {
        seeded,
        listing,
        requests,
        ordering,
    })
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

    /// The ordering proof of `scenario` (the exact arm only), every page matching the ranking.
    fn proved_ordering(
        f: &Fixture,
        token: &str,
        state: &EmbedderState,
        corpus: &Corpus,
        scenario: Scenario,
    ) -> Vec<OrderingPage> {
        if scenario != Scenario::HybridExact {
            return Vec::new();
        }
        let pages = prove_ordering(f, token, state, corpus)
            .unwrap_or_else(|error| panic!("{}: {error}", scenario.name()));
        assert_eq!(pages.len(), QUERIES * ORDER_PAGES);
        for page in &pages {
            assert!(
                page.same_ids,
                "query {} page {}: the semantic-only ids are not the brute-force ranking's",
                page.query, page.page
            );
        }
        pages
    }

    fn answer(ids: std::ops::Range<u128>, scores: &[f64]) -> Answer {
        Answer {
            ids: ids.map(Uuid::from_u128).collect(),
            scores: scores.to_vec(),
            next_cursor: None,
            micros: 0,
        }
    }

    #[test]
    fn the_unmarked_answer_is_compared_in_order_and_in_scores() {
        let marked = answer(1..4, &[0.9, 0.8, 0.7]);
        let probe = |plain: &Answer| {
            let probe = compare_unmarked("term01".to_owned(), &marked, plain);
            (probe.same_order, probe.same_scores)
        };

        assert_eq!(probe(&answer(1..4, &[0.9, 0.8, 0.7])), (true, true));
        assert_eq!(probe(&answer(2..5, &[0.9, 0.8, 0.7])), (false, true));
        assert_eq!(probe(&answer(1..4, &[0.9, 0.8, 0.6])), (true, false));
        assert_eq!(probe(&answer(1..3, &[0.9, 0.8])), (false, false));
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

    fn ids(range: std::ops::Range<u128>) -> Vec<Uuid> {
        range.map(Uuid::from_u128).collect()
    }

    #[test]
    fn a_listing_counts_only_distinct_listed_objects_that_exist_in_the_seeded_set() {
        let seeded: BTreeSet<Uuid> = ids(0..10).into_iter().collect();
        let pages = [
            ListedObjects::page(ids(0..6), Some("next".to_owned())),
            ListedObjects::page(ids(4..12), None),
        ];

        let listing = listing_from_pages("h", &pages, &seeded).unwrap();

        assert_eq!(listing.kind, ListingKind::Explicit);
        assert_eq!(listing.items, 12, "ids 0 to 11, the overlap counted once");
        assert_eq!(
            listing.matching, 10,
            "ids 10 and 11 are not seeded documents"
        );
        let empty = listing_from_pages("h", &[ListedObjects::page(Vec::new(), None)], &seeded);
        assert_eq!(empty.unwrap().matching, 0);
    }

    #[test]
    fn an_all_objects_listing_is_an_error_whatever_else_it_carries() {
        let seeded: BTreeSet<Uuid> = ids(0..10).into_iter().collect();
        for pages in [
            vec![ListedObjects::all()],
            vec![
                ListedObjects::page(ids(0..10), Some("n".to_owned())),
                ListedObjects::all(),
            ],
            vec![ListedObjects::all(), ListedObjects::page(ids(0..10), None)],
        ] {
            let error = listing_from_pages("h", &pages, &seeded).unwrap_err();

            assert!(error.contains("all_objects"), "{error}");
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

    fn server_facts(run: &ProofRun) -> crate::preflight::ServerFacts {
        crate::preflight::ServerFacts {
            nonce_database_listed: false,
            shared_preload_libraries: String::new(),
            session_preload_libraries: "auto_explain".to_owned(),
            auto_explain_setting: None,
            proof_setting: Some(run.nonce.clone()),
        }
    }

    /// The seeding SQL, the readback, the explicit listing and both modes over the real
    /// server: one marked request per query, every hybrid ordinal the embedder's own call
    /// count, and a record the guard accepts.
    #[tokio::test(flavor = "multi_thread")]
    async fn each_scenario_sends_one_marked_request_per_query_and_yields_an_acceptable_record() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let state = EmbedderState::new(&corpus, true);
        let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
        let token = f.token("user", "core:read notes:read", "/api", f.home);
        seed(&f, &corpus).await.unwrap();
        let seeded = vec![
            read_counts(&f, f.home).await.unwrap(),
            read_counts(&f, f.other).await.unwrap(),
        ];
        let listing = measure_listing(&f, &state, &corpus).await.unwrap();
        assert_eq!(listing.kind, ListingKind::Explicit);
        assert_eq!((listing.items, listing.matching), (2_000, 2_000));
        assert_eq!(
            seeded
                .iter()
                .map(|c| (c.documents, c.embeddings, c.viewer_tuples))
                .collect::<Vec<_>>(),
            [(4_000, 4_000, 2_000), (0, 0, 0)]
        );
        assert_eq!(seeded[0].household, f.home.to_string());
        assert_eq!(listing.household, f.home.to_string());

        for scenario in [Scenario::Lexical, Scenario::HybridExact] {
            let run = proof_run(scenario);
            let before = state.calls();

            let requests = prove(&f, &token, &state, &corpus, &run.nonce, scenario, &listing)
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
                let visible = corpus.visible_docs();
                for request in &requests {
                    let plain =
                        rank_visible(&visible, corpus.query_vector(request.query)).len() as u64;
                    assert_eq!(
                        (request.within_distance, request.within_distance_unmarked),
                        (Some(plain), Some(plain)),
                        "query {}: the marker changed the candidates within max_distance",
                        request.query
                    );
                }
            } else {
                for request in &requests {
                    let probe = request
                        .unmarked_lexical
                        .as_ref()
                        .expect("a lexical request is probed without the marker");
                    assert_eq!(
                        (probe.text.as_str(), probe.same_order, probe.same_scores),
                        (Corpus::term(request.query).as_str(), true, true),
                        "query {}: the marker changed the lexical order or scores",
                        request.query
                    );
                }
            }
            assert!(requests.iter().all(|r| r.visible == listing.matching));
            let ordering = proved_ordering(&f, &token, &state, &corpus, scenario);
            let record = ProofRecord {
                nonce: run.nonce.clone(),
                build: run.build,
                scenario: scenario.name().to_owned(),
                revision: run.revision.clone(),
                tree: run.tree.clone(),
                inputs: run.inputs.clone(),
                server: server_facts(&run),
                seeded: seeded.clone(),
                listing: listing.clone(),
                requests,
                ordering,
            };
            check_record(&record, &run)
                .unwrap_or_else(|error| panic!("{}: {error}", scenario.name()));
        }
        f.stop().await;
    }

    /// One viewer tuple for an object that is not a seeded document and ten viewer tuples
    /// fewer make the tuple count 1,991 and the listing 1,991 objects, 1,990 of them seeded:
    /// `visible` is the listing's matching count, neither the tuple count nor the scenario's
    /// 2,000, and the record is refused.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tuple_the_seed_does_not_hold_changes_the_listing_not_the_visible_count() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let state = EmbedderState::new(&corpus, true);
        let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
        let token = f.token("user", "core:read notes:read", "/api", f.home);
        seed(&f, &corpus).await.unwrap();
        let mut tx = ModuleTxSource::core(f.db().clone())
            .begin(&TxScope::for_job(f.home, "search.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.authz_tuples \
               (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
             VALUES ($1, $2, 'notes/note', $3, 'viewer', 'core/account', $4, now())",
        )
        .bind(Uuid::now_v7())
        .bind(f.home)
        .bind(Uuid::now_v7())
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM core.authz_tuples WHERE id IN ( \
               SELECT id FROM core.authz_tuples \
               WHERE household_id = $1 AND subject_id = $2 AND relation = 'viewer' \
               ORDER BY id LIMIT 10)",
        )
        .bind(f.home)
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let counts = read_counts(&f, f.home).await.unwrap();
        let listing = measure_listing(&f, &state, &corpus).await.unwrap();
        assert_eq!(counts.viewer_tuples, 1_991);
        assert_eq!((listing.items, listing.matching), (1_991, 1_990));
        let run = proof_run(Scenario::Lexical);
        let requests = prove(
            &f,
            &token,
            &state,
            &corpus,
            &run.nonce,
            run.scenario,
            &listing,
        )
        .unwrap();
        assert!(requests.iter().all(|r| r.visible == 1_990));
        let record = ProofRecord {
            nonce: run.nonce.clone(),
            build: run.build,
            scenario: run.scenario.name().to_owned(),
            revision: run.revision.clone(),
            tree: run.tree.clone(),
            inputs: run.inputs.clone(),
            server: server_facts(&run),
            seeded: vec![counts, read_counts(&f, f.other).await.unwrap()],
            listing,
            requests,
            ordering: Vec::new(),
        };
        assert!(check_record(&record, &run).is_err());
        f.stop().await;
    }

    #[test]
    fn a_page_of_the_ranking_is_its_hundred_items_from_its_own_offset() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let visible = corpus.visible_docs();
        let ranked = rank_visible(&visible, corpus.query_vector(0));
        assert!(ranked.len() >= 2 * ORDER_PAGE);
        let id = |position: usize| corpus.doc(ranked[position].index).object_id;

        let first = expected_page(&corpus, &ranked, 0);
        let second = expected_page(&corpus, &ranked, 1);

        assert_eq!((first.len(), second.len()), (ORDER_PAGE, ORDER_PAGE));
        assert_eq!(
            (first[0], first[ORDER_PAGE - 1]),
            (id(0), id(ORDER_PAGE - 1))
        );
        assert_eq!(
            (second[0], second[ORDER_PAGE - 1]),
            (id(ORDER_PAGE), id(2 * ORDER_PAGE - 1))
        );
        let past = ranked.len() / ORDER_PAGE + 1;
        assert_eq!(expected_page(&corpus, &ranked, past), Vec::<Uuid>::new());
    }

    #[test]
    fn a_page_is_the_rankings_only_when_its_ids_are_that_page_in_order() {
        let corpus = Corpus::new(EXACT_TOTAL);
        let ranked = rank_visible(&corpus.visible_docs(), corpus.query_vector(1));
        let second = expected_page(&corpus, &ranked, 1);
        let judged = |page: usize, ids: &[Uuid]| ordering_page(&corpus, &ranked, (1, page), 7, ids);

        let right = judged(1, &second);
        assert_eq!(
            (
                right.query,
                right.page,
                right.ordinal,
                right.returned,
                right.same_ids
            ),
            (1, 1, 7, ORDER_PAGE as u64, true)
        );
        assert_eq!(right.within_distance, ranked.len() as u64);
        let mut swapped = second.clone();
        swapped.swap(0, 1);
        assert!(
            !judged(1, &swapped).same_ids,
            "the same ids in another order"
        );
        assert!(
            !judged(0, &second).same_ids,
            "the second page's ids on the first"
        );
        assert!(!judged(1, &second[1..]).same_ids, "a short page");
        let short = judged(1, &second[1..]);
        assert_eq!(short.returned, ORDER_PAGE as u64 - 1);
    }
}
