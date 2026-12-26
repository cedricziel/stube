//! The fixture module, the seeding and the measured requests of the latency gate (task 2.7,
//! "Harness"). The server is the real in-process one from the parity fixture; only the
//! embedder, which no production module contributes, is the harness's own.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::search::{EmbeddingSpace, QueryEmbedder, SearchError};
use uuid::Uuid;

use crate::parity::{Fixture, SearchNotes};
use crate::seed::{Corpus, DIM, mark};
use crate::stats::QUERIES;

/// The embedding space of the fixture embedder.
pub(crate) const SPACE: &str = "latency-space";
/// `seed::MAX_DISTANCE` as the SDK carries it.
const SPACE_MAX_DISTANCE: f32 = 0.3;
/// Documents and embeddings per seeding transaction.
const BATCH: usize = 1_000;
/// The page size of every measured request.
const PAGE: u32 = 20;

/// What the embedder hands out: query vectors and, when marking, a call counter.
#[derive(Debug)]
pub(crate) struct EmbedderState {
    queries: Vec<Vec<f32>>,
    calls: AtomicU32,
    marking: bool,
    /// The harness module's context, set when the server starts it: the proof child lists
    /// objects through the module's own `authz` capability.
    ctx: OnceLock<stube_sdk::ModuleCtx>,
}

impl EmbedderState {
    /// The embedder over `corpus`'s query vectors. When `marking`, call number `n` returns
    /// the vector marked with the ordinal `n`, so a logged vector names its request.
    pub(crate) fn new(corpus: &Corpus, marking: bool) -> Arc<Self> {
        Arc::new(Self {
            queries: (0..QUERIES)
                .map(|q| corpus.query_vector(q).to_vec())
                .collect(),
            calls: AtomicU32::new(0),
            marking,
            ctx: OnceLock::new(),
        })
    }

    /// The harness module's context, once the server has started the module.
    pub(crate) fn ctx(&self) -> Option<&stube_sdk::ModuleCtx> {
        self.ctx.get()
    }

    /// Embedder calls so far; also the ordinal the next call will carry.
    pub(crate) fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }
}

/// The query ordinal a text asks for: the digits after the first `term`.
pub(crate) fn query_ordinal(text: &str) -> Option<usize> {
    let digits = text.split_once("term")?.1.get(..2)?;
    digits.parse().ok().filter(|q| *q < QUERIES)
}

struct LatencyEmbedder(Arc<EmbedderState>);

impl QueryEmbedder for LatencyEmbedder {
    fn space(&self) -> EmbeddingSpace {
        let dimension = u32::try_from(DIM).unwrap_or(u32::MAX);
        EmbeddingSpace::new(SPACE, dimension, SPACE_MAX_DISTANCE)
    }

    fn embed_query<'a>(
        &'a self,
        text: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<f32>, SearchError>> {
        Box::pin(async move {
            let call = self.0.calls.fetch_add(1, Ordering::SeqCst);
            let query = query_ordinal(text)
                .ok_or_else(|| SearchError::InvalidDocument(format!("no query in {text:?}")))?;
            let vector = &self.0.queries[query];
            Ok(if self.0.marking {
                mark(vector, u16::try_from(call).unwrap_or(u16::MAX))
            } else {
                vector.clone()
            })
        })
    }
}

/// The `notes` search module of the parity fixture plus the harness embedder.
pub(crate) struct LatencyNotes(pub(crate) Arc<EmbedderState>);

impl stube_sdk::Module for LatencyNotes {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        <SearchNotes as stube_sdk::Module>::contribute(&SearchNotes, contributions)?;
        let embedder: Box<dyn QueryEmbedder> = Box::new(LatencyEmbedder(Arc::clone(&self.0)));
        contributions.add(embedder);
        Ok(())
    }

    fn start(
        &self,
        ctx: stube_sdk::ModuleCtx,
    ) -> stube_sdk::BoxFuture<'_, Result<(), stube_sdk::ModuleError>> {
        let _ = self.0.ctx.set(ctx);
        Box::pin(async { Ok(()) })
    }
}

fn vector_literal(vector: &[f32]) -> String {
    let values: Vec<String> = vector.iter().map(ToString::to_string).collect();
    format!("[{}]", values.join(","))
}

fn failed(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

/// What the database holds for the household after seeding, read back from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seeded {
    /// Rows of `core.search_documents`.
    pub(crate) documents: i64,
    /// Rows of `core.search_embeddings` in [`SPACE`].
    pub(crate) embeddings: i64,
    /// Viewer tuples of the measured account.
    pub(crate) viewer_tuples: i64,
}

/// Inserts `corpus` for the fixture household: documents, embeddings and viewer tuples for
/// the visible documents, in batches, then reads the counts back.
pub(crate) async fn seed(f: &Fixture, corpus: &Corpus) -> Result<Seeded, String> {
    let source = ModuleTxSource::core(f.db().clone());
    let scope = TxScope::for_job(f.home, "search.test");
    let mut docs = corpus.docs().peekable();
    while docs.peek().is_some() {
        let batch: Vec<_> = docs.by_ref().take(BATCH).collect();
        let ids: Vec<Uuid> = batch.iter().map(|d| d.object_id).collect();
        let titles: Vec<&str> = batch.iter().map(|d| d.title.as_str()).collect();
        let bodies: Vec<&str> = batch.iter().map(|d| d.body.as_str()).collect();
        let secs: Vec<i64> = batch.iter().map(|d| d.updated_secs).collect();
        let vectors: Vec<String> = batch.iter().map(|d| vector_literal(&d.vector)).collect();
        let visible: Vec<Uuid> = batch
            .iter()
            .filter(|d| d.visible)
            .map(|d| d.object_id)
            .collect();
        let tuple_ids: Vec<Uuid> = visible.iter().map(|_| Uuid::now_v7()).collect();

        let mut tx = source.begin(&scope).await.map_err(failed)?;
        sqlx::query(
            "INSERT INTO core.search_documents \
               (household_id, object_id, kind, revision, title, body, lang, facets, \
                created_at, updated_at, generation, tsv, fold) \
             SELECT $1, x.o, 'notes/note', 1, x.t, x.b, 'simple', '{}'::jsonb, e.at, e.at, 1, \
                    core.search_tsv3('simple', x.t, x.b), $6 \
             FROM unnest($2::uuid[], $3::text[], $4::text[], $5::bigint[]) AS x(o, t, b, u), \
                  LATERAL (SELECT timestamptz '2026-01-01 00:00:00+00' \
                                  + x.u * interval '1 second' AS at) e",
        )
        .bind(f.home)
        .bind(&ids)
        .bind(&titles)
        .bind(&bodies)
        .bind(&secs)
        .bind(stube_search::INDEX_FOLD)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        sqlx::query(
            "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
             SELECT $1, x.o, $2, x.v::vector FROM unnest($3::uuid[], $4::text[]) AS x(o, v)",
        )
        .bind(f.home)
        .bind(SPACE)
        .bind(&ids)
        .bind(&vectors)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        sqlx::query(
            "INSERT INTO core.authz_tuples \
               (id, household_id, object_type, object_id, relation, subject_type, \
                subject_id, created_at) \
             SELECT x.i, $1, 'notes/note', x.o, 'viewer', 'core/account', $2, now() \
             FROM unnest($3::uuid[], $4::uuid[]) AS x(i, o)",
        )
        .bind(f.home)
        .bind(f.account)
        .bind(&tuple_ids)
        .bind(&visible)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        tx.commit().await.map_err(failed)?;
    }
    read_back(f).await
}

async fn read_back(f: &Fixture) -> Result<Seeded, String> {
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "search.test"))
        .await
        .map_err(failed)?;
    let documents =
        sqlx::query_scalar("SELECT count(*) FROM core.search_documents WHERE household_id = $1")
            .bind(f.home)
            .fetch_one(tx.conn())
            .await
            .map_err(failed)?;
    let embeddings = sqlx::query_scalar(
        "SELECT count(*) FROM core.search_embeddings WHERE household_id = $1 AND space = $2",
    )
    .bind(f.home)
    .bind(SPACE)
    .fetch_one(tx.conn())
    .await
    .map_err(failed)?;
    let viewer_tuples = sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_tuples \
         WHERE household_id = $1 AND subject_id = $2 AND relation = 'viewer'",
    )
    .bind(f.home)
    .bind(f.account)
    .fetch_one(tx.conn())
    .await
    .map_err(failed)?;
    Ok(Seeded {
        documents,
        embeddings,
        viewer_tuples,
    })
}

/// The retrieval mode of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `mode=lexical`.
    Lexical,
    /// `mode=hybrid`.
    Hybrid,
    /// `mode=semantic`.
    Semantic,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Lexical => "lexical",
            Self::Hybrid => "hybrid",
            Self::Semantic => "semantic",
        }
    }
}

/// Percent-encodes everything but unreserved characters.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// One answered request.
#[derive(Debug)]
pub(crate) struct Answer {
    /// The object ids of the page, in order.
    pub(crate) ids: Vec<Uuid>,
    /// The `score` of each item, in the same order.
    pub(crate) scores: Vec<f64>,
    /// The sealed cursor of the next page, if there is one.
    pub(crate) next_cursor: Option<String>,
    /// Wall time from just before sending to the body fully read.
    pub(crate) micros: u64,
}

/// `GET /api/v1/search` as the measured caller, timed on the client's monotonic clock.
pub(crate) fn search(f: &Fixture, token: &str, text: &str, mode: Mode) -> Result<Answer, String> {
    search_page(f, token, text, mode, PAGE, None)
}

/// One page of `limit` items, after `cursor` when given. A rejected cursor is an error.
pub(crate) fn search_page(
    f: &Fixture,
    token: &str,
    text: &str,
    mode: Mode,
    limit: u32,
    cursor: Option<&str>,
) -> Result<Answer, String> {
    let after = cursor.map_or_else(String::new, |cursor| format!("&cursor={}", encode(cursor)));
    let path = format!(
        "/api/v1/search?query={}&mode={}&limit={limit}{after}",
        encode(text),
        mode.name()
    );
    let started = Instant::now();
    let reply = f.rest(token, "GET", &path, None);
    let micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    if reply.status != 200 {
        return Err(format!("{path}: status {}: {}", reply.status, reply.text));
    }
    let items = reply.body["items"]
        .as_array()
        .ok_or_else(|| format!("{path}: no items"))?;
    let ids = items
        .iter()
        .filter_map(|item| item["id"].as_str()?.rsplit(':').next()?.parse().ok())
        .collect();
    let scores = items
        .iter()
        .map(|item| {
            item["score"]
                .as_f64()
                .ok_or_else(|| format!("{path}: an item has no score"))
        })
        .collect::<Result<_, _>>()?;
    let next_cursor = reply.body["next_cursor"].as_str().map(str::to_owned);
    Ok(Answer {
        ids,
        scores,
        next_cursor,
        micros,
    })
}

/// One block: `warmups` discarded requests, then `measured` timed ones, per query, strictly
/// one at a time. Returns microseconds as `[query][sample]`.
pub(crate) fn run_block(
    f: &Fixture,
    token: &str,
    mode: Mode,
    warmups: usize,
    measured: usize,
) -> Result<Vec<Vec<u64>>, String> {
    (0..QUERIES)
        .map(|q| {
            let text = Corpus::term(q);
            for _ in 0..warmups {
                search(f, token, &text, mode)?;
            }
            (0..measured)
                .map(|_| search(f, token, &text, mode).map(|answer| answer.micros))
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_read_from_the_term() {
        assert_eq!(query_ordinal("term05"), Some(5));
        assert_eq!(query_ordinal("term19 or zqabc12345x1"), Some(19));
        assert_eq!(query_ordinal("term20"), None);
        assert_eq!(query_ordinal("hello"), None);
    }

    #[test]
    fn text_is_percent_encoded() {
        assert_eq!(encode("term05 or zq-a.b_c~"), "term05%20or%20zq-a.b_c~");
        assert_eq!(encode("a&b=c"), "a%26b%3Dc");
    }

    #[tokio::test]
    async fn marking_counts_calls_and_names_each_one() {
        let corpus = Corpus::new(crate::seed::EXACT_TOTAL);
        let state = EmbedderState::new(&corpus, true);
        let embedder = LatencyEmbedder(Arc::clone(&state));

        let first = embedder.embed_query("term03").await.unwrap();
        let second = embedder.embed_query("term03").await.unwrap();

        assert_eq!(state.calls(), 2);
        assert_eq!(crate::seed::decode_marker(&vector_literal(&first)), Some(0));
        assert_eq!(
            crate::seed::decode_marker(&vector_literal(&second)),
            Some(1)
        );
        let plain = LatencyEmbedder(EmbedderState::new(&corpus, false));
        assert_eq!(
            plain.embed_query("term03").await.unwrap(),
            corpus.query_vector(3)
        );
    }

    /// The refold job rewrites rows of an older index version and then reindexes the
    /// household, whose sweep deletes rows no module lists: seeded rows must not look old.
    #[tokio::test(flavor = "multi_thread")]
    async fn seeded_documents_are_in_the_current_index_version() {
        let corpus = Corpus::new(crate::seed::EXACT_TOTAL);
        let state = EmbedderState::new(&corpus, false);
        let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
        seed(&f, &corpus).await.unwrap();

        let mut tx = ModuleTxSource::core(f.db().clone())
            .begin(&TxScope::for_job(f.home, "search.test"))
            .await
            .unwrap();
        let old: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.search_documents WHERE fold < $1")
                .bind(stube_search::INDEX_FOLD)
                .fetch_one(tx.conn())
                .await
                .unwrap();

        assert_eq!(old, 0);
        f.stop().await;
    }

    #[test]
    fn the_space_carries_the_corpus_max_distance() {
        assert!((f64::from(SPACE_MAX_DISTANCE) - crate::seed::MAX_DISTANCE).abs() < 1e-6);
    }

    /// The seeding SQL, the explicit-listing caller and both modes over the real server, on
    /// the exact-arm corpus and a few requests per query (the gate runs 110 per query).
    #[tokio::test(flavor = "multi_thread")]
    async fn the_corpus_seeds_and_both_modes_answer_the_visible_caller() {
        let corpus = Corpus::new(crate::seed::EXACT_TOTAL);
        let state = EmbedderState::new(&corpus, false);
        let f = Fixture::with_modules(vec![Box::new(LatencyNotes(Arc::clone(&state)))]).await;
        let token = f.token("user", "core:read notes:read", "/api", f.home);

        let seeded = seed(&f, &corpus).await.unwrap();

        assert_eq!(
            seeded,
            Seeded {
                documents: 4_000,
                embeddings: 4_000,
                viewer_tuples: 2_000
            }
        );
        let visible: std::collections::BTreeSet<Uuid> = corpus
            .docs()
            .filter(|doc| doc.visible)
            .map(|doc| doc.object_id)
            .collect();
        for mode in [Mode::Lexical, Mode::Hybrid] {
            let before = state.calls();
            let answer = search(&f, &token, &Corpus::term(4), mode).unwrap();
            assert_eq!(answer.ids.len(), PAGE as usize, "{mode:?}");
            assert!(answer.ids.iter().all(|id| visible.contains(id)), "{mode:?}");
            let expected_calls = u32::from(mode == Mode::Hybrid);
            assert_eq!(state.calls() - before, expected_calls, "{mode:?}");
        }
        let block = run_block(&f, &token, Mode::Hybrid, 1, 2).unwrap();
        assert_eq!(block.len(), QUERIES);
        assert!(block.iter().all(|samples| samples.len() == 2));
        f.stop().await;
    }
}
