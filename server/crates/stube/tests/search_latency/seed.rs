//! The deterministic synthetic corpus of the latency gate (task 2.7, "Caller and fixture").
//!
//! Every document, vector and query is a pure function of [`SEED`], so both builds see
//! identical data. The first [`MARKER_DIMS`] components of every seeded vector are zero:
//! the proof embedder writes a per-call sign pattern there, which `auto_explain` logs as the
//! leading part of the bound vector and which leaves every dot product unchanged.

use std::fmt::Write as _;

use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::stats::QUERIES;

/// Vector dimension of the fixture embedding space.
pub(crate) const DIM: usize = 64;
/// Leading components reserved for the per-call marker.
pub(crate) const MARKER_DIMS: usize = 16;
/// Magnitude of each marker component.
pub(crate) const MARKER_EPS: f32 = 0.01;
/// Documents visible to the measured caller; at least `DEPTH`, at most `prefilter_limit`.
pub(crate) const VISIBLE: usize = 2_000;
/// Embeddings in the exact-arm scenarios (at most `exact_scan_max`).
pub(crate) const EXACT_TOTAL: usize = 4_000;
/// Embeddings in the HNSW-arm scenario (more than `exact_scan_max`).
pub(crate) const HNSW_TOTAL: usize = 50_001;
/// `max_distance` of the fixture space.
pub(crate) const MAX_DISTANCE: f64 = 0.3;
/// `200 + budget` at the default budget of 600.
pub(crate) const DEPTH: usize = 800;
/// The seed of every generator below, chosen with `find_seed`: the first of 0 to 63
/// whose corpus passes every check in `tests::check`.
pub(crate) const SEED: u64 = 0;
/// Adjacent ranked distances at the measured cuts must differ by more than this.
pub(crate) const MIN_CUT_GAP: f64 = 1e-6;

const _: () = assert!(
    EXACT_TOTAL <= 50_000,
    "the exact arm needs at most exact_scan_max"
);
const _: () = assert!(
    HNSW_TOTAL > 50_000,
    "the HNSW arm needs more than exact_scan_max"
);
const _: () = assert!(VISIBLE >= DEPTH && VISIBLE <= 20_000);

const VISIBILITY_STRIDE: usize = 7919;
const TERM_PROBABILITY: f64 = 0.5;

/// `SplitMix64`: a small, stable generator, so the corpus never depends on a crate version.
struct Rng(u64);

impl Rng {
    /// An independent stream per `(seed, stream)`: the stream number is hashed first, so
    /// neighbouring streams never overlap.
    fn for_stream(seed: u64, stream: u64) -> Self {
        Self(seed ^ Self(stream).next_u64())
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)` with 53 bits.
    #[expect(clippy::cast_precision_loss, reason = "53-bit integer to f64 is exact")]
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Standard normal by Box-Muller.
    fn gaussian(&mut self) -> f64 {
        let radius = (-2.0 * (1.0 - self.unit()).ln()).sqrt();
        radius * (std::f64::consts::TAU * self.unit()).cos()
    }

    /// A random unit vector over the content components.
    fn direction(&mut self) -> Vec<f64> {
        let raw: Vec<f64> = (MARKER_DIMS..DIM).map(|_| self.gaussian()).collect();
        let norm = raw.iter().map(|x| x * x).sum::<f64>().sqrt();
        raw.into_iter().map(|x| x / norm).collect()
    }
}

/// Pads content components with the zero marker components and rounds to `f32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the stored precision is f32"
)]
fn embed(content: &[f64]) -> Vec<f32> {
    let norm = content.iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut vector = vec![0.0_f32; MARKER_DIMS];
    vector.extend(content.iter().map(|x| (x / norm) as f32));
    vector
}

/// One synthetic document.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Doc {
    /// The position in the corpus.
    pub(crate) index: usize,
    /// A deterministic UUIDv7-shaped id.
    pub(crate) object_id: Uuid,
    /// The title.
    pub(crate) title: String,
    /// The body, holding `term<NN>` for each query the document matches lexically.
    pub(crate) body: String,
    /// The embedding, with zero marker components.
    pub(crate) vector: Vec<f32>,
    /// Whether the measured caller holds a viewer tuple.
    pub(crate) visible: bool,
    /// Seconds after the corpus epoch: distinct per document and increasing with `index`.
    pub(crate) updated_secs: i64,
    /// The queries whose term the body holds.
    pub(crate) terms: Vec<usize>,
}

/// Distances to any query this close to `MAX_DISTANCE` are resampled away, so the marker's
/// small norm shift (below 0.001) cannot move a document across the boundary.
const BOUNDARY_MARGIN: f64 = 0.002;

/// The corpus of one scenario: `total` documents, each with one embedding.
#[derive(Debug, Clone)]
pub(crate) struct Corpus {
    /// Documents, and embeddings, in the household and space.
    pub(crate) total: usize,
    seed: u64,
    base: Vec<f64>,
    queries: Vec<Vec<f32>>,
}

impl Corpus {
    /// The query text for query `q`; the embedder and the lexical statement both read it.
    pub(crate) fn term(q: usize) -> String {
        format!("term{q:02}")
    }

    /// The corpus of `total` documents under [`SEED`].
    pub(crate) fn new(total: usize) -> Self {
        Self::with_seed(total, SEED)
    }

    fn with_seed(total: usize, seed: u64) -> Self {
        let base = Rng::for_stream(seed, u64::MAX).direction();
        let queries = (0..QUERIES)
            .map(|q| {
                let jitter = Rng::for_stream(seed, u64::MAX - 1 - q as u64).direction();
                let content: Vec<f64> = base
                    .iter()
                    .zip(&jitter)
                    .map(|(base, jitter)| base + 0.15 * jitter)
                    .collect();
                embed(&content)
            })
            .collect();
        Self {
            total,
            seed,
            base,
            queries,
        }
    }

    /// The unmarked, unit-norm query vector of query `q`: close to the document cluster
    /// and to every other query.
    pub(crate) fn query_vector(&self, q: usize) -> &[f32] {
        &self.queries[q]
    }

    /// Document `index`.
    pub(crate) fn doc(&self, index: usize) -> Doc {
        let mut rng = Rng::for_stream(self.seed, index as u64);
        let terms: Vec<usize> = (0..QUERIES)
            .filter(|_| rng.unit() < TERM_PROBABILITY)
            .collect();
        let vector = loop {
            let spread = 0.2 + 1.2 * rng.unit();
            let content: Vec<f64> = self
                .base
                .iter()
                .zip(rng.direction())
                .map(|(base, noise)| base + spread * noise)
                .collect();
            let vector = embed(&content);
            let near_boundary = self.queries.iter().any(|query| {
                (cosine_distance(&vector, query) - MAX_DISTANCE).abs() < BOUNDARY_MARGIN
            });
            if !near_boundary {
                break vector;
            }
        };
        let words: Vec<String> = terms.iter().map(|&q| Self::term(q)).collect();
        Doc {
            index,
            object_id: Uuid::from_u128((0x0192_0000_0000_7000_8000_u128 << 48) | index as u128),
            title: format!("Latency note {index:06}"),
            body: format!("synthetic filler {}", words.join(" ")),
            vector,
            visible: index * VISIBILITY_STRIDE % self.total < VISIBLE,
            updated_secs: i64::try_from(index).unwrap_or(i64::MAX),
            terms,
        }
    }

    /// Every document in order.
    pub(crate) fn docs(&self) -> impl Iterator<Item = Doc> + '_ {
        (0..self.total).map(|index| self.doc(index))
    }

    /// The documents the measured caller can see.
    pub(crate) fn visible_docs(&self) -> Vec<Doc> {
        self.docs().filter(|doc| doc.visible).collect()
    }
}

/// `vector` with its marker components set to the sign pattern of `ordinal`.
pub(crate) fn mark(vector: &[f32], ordinal: u16) -> Vec<f32> {
    let mut marked = vector.to_vec();
    for (bit, slot) in marked.iter_mut().take(MARKER_DIMS).enumerate() {
        *slot = if ordinal >> bit & 1 == 1 {
            MARKER_EPS
        } else {
            -MARKER_EPS
        };
    }
    marked
}

/// The ordinal in the leading components of a logged vector parameter such as `'[0.01,-0.01,...'`.
pub(crate) fn decode_marker(parameter: &str) -> Option<u16> {
    let start = parameter.find('[')? + 1;
    let mut ordinal = 0_u16;
    let mut values = parameter[start..].split(',');
    for bit in 0..MARKER_DIMS {
        let value: f32 = values.next()?.trim().trim_matches('\'').parse().ok()?;
        if (value.abs() - MARKER_EPS).abs() > 1e-6 {
            return None;
        }
        ordinal |= u16::from(value > 0.0) << bit;
    }
    Some(ordinal)
}

/// One brute-force semantic hit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hit {
    /// The document position.
    pub(crate) index: usize,
    /// Cosine distance to the query vector.
    pub(crate) distance: f64,
}

/// Cosine distance, as pgvector's `<=>` defines it.
pub(crate) fn cosine_distance(a: &[f32], b: &[f32]) -> f64 {
    let dot: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum();
    let norm = |v: &[f32]| v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt();
    1.0 - dot / (norm(a) * norm(b))
}

/// The visible documents within `MAX_DISTANCE` of `vector`, in the order the semantic
/// statement returns them: distance, then `updated_at` DESC, then `object_id` DESC.
pub(crate) fn rank_visible(visible: &[Doc], vector: &[f32]) -> Vec<Hit> {
    let mut hits: Vec<(Hit, i64, Uuid)> = visible
        .iter()
        .map(|doc| {
            let hit = Hit {
                index: doc.index,
                distance: cosine_distance(&doc.vector, vector),
            };
            (hit, doc.updated_secs, doc.object_id)
        })
        .filter(|(hit, _, _)| hit.distance <= MAX_DISTANCE)
        .collect();
    hits.sort_by(|a, b| {
        a.0.distance
            .total_cmp(&b.0.distance)
            .then(b.1.cmp(&a.1))
            .then(b.2.cmp(&a.2))
    });
    hits.into_iter().map(|(hit, _, _)| hit).collect()
}

/// What the corpus holds, recorded with every run: counts and a content hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlobManifest {
    /// Documents.
    pub(crate) docs: usize,
    /// Embeddings, one per document.
    pub(crate) embeddings: usize,
    /// Viewer tuples.
    pub(crate) visible: usize,
    /// Visible lexical matches per query.
    pub(crate) lexical_matches: Vec<usize>,
    /// SHA-256 over every document's text, flags and vector bits.
    pub(crate) sha256: String,
}

impl BlobManifest {
    /// Reads the whole corpus once.
    pub(crate) fn of(corpus: &Corpus) -> Self {
        let mut hasher = Sha256::new();
        let mut visible = 0;
        let mut lexical_matches = vec![0; QUERIES];
        for doc in corpus.docs() {
            hasher.update(format!(
                "{}|{}|{}|{}|{}\n",
                doc.index, doc.title, doc.body, doc.visible, doc.updated_secs
            ));
            for component in &doc.vector {
                hasher.update(component.to_bits().to_le_bytes());
            }
            if doc.visible {
                visible += 1;
                for &q in &doc.terms {
                    lexical_matches[q] += 1;
                }
            }
        }
        Self {
            docs: corpus.total,
            embeddings: corpus.total,
            visible,
            lexical_matches,
            sha256: hasher
                .finalize()
                .iter()
                .fold(String::new(), |mut hex, byte| {
                    let _ = write!(hex, "{byte:02x}");
                    hex
                }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact() -> Corpus {
        Corpus::new(EXACT_TOTAL)
    }

    /// Every property the gate relies on, for `corpus`'s seed: `Ok` or the first violation.
    fn check(corpus: &Corpus) -> Result<(), String> {
        let visible = corpus.visible_docs();
        let manifest = BlobManifest::of(corpus);
        for (q, matches) in manifest.lexical_matches.iter().enumerate() {
            if *matches < DEPTH {
                return Err(format!("query {q}: {matches} lexical matches"));
            }
            let plain = rank_visible(&visible, corpus.query_vector(q));
            if plain.len() < DEPTH {
                return Err(format!("query {q}: {} semantic candidates", plain.len()));
            }
            for cut in [200, DEPTH] {
                let gap = plain[cut].distance - plain[cut - 1].distance;
                if gap <= MIN_CUT_GAP {
                    return Err(format!("query {q}, cut {cut}: gap {gap:e}"));
                }
            }
            let marked = rank_visible(&visible, &mark(corpus.query_vector(q), 0xa5a5));
            let order = |hits: &[Hit]| hits.iter().map(|hit| hit.index).collect::<Vec<_>>();
            if order(&plain) != order(&marked) {
                return Err(format!(
                    "query {q}: the marker changed the candidate set or order"
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn the_corpus_is_a_pure_function_of_the_seed() {
        let (a, b) = (exact(), exact());

        assert_eq!(a.doc(1234), b.doc(1234));
        assert_eq!(a.query_vector(3), b.query_vector(3));
        assert_ne!(a.doc(1).vector, a.doc(2).vector);
        assert_eq!(BlobManifest::of(&a), BlobManifest::of(&b));
    }

    #[test]
    fn scenarios_have_the_stated_counts() {
        let manifest = BlobManifest::of(&exact());
        assert_eq!(
            (manifest.docs, manifest.embeddings, manifest.visible),
            (4_000, 4_000, VISIBLE)
        );

        let hnsw = Corpus::new(HNSW_TOTAL);
        let visible = hnsw.docs().filter(|doc| doc.visible).count();
        assert_eq!(visible, VISIBLE);
    }

    #[test]
    fn the_seed_gives_depth_distinct_cuts_and_a_marker_that_keeps_the_candidate_set() {
        assert_eq!(check(&exact()), Ok(()));
    }

    #[test]
    fn the_marker_round_trips() {
        let corpus = exact();
        let literal = |v: &[f32]| {
            format!(
                "[{}]",
                v.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        for ordinal in [0_u16, 1, 255, 4660, u16::MAX] {
            let marked = mark(corpus.query_vector(0), ordinal);
            assert_eq!(
                decode_marker(&format!("'{}'", literal(&marked))),
                Some(ordinal)
            );
        }
        assert_eq!(decode_marker("'[0.5,0.5]'"), None, "not a marker");
    }

    #[test]
    fn seeded_vectors_keep_the_marker_components_zero() {
        let doc = exact().doc(0);
        assert!(doc.vector[..MARKER_DIMS].iter().all(|x| *x == 0.0));
        assert_eq!(doc.vector.len(), DIM);
    }

    /// Tries seeds 0 to 63 and writes each verdict to `search-latency-seed-search.txt` in
    /// the temp directory; run by hand after changing the recipe:
    /// `cargo test -p stube --test search_latency find_seed -- --ignored`.
    #[test]
    #[ignore = "a development aid for choosing SEED, not a check"]
    fn find_seed() {
        let verdicts: Vec<(u64, Result<(), String>)> = (0..64_u64)
            .map(|seed| (seed, check(&Corpus::with_seed(EXACT_TOTAL, seed))))
            .collect();
        let mut report = String::new();
        for (seed, result) in &verdicts {
            let _ = writeln!(report, "seed {seed}: {result:?}");
        }
        std::fs::write(
            std::env::temp_dir().join("search-latency-seed-search.txt"),
            report,
        )
        .unwrap();
        assert!(
            verdicts.iter().any(|(_, result)| result.is_ok()),
            "no seed below 64 passes"
        );
    }
}
