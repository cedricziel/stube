//! The deterministic synthetic corpus of the latency gate (task 2.7, "Caller and fixture").
//!
//! Every document, vector and query is a pure function of [`SEED`], so both builds see
//! identical data. The first [`MARKER_DIMS`] components of every seeded vector are zero:
//! the proof embedder writes a per-call sign pattern there, which `auto_explain` logs as the
//! leading part of the bound vector and which leaves every dot product unchanged.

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
/// The seed of every generator below.
pub(crate) const SEED: u64 = 0x5eed_1a7e;
/// Adjacent ranked distances at the measured cuts must differ by more than this.
pub(crate) const MIN_CUT_GAP: f64 = 1e-6;

const VISIBILITY_STRIDE: usize = 7919;
const TERM_PROBABILITY: f64 = 0.5;

/// SplitMix64: a small, stable generator, so the corpus never depends on a crate version.
struct Rng(u64);

impl Rng {
    fn for_stream(seed: u64, stream: u64) -> Self {
        let mut rng = Self(seed ^ stream.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        rng.next_u64();
        rng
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

/// The corpus of one scenario: `total` documents, each with one embedding.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Corpus {
    /// Documents, and embeddings, in the household and space.
    pub(crate) total: usize,
}

impl Corpus {
    /// The query text for query `q`; the embedder and the lexical statement both read it.
    pub(crate) fn term(q: usize) -> String {
        format!("term{q:02}")
    }

    fn base() -> Vec<f64> {
        Rng::for_stream(SEED, u64::MAX).direction()
    }

    /// The unmarked, unit-norm query vector of query `q`: close to the document cluster
    /// and to every other query.
    pub(crate) fn query_vector(q: usize) -> Vec<f32> {
        let mut rng = Rng::for_stream(SEED, u64::MAX - 1 - q as u64);
        let jitter = rng.direction();
        let content: Vec<f64> = Self::base()
            .iter()
            .zip(&jitter)
            .map(|(base, jitter)| base + 0.15 * jitter)
            .collect();
        embed(&content)
    }

    /// Document `index`.
    pub(crate) fn doc(&self, index: usize) -> Doc {
        let mut rng = Rng::for_stream(SEED, index as u64);
        let terms: Vec<usize> = (0..QUERIES)
            .filter(|_| rng.unit() < TERM_PROBABILITY)
            .collect();
        let spread = 0.2 + 1.2 * rng.unit();
        let content: Vec<f64> = Self::base()
            .iter()
            .zip(rng.direction())
            .map(|(base, noise)| base + spread * noise)
            .collect();
        let words: Vec<String> = terms.iter().map(|&q| Self::term(q)).collect();
        Doc {
            index,
            object_id: Uuid::from_u128((0x0192_0000_0000_7000_8000_u128 << 48) | index as u128),
            title: format!("Latency note {index:06}"),
            body: format!("synthetic filler {}", words.join(" ")),
            vector: embed(&content),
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
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXACT: Corpus = Corpus { total: EXACT_TOTAL };

    #[test]
    fn the_corpus_is_a_pure_function_of_the_seed() {
        assert_eq!(EXACT.doc(1234), EXACT.doc(1234));
        assert_eq!(Corpus::query_vector(3), Corpus::query_vector(3));
        assert_ne!(EXACT.doc(1).vector, EXACT.doc(2).vector);
        assert_eq!(BlobManifest::of(&EXACT), BlobManifest::of(&EXACT));
    }

    #[test]
    fn scenarios_have_the_stated_counts() {
        let exact = BlobManifest::of(&EXACT);
        assert_eq!(
            (exact.docs, exact.embeddings, exact.visible),
            (4_000, 4_000, VISIBLE)
        );
        assert!(
            exact.embeddings <= 50_000,
            "exact arm needs at most exact_scan_max"
        );

        let hnsw = Corpus { total: HNSW_TOTAL };
        let visible = hnsw.docs().filter(|doc| doc.visible).count();
        assert_eq!(visible, VISIBLE);
        assert!(
            HNSW_TOTAL > 50_000,
            "HNSW arm needs more than exact_scan_max"
        );
        assert!((DEPTH..=20_000).contains(&visible));
    }

    #[test]
    fn every_query_has_the_depth_in_lexical_and_semantic_matches() {
        let visible = EXACT.visible_docs();
        for (q, matches) in BlobManifest::of(&EXACT).lexical_matches.iter().enumerate() {
            assert!(*matches >= DEPTH, "query {q}: {matches} lexical matches");
            let within = rank_visible(&visible, &Corpus::query_vector(q));
            assert!(
                within.len() >= DEPTH,
                "query {q}: {} semantic candidates",
                within.len()
            );
        }
    }

    #[test]
    fn distances_at_the_measured_cuts_are_distinct() {
        let visible = EXACT.visible_docs();
        for q in 0..QUERIES {
            let hits = rank_visible(&visible, &Corpus::query_vector(q));
            for cut in [200, DEPTH] {
                let gap = hits[cut].distance - hits[cut - 1].distance;
                assert!(gap > MIN_CUT_GAP, "query {q}, cut {cut}: gap {gap}");
            }
        }
    }

    #[test]
    fn the_marker_round_trips_and_keeps_the_candidate_set() {
        let visible = EXACT.visible_docs();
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
            let marked = mark(&Corpus::query_vector(0), ordinal);
            assert_eq!(
                decode_marker(&format!("'{}'", literal(&marked))),
                Some(ordinal)
            );
        }
        assert_eq!(decode_marker("'[0.5,0.5]'"), None, "not a marker");
        for q in 0..QUERIES {
            let plain = rank_visible(&visible, &Corpus::query_vector(q));
            let marked = rank_visible(&visible, &mark(&Corpus::query_vector(q), 0xa5a5));
            assert_eq!(
                plain.len(),
                marked.len(),
                "query {q}: marker moved the candidate set"
            );
            let order = |hits: &[Hit]| hits.iter().map(|hit| hit.index).collect::<Vec<_>>();
            assert_eq!(
                order(&plain),
                order(&marked),
                "query {q}: marker changed the order"
            );
        }
    }

    #[test]
    fn seeded_vectors_keep_the_marker_components_zero() {
        let doc = EXACT.doc(0);
        assert!(doc.vector[..MARKER_DIMS].iter().all(|x| *x == 0.0));
        assert_eq!(doc.vector.len(), DIM);
    }
}
