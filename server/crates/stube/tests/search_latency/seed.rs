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
/// The seed of every generator below: the first of 0 to 7 whose two corpora pass every
/// check in `tests::check`, as `find_seed` reports.
pub(crate) const SEED: u64 = 0;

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

/// Distances of visible documents to any query this close to `MAX_DISTANCE` are resampled
/// away: the marker's norm shift (below 0.001) and `DISTANCE_ERROR` cannot move a document
/// across the boundary.
const BOUNDARY_MARGIN: f64 = 0.002;

/// Unit roundoff of `f32` round-to-nearest: 2^-24.
const UNIT_ROUNDOFF: f64 = 1.0 / 16_777_216.0;
/// `DIM + 1`: the products and the additions of a `DIM`-term sum, in any order.
const ROUNDING_STEPS: f64 = 65.0;
const _: () = assert!(DIM + 1 == 65, "ROUNDING_STEPS follows DIM");

/// The worst-case error of the cosine distance pgvector 0.8.7 computes.
///
/// `VectorCosineSimilarity` (`vector.c`) accumulates `dot`, `norma` and `normb` in `float`
/// over `dim` terms, then returns `(double) dot / sqrt((double) norma * (double) normb)`, and
/// `cosine_distance` returns `1 - similarity`. The order of the additions is not fixed:
/// the Makefile builds with `-ftree-vectorize -fassociative-math -ffp-contract=fast` and the
/// function is cloned for `default` and `fma` targets, so the lane count, the reduction tree
/// and the use of fused multiply-add depend on the compiler and the CPU. The bound below
/// holds for every order. For any order, a sum of `n` products has
/// `|computed - exact| <= gamma_n * sum |a_i b_i|` with `gamma_n = n u / (1 - n u)`, and
/// `sum |a_i b_i| <= |a| |b|`; the squared norms (non-negative terms) have relative error at
/// most `gamma_n`. With `n = DIM + 1`, the similarity then errs by at most
/// `2 gamma / (1 - gamma)`, plus a few double-precision ulps for the division, square root
/// and `1 - similarity`.
const GAMMA: f64 = ROUNDING_STEPS * UNIT_ROUNDOFF / (1.0 - ROUNDING_STEPS * UNIT_ROUNDOFF);
pub(crate) const DISTANCE_ERROR: f64 = 2.0 * GAMMA / (1.0 - GAMMA) + 1e-15;
/// Two distances order the same in pgvector as in exact arithmetic when they differ by more
/// than `2 * DISTANCE_ERROR`. The marked query shrinks every gap to about 0.9992 of its
/// unmarked value (`1 / sqrt(1 + 16 * MARKER_EPS^2)`); the factor 1.001 covers that.
pub(crate) const ORDER_GUARD: f64 = 2.0 * DISTANCE_ERROR * 1.001;

/// Resampling attempts per visible document before the corpus is judged too dense.
const MAX_ATTEMPTS: usize = 100_000;

/// The corpus of one scenario: `total` documents, each with one embedding.
#[derive(Debug, Clone)]
pub(crate) struct Corpus {
    /// Documents, and embeddings, in the household and space.
    pub(crate) total: usize,
    queries: Vec<Vec<f32>>,
    docs: Vec<Doc>,
}

/// Whether `distance` is more than [`ORDER_GUARD`] from every value in `taken` (sorted).
fn spaced(taken: &[f64], distance: f64) -> bool {
    let at = taken.partition_point(|x| *x < distance);
    let below = at
        .checked_sub(1)
        .is_none_or(|i| distance - taken[i] > ORDER_GUARD);
    let above = taken.get(at).is_none_or(|x| x - distance > ORDER_GUARD);
    below && above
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

    /// Visible documents are accepted one by one: a candidate vector is kept only when, for
    /// every query, its distance is more than [`ORDER_GUARD`] from the distance of every
    /// visible document kept before and more than [`BOUNDARY_MARGIN`] from `MAX_DISTANCE`.
    /// So the ranking of the visible set is strict under any evaluation order of pgvector,
    /// whatever the page boundary or cut.
    fn with_seed(total: usize, seed: u64) -> Self {
        let base = Rng::for_stream(seed, u64::MAX).direction();
        let queries: Vec<Vec<f32>> = (0..QUERIES)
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
        let mut kept: Vec<Vec<f64>> = vec![Vec::new(); QUERIES];
        let mut docs = Vec::with_capacity(total);
        for index in 0..total {
            let mut rng = Rng::for_stream(seed, index as u64);
            let terms: Vec<usize> = (0..QUERIES)
                .filter(|_| rng.unit() < TERM_PROBABILITY)
                .collect();
            let visible = index * VISIBILITY_STRIDE % total < VISIBLE;
            let mut attempts = 0;
            let vector = loop {
                let spread = 0.2 + 1.2 * rng.unit();
                let content: Vec<f64> = base
                    .iter()
                    .zip(rng.direction())
                    .map(|(base, noise)| base + spread * noise)
                    .collect();
                let vector = embed(&content);
                if !visible {
                    break vector;
                }
                let distances: Vec<f64> = queries
                    .iter()
                    .map(|query| cosine_distance(&vector, query))
                    .collect();
                let acceptable = distances.iter().zip(&kept).all(|(distance, taken)| {
                    (distance - MAX_DISTANCE).abs() > BOUNDARY_MARGIN && spaced(taken, *distance)
                });
                if acceptable {
                    for (distance, taken) in distances.iter().zip(&mut kept) {
                        let at = taken.partition_point(|x| x < distance);
                        taken.insert(at, *distance);
                    }
                    break vector;
                }
                attempts += 1;
                assert!(
                    attempts < MAX_ATTEMPTS,
                    "document {index}: corpus too dense for ORDER_GUARD"
                );
            };
            let words: Vec<String> = terms.iter().map(|&q| Self::term(q)).collect();
            docs.push(Doc {
                index,
                object_id: Uuid::from_u128((0x0192_0000_0000_7000_8000_u128 << 48) | index as u128),
                title: format!("Latency note {index:06}"),
                body: format!("synthetic filler {}", words.join(" ")),
                vector,
                visible,
                updated_secs: i64::try_from(index).unwrap_or(i64::MAX),
                terms,
            });
        }
        Self {
            total,
            queries,
            docs,
        }
    }

    /// The unmarked, unit-norm query vector of query `q`: close to the document cluster
    /// and to every other query.
    pub(crate) fn query_vector(&self, q: usize) -> &[f32] {
        &self.queries[q]
    }

    /// Document `index`.
    pub(crate) fn doc(&self, index: usize) -> Doc {
        self.docs[index].clone()
    }

    /// Every document in order.
    pub(crate) fn docs(&self) -> impl Iterator<Item = Doc> + '_ {
        self.docs.iter().cloned()
    }

    /// The documents the measured caller can see.
    pub(crate) fn visible_docs(&self) -> Vec<Doc> {
        self.docs
            .iter()
            .filter(|doc| doc.visible)
            .cloned()
            .collect()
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

    fn order(hits: &[Hit]) -> Vec<usize> {
        hits.iter().map(|hit| hit.index).collect()
    }

    /// The cosine distance of `a` and `b` as `f32` arithmetic computes it, with the sums
    /// split over `lanes` accumulators (1 is sequential) and optionally fused.
    fn f32_distance(a: &[f32], b: &[f32], lanes: usize, fused: bool) -> f64 {
        let mut sums = vec![[0.0_f32; 3]; lanes];
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            let lane = &mut sums[i % lanes];
            if fused {
                lane[0] = x.mul_add(*y, lane[0]);
                lane[1] = x.mul_add(*x, lane[1]);
                lane[2] = y.mul_add(*y, lane[2]);
            } else {
                lane[0] += x * y;
                lane[1] += x * x;
                lane[2] += y * y;
            }
        }
        let total = |k: usize| sums.iter().fold(0.0_f32, |sum, lane| sum + lane[k]);
        1.0 - f64::from(total(0)) / (f64::from(total(1)) * f64::from(total(2))).sqrt()
    }

    /// Every property the gate relies on, for one corpus: `Ok` or the first violation.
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
            // Every adjacent pair, so the top 200, the page boundary and both cuts.
            for (rank, pair) in plain.windows(2).enumerate() {
                let gap = pair[1].distance - pair[0].distance;
                if gap <= ORDER_GUARD {
                    return Err(format!("query {q}, rank {}: gap {gap:e}", rank + 1));
                }
            }
            let marked = rank_visible(&visible, &mark(corpus.query_vector(q), 0xa5a5));
            if order(&plain) != order(&marked) {
                return Err(format!(
                    "query {q}: the marker changed the candidates or order"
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
        let hnsw = BlobManifest::of(&Corpus::new(HNSW_TOTAL));
        assert_eq!(
            (hnsw.docs, hnsw.embeddings, hnsw.visible),
            (50_001, 50_001, VISIBLE)
        );
    }

    #[test]
    fn the_exact_arm_corpus_passes_every_check() {
        assert_eq!(check(&exact()), Ok(()));
    }

    #[test]
    fn the_hnsw_arm_corpus_passes_every_check() {
        assert_eq!(check(&Corpus::new(HNSW_TOTAL)), Ok(()));
    }

    #[test]
    fn pgvector_summation_orders_rank_like_exact_arithmetic_within_the_error_bound() {
        let corpus = exact();
        let visible = corpus.visible_docs();
        for q in 0..QUERIES {
            let query = corpus.query_vector(q);
            let reference = order(&rank_visible(&visible, query));
            for (lanes, fused) in [
                (1, false),
                (1, true),
                (4, false),
                (8, false),
                (8, true),
                (16, true),
            ] {
                let mut ranked: Vec<(f64, usize)> = Vec::new();
                for doc in &visible {
                    let exact = cosine_distance(&doc.vector, query);
                    let computed = f32_distance(&doc.vector, query, lanes, fused);
                    assert!(
                        (computed - exact).abs() < DISTANCE_ERROR,
                        "query {q}, {lanes} lanes, fused {fused}: error {}",
                        (computed - exact).abs()
                    );
                    if computed <= MAX_DISTANCE {
                        ranked.push((computed, doc.index));
                    }
                }
                ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
                let computed_order: Vec<usize> = ranked.iter().map(|(_, index)| *index).collect();
                assert_eq!(
                    computed_order, reference,
                    "query {q}, {lanes} lanes, fused {fused}"
                );
            }
        }
    }

    #[test]
    fn the_guard_derivation_matches_its_numbers() {
        assert!(
            (7.7e-6..7.8e-6).contains(&DISTANCE_ERROR),
            "{DISTANCE_ERROR:e}"
        );
        let marker_scale = 1.0 / (1.0 + 16.0 * f64::from(MARKER_EPS).powi(2)).sqrt();
        assert!(marker_scale * ORDER_GUARD > 2.0 * DISTANCE_ERROR);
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

    /// Tries seeds 0 to 7 on both corpora and writes each verdict to
    /// `search-latency-seed-search.txt` in the temp directory; run by hand after changing
    /// the recipe: `cargo test -p stube --test search_latency find_seed -- --ignored`.
    #[test]
    #[ignore = "a development aid for choosing SEED, not a check"]
    fn find_seed() {
        let verdicts: Vec<(u64, Result<(), String>)> = (0..8_u64)
            .map(|seed| {
                let both = check(&Corpus::with_seed(EXACT_TOTAL, seed))
                    .and_then(|()| check(&Corpus::with_seed(HNSW_TOTAL, seed)));
                (seed, both)
            })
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
            "no seed below 8 passes"
        );
    }
}
