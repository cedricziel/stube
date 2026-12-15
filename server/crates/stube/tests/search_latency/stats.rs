//! Statistics and the pass rule of the latency gate (task 2.7, step 6).
//!
//! Timings are whole microseconds, so every comparison below is exact integer arithmetic.

use std::fmt;

/// Fixed queries measured per scenario.
pub(crate) const QUERIES: usize = 20;
/// Blocks per build and scenario (baseline, candidate, candidate, baseline).
pub(crate) const BLOCKS: usize = 2;
/// Measured requests per query and block.
pub(crate) const MEASURED_PER_BLOCK: usize = 100;
/// Measured samples per query over all blocks.
pub(crate) const SAMPLES_PER_QUERY: usize = BLOCKS * MEASURED_PER_BLOCK;

/// The pooled ratio `P(candidate) / P(baseline)` must be at most 5/4.
const POOLED_MAX: Ratio = Ratio { num: 5, den: 4 };
/// Every per-query ratio must be at most 3/2.
const QUERY_MAX: Ratio = Ratio { num: 3, den: 2 };

#[derive(Clone, Copy)]
struct Ratio {
    num: u128,
    den: u128,
}

impl Ratio {
    /// Whether `candidate / baseline <= self`, without rounding.
    fn admits(self, candidate: u64, baseline: u64) -> bool {
        u128::from(candidate) * self.den <= u128::from(baseline) * self.num
    }
}

/// The measured scenarios of task 2.7.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scenario {
    /// (a) lexical.
    Lexical,
    /// (b) hybrid on the exact arm.
    HybridExact,
    /// (c) hybrid on the HNSW arm.
    HybridHnsw,
}

impl Scenario {
    /// Every scenario the gate requires.
    pub(crate) const ALL: [Self; 3] = [Self::Lexical, Self::HybridExact, Self::HybridHnsw];

    /// The name used in records and file names.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Lexical => "lexical",
            Self::HybridExact => "hybrid-exact",
            Self::HybridHnsw => "hybrid-hnsw",
        }
    }
}

/// Why a statistic or verdict cannot be computed. Any of these fails the gate.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GateError {
    /// A query has a different number of samples than required.
    SampleCount {
        /// The query ordinal.
        query: usize,
        /// The samples found.
        found: usize,
    },
    /// The build has a different number of queries than required.
    QueryCount {
        /// The queries found.
        found: usize,
    },
    /// A baseline p95 of zero cannot be a denominator.
    ZeroBaseline {
        /// The query ordinal, or `None` for the pooled value.
        query: Option<usize>,
    },
    /// A required scenario has no verdict.
    MissingScenario(&'static str),
    /// A scenario has more than one verdict.
    DuplicateScenario(&'static str),
    /// A build has a different number of blocks than required.
    BlockCount {
        /// The blocks found.
        found: usize,
    },
    /// A block has a different number of queries than required.
    BlockQueries {
        /// The block ordinal.
        block: usize,
        /// The queries found.
        found: usize,
    },
    /// A query in a block has a different number of samples than required.
    BlockSamples {
        /// The block ordinal.
        block: usize,
        /// The query ordinal.
        query: usize,
        /// The samples found.
        found: usize,
    },
}

impl fmt::Display for GateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SampleCount { query, found } => write!(
                f,
                "query {query} has {found} samples, expected {SAMPLES_PER_QUERY}"
            ),
            Self::QueryCount { found } => write!(f, "{found} queries, expected {QUERIES}"),
            Self::ZeroBaseline { query: Some(query) } => {
                write!(f, "baseline p95 of query {query} is zero")
            }
            Self::ZeroBaseline { query: None } => write!(f, "pooled baseline p95 is zero"),
            Self::MissingScenario(name) => write!(f, "scenario {name} has no verdict"),
            Self::DuplicateScenario(name) => write!(f, "scenario {name} has more than one verdict"),
            Self::BlockCount { found } => write!(f, "{found} blocks, expected {BLOCKS}"),
            Self::BlockQueries { block, found } => {
                write!(f, "block {block} has {found} queries, expected {QUERIES}")
            }
            Self::BlockSamples {
                block,
                query,
                found,
            } => write!(
                f,
                "block {block} query {query} has {found} samples, expected {MEASURED_PER_BLOCK}"
            ),
        }
    }
}

/// Nearest-rank p95: the value at rank `ceil(0.95 * n)` of the ascending samples.
pub(crate) fn nearest_rank_p95(samples: &[u64]) -> Option<u64> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = (95 * sorted.len()).div_ceil(100);
    sorted.get(rank - 1).copied()
}

/// All measured timings of one build in one scenario: `QUERIES` lists, blocks concatenated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuildSamples {
    per_query: Vec<Vec<u64>>,
}

impl BuildSamples {
    /// Checks the counts the gate requires; an incomplete set never yields a statistic.
    pub(crate) fn new(per_query: Vec<Vec<u64>>) -> Result<Self, GateError> {
        if per_query.len() != QUERIES {
            return Err(GateError::QueryCount {
                found: per_query.len(),
            });
        }
        if let Some((query, samples)) = per_query
            .iter()
            .enumerate()
            .find(|(_, samples)| samples.len() != SAMPLES_PER_QUERY)
        {
            return Err(GateError::SampleCount {
                query,
                found: samples.len(),
            });
        }
        Ok(Self { per_query })
    }

    /// Builds from `blocks[block][query][sample]`.
    pub(crate) fn from_blocks(blocks: Vec<Vec<Vec<u64>>>) -> Result<Self, GateError> {
        let mut per_query: Vec<Vec<u64>> = vec![Vec::new(); QUERIES];
        for block in blocks {
            for (query, samples) in block.into_iter().enumerate().take(QUERIES) {
                per_query[query].extend(samples);
            }
        }
        Self::new(per_query)
    }

    fn pooled_p95(&self) -> Option<u64> {
        let pooled: Vec<u64> = self.per_query.iter().flatten().copied().collect();
        nearest_rank_p95(&pooled)
    }

    fn query_p95(&self, query: usize) -> Option<u64> {
        nearest_rank_p95(self.per_query.get(query)?)
    }
}

/// The p95 of one query on both builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueryVerdict {
    /// The query ordinal.
    pub(crate) query: usize,
    /// Baseline p95 in microseconds.
    pub(crate) baseline: u64,
    /// Candidate p95 in microseconds.
    pub(crate) candidate: u64,
    /// Whether the ratio is within the per-query cap.
    pub(crate) within_cap: bool,
}

impl QueryVerdict {
    /// `candidate / baseline`, for display only.
    #[expect(
        clippy::cast_precision_loss,
        reason = "display ratio of microsecond counts far below 2^52"
    )]
    pub(crate) fn ratio(&self) -> f64 {
        self.candidate as f64 / self.baseline as f64
    }
}

/// The verdict of one scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScenarioVerdict {
    /// Pooled baseline p95 in microseconds.
    pub(crate) pooled_baseline: u64,
    /// Pooled candidate p95 in microseconds.
    pub(crate) pooled_candidate: u64,
    /// Whether the pooled ratio is within its cap.
    pub(crate) pooled_ok: bool,
    /// One entry per query, in ordinal order.
    pub(crate) queries: Vec<QueryVerdict>,
}

impl ScenarioVerdict {
    /// `R = P(candidate) / P(baseline)`, for display only.
    #[expect(
        clippy::cast_precision_loss,
        reason = "display ratio of microsecond counts far below 2^52"
    )]
    pub(crate) fn pooled_ratio(&self) -> f64 {
        self.pooled_candidate as f64 / self.pooled_baseline as f64
    }

    /// The query with the largest ratio; the first one on a tie.
    pub(crate) fn worst_query(&self) -> Option<&QueryVerdict> {
        self.queries.iter().reduce(|worst, next| {
            let beats = u128::from(next.candidate) * u128::from(worst.baseline)
                > u128::from(worst.candidate) * u128::from(next.baseline);
            if beats { next } else { worst }
        })
    }

    /// Passes iff the pooled ratio and every per-query ratio are within their caps.
    pub(crate) fn passed(&self) -> bool {
        self.pooled_ok && self.queries.iter().all(|query| query.within_cap)
    }
}

/// Compares one scenario's candidate against its baseline.
pub(crate) fn evaluate(
    baseline: &BuildSamples,
    candidate: &BuildSamples,
) -> Result<ScenarioVerdict, GateError> {
    let pooled = |samples: &BuildSamples| {
        samples
            .pooled_p95()
            .ok_or(GateError::QueryCount { found: 0 })
    };
    let pooled_baseline = pooled(baseline)?;
    let pooled_candidate = pooled(candidate)?;
    if pooled_baseline == 0 {
        return Err(GateError::ZeroBaseline { query: None });
    }
    let mut queries = Vec::with_capacity(QUERIES);
    for query in 0..QUERIES {
        let base = baseline.query_p95(query).unwrap_or(0);
        let cand = candidate.query_p95(query).unwrap_or(0);
        if base == 0 {
            return Err(GateError::ZeroBaseline { query: Some(query) });
        }
        queries.push(QueryVerdict {
            query,
            baseline: base,
            candidate: cand,
            within_cap: QUERY_MAX.admits(cand, base),
        });
    }
    Ok(ScenarioVerdict {
        pooled_baseline,
        pooled_candidate,
        pooled_ok: POOLED_MAX.admits(pooled_candidate, pooled_baseline),
        queries,
    })
}

/// The gate over every scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GateVerdict {
    /// One verdict per scenario, in [`Scenario::ALL`] order.
    pub(crate) scenarios: Vec<(Scenario, ScenarioVerdict)>,
}

impl GateVerdict {
    /// All three scenarios must be present; a missing one fails instead of passing vacuously.
    pub(crate) fn new(mut verdicts: Vec<(Scenario, ScenarioVerdict)>) -> Result<Self, GateError> {
        let mut scenarios = Vec::with_capacity(Scenario::ALL.len());
        for scenario in Scenario::ALL {
            let at = verdicts
                .iter()
                .position(|(found, _)| *found == scenario)
                .ok_or(GateError::MissingScenario(scenario.name()))?;
            scenarios.push(verdicts.swap_remove(at));
        }
        Ok(Self { scenarios })
    }

    /// The gate passes iff every scenario passes.
    pub(crate) fn passed(&self) -> bool {
        self.scenarios.iter().all(|(_, verdict)| verdict.passed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two blocks of twenty queries of 100 samples: `fill(query, sample)` in microseconds,
    /// where `sample` counts across both blocks.
    fn build(fill: impl Fn(usize, usize) -> u64) -> BuildSamples {
        BuildSamples::from_blocks(blocks(|block, query, sample| {
            fill(query, block * MEASURED_PER_BLOCK + sample)
        }))
        .unwrap()
    }

    fn blocks(fill: impl Fn(usize, usize, usize) -> u64) -> Vec<Vec<Vec<u64>>> {
        (0..BLOCKS)
            .map(|block| {
                (0..QUERIES)
                    .map(|query| {
                        (0..MEASURED_PER_BLOCK)
                            .map(|sample| fill(block, query, sample))
                            .collect()
                    })
                    .collect()
            })
            .collect()
    }

    fn flat(value: u64) -> BuildSamples {
        build(|_, _| value)
    }

    #[test]
    fn nearest_rank_takes_the_value_at_ceil_of_95_percent() {
        let four_thousand: Vec<u64> = (1..=4000).collect();
        let two_hundred: Vec<u64> = (1..=200).rev().collect();

        assert_eq!(nearest_rank_p95(&four_thousand), Some(3800));
        assert_eq!(nearest_rank_p95(&two_hundred), Some(190));
        assert_eq!(nearest_rank_p95(&[7]), Some(7));
        assert_eq!(nearest_rank_p95(&[]), None);
    }

    #[test]
    fn the_valid_block_shape_is_accepted() {
        assert!(BuildSamples::from_blocks(blocks(|_, _, _| 1)).is_ok());
    }

    #[test]
    fn a_block_shape_other_than_two_by_twenty_by_hundred_never_yields_a_statistic() {
        let valid = || blocks(|_, _, _| 1);

        let single: Vec<Vec<Vec<u64>>> = vec![vec![vec![1; SAMPLES_PER_QUERY]; QUERIES]];
        assert_eq!(
            BuildSamples::from_blocks(single),
            Err(GateError::BlockCount { found: 1 })
        );

        let mut three = valid();
        three.push(valid().remove(0));
        assert_eq!(
            BuildSamples::from_blocks(three),
            Err(GateError::BlockCount { found: 3 })
        );

        let mut uneven = valid();
        uneven[0][5].push(1);
        uneven[1][5].pop();
        assert_eq!(
            BuildSamples::from_blocks(uneven),
            Err(GateError::BlockSamples {
                block: 0,
                query: 5,
                found: 101
            })
        );

        let mut short_query = valid();
        short_query[1][3].pop();
        assert_eq!(
            BuildSamples::from_blocks(short_query),
            Err(GateError::BlockSamples {
                block: 1,
                query: 3,
                found: 99
            })
        );

        let mut nineteen = valid();
        nineteen[0].pop();
        assert_eq!(
            BuildSamples::from_blocks(nineteen),
            Err(GateError::BlockQueries {
                block: 0,
                found: 19
            })
        );

        let mut twenty_one = valid();
        twenty_one[1].push(vec![1; MEASURED_PER_BLOCK]);
        assert_eq!(
            BuildSamples::from_blocks(twenty_one),
            Err(GateError::BlockQueries {
                block: 1,
                found: 21
            })
        );

        let mut missing_query = valid();
        missing_query[1].remove(7);
        missing_query[1].push(Vec::new());
        assert_eq!(
            BuildSamples::from_blocks(missing_query),
            Err(GateError::BlockSamples {
                block: 1,
                query: 19,
                found: 0
            })
        );
    }

    #[test]
    fn one_slow_query_fails_although_the_pooled_p95_is_unchanged() {
        let candidate = build(|query, _| if query == 7 { 300_000 } else { 100_000 });

        let verdict = evaluate(&flat(100_000), &candidate).unwrap();

        assert_eq!(verdict.pooled_candidate, 100_000);
        assert!(verdict.pooled_ok);
        let worst = verdict.worst_query().unwrap();
        assert_eq!(worst.query, 7);
        assert!((worst.ratio() - 3.0).abs() < f64::EPSILON);
        assert!(!verdict.passed());
    }

    #[test]
    fn noise_in_one_query_within_the_cap_passes() {
        // Query 7 has 15 of 200 samples at 130 ms: its p95 (rank 190) is 130 ms.
        let candidate = build(|query, sample| {
            if query == 7 && sample >= SAMPLES_PER_QUERY - 15 {
                130_000
            } else {
                100_000
            }
        });

        let verdict = evaluate(&flat(100_000), &candidate).unwrap();

        assert_eq!(verdict.queries[7].candidate, 130_000);
        assert_eq!(verdict.pooled_candidate, 100_000);
        assert!(verdict.passed());
    }

    #[test]
    fn a_uniform_slowdown_past_the_pooled_cap_fails() {
        let verdict = evaluate(&flat(100_000), &flat(130_000)).unwrap();

        assert!(!verdict.pooled_ok);
        assert!((verdict.pooled_ratio() - 1.3).abs() < 1e-9);
        assert!(verdict.queries.iter().all(|query| query.within_cap));
        assert!(!verdict.passed());
    }

    #[test]
    fn caps_are_inclusive_and_exact() {
        assert!(evaluate(&flat(100_000), &flat(125_000)).unwrap().pooled_ok);
        assert!(!evaluate(&flat(100_000), &flat(125_001)).unwrap().pooled_ok);
        let at_cap = evaluate(
            &flat(100_000),
            &build(|query, _| if query == 0 { 150_000 } else { 100_000 }),
        );
        assert!(at_cap.unwrap().queries[0].within_cap);
        let over_cap = evaluate(
            &flat(100_000),
            &build(|query, _| if query == 0 { 150_001 } else { 100_000 }),
        );
        assert!(!over_cap.unwrap().queries[0].within_cap);
    }

    #[test]
    fn a_zero_baseline_is_an_error_not_an_infinite_ratio() {
        assert_eq!(
            evaluate(&flat(0), &flat(1)),
            Err(GateError::ZeroBaseline { query: None })
        );
    }

    #[test]
    fn the_gate_needs_every_scenario_and_all_must_pass() {
        let pass = evaluate(&flat(100), &flat(100)).unwrap();
        let fail = evaluate(&flat(100), &flat(200)).unwrap();

        assert_eq!(
            GateVerdict::new(vec![
                (Scenario::Lexical, pass.clone()),
                (Scenario::HybridExact, pass.clone()),
            ]),
            Err(GateError::MissingScenario("hybrid-hnsw"))
        );
        let all_pass = GateVerdict::new(
            Scenario::ALL
                .map(|scenario| (scenario, pass.clone()))
                .to_vec(),
        );
        assert!(all_pass.unwrap().passed());
        let one_fails = GateVerdict::new(vec![
            (Scenario::HybridHnsw, fail),
            (Scenario::Lexical, pass.clone()),
            (Scenario::HybridExact, pass),
        ]);
        assert!(!one_fails.unwrap().passed());
    }

    #[test]
    fn a_scenario_reported_twice_is_rejected_whatever_its_verdicts() {
        let pass = evaluate(&flat(100), &flat(100)).unwrap();
        let fail = evaluate(&flat(100), &flat(200)).unwrap();
        let all = |extra: (Scenario, ScenarioVerdict)| {
            let mut verdicts: Vec<_> = Scenario::ALL
                .map(|scenario| (scenario, pass.clone()))
                .into();
            verdicts.push(extra);
            GateVerdict::new(verdicts)
        };

        assert_eq!(
            all((Scenario::Lexical, fail.clone())),
            Err(GateError::DuplicateScenario("lexical")),
            "pass then fail"
        );
        assert_eq!(
            GateVerdict::new(vec![
                (Scenario::HybridExact, fail),
                (Scenario::Lexical, pass.clone()),
                (Scenario::HybridHnsw, pass.clone()),
                (Scenario::HybridExact, pass.clone()),
            ]),
            Err(GateError::DuplicateScenario("hybrid-exact")),
            "fail then pass"
        );
        assert_eq!(
            all((Scenario::HybridHnsw, pass.clone())),
            Err(GateError::DuplicateScenario("hybrid-hnsw")),
            "exact duplicate"
        );
        assert_eq!(
            GateVerdict::new(vec![(Scenario::Lexical, pass)]),
            Err(GateError::MissingScenario("hybrid-exact")),
            "missing"
        );
    }
}
