//! Reading `auto_explain` plans out of the proof container's log and binding them to the
//! child's record (task 2.7, proof step 5). Only the outer test reads the log.

use std::collections::BTreeMap;

use serde_json::Value;

/// The statement a plan belongs to, told apart by its `Query Text` (seeding, migrations and
/// authorization statements match neither).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Statement {
    /// `LEXICAL_SQL`: `$1` visible ids, `$3` query text, `$8` limit.
    Lexical,
    /// `SEMANTIC_SQL`: `$3` vector, `$4` visible ids, `$9` max distance, `$10` limit.
    Semantic,
}

impl Statement {
    fn of(query_text: &str) -> Option<Self> {
        if query_text.contains("websearch_to_tsquery") && query_text.contains("ts_rank_cd") {
            Some(Self::Lexical)
        } else if query_text.contains("core.search_embeddings") && query_text.contains("<=>") {
            Some(Self::Semantic)
        } else {
            None
        }
    }

    fn limit_parameter(self) -> usize {
        match self {
            Self::Lexical => 8,
            Self::Semantic => 10,
        }
    }

    fn visible_parameter(self) -> usize {
        match self {
            Self::Lexical => 1,
            Self::Semantic => 4,
        }
    }
}

/// The parameter carrying the marker in both statements: `$3`.
const MARKER_PARAMETER: usize = 3;

/// Prefix of the marker of an unmarked lexical probe: its plan carries the plain query text.
pub(crate) const PLAIN_PREFIX: &str = "plain:";

/// The marker of the unmarked lexical probe of `text`.
pub(crate) fn plain_marker(text: &str) -> String {
    format!("{PLAIN_PREFIX}{text}")
}

/// One logged plan of a measured statement.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    /// Which statement.
    pub(crate) statement: Statement,
    /// The bound parameters, by number.
    pub(crate) parameters: BTreeMap<usize, String>,
    /// The `Plan` node tree.
    pub(crate) root: Value,
}

/// Every `auto_explain` plan of a measured statement in `log`, in log order.
///
/// Fails closed: an entry whose JSON cannot be read (truncated, or another process's log
/// line written into it) could be the plan of a request the binding must match, so it is an
/// error, never skipped.
pub(crate) fn extract_plans(log: &str) -> Result<Vec<Plan>, String> {
    let mut plans = Vec::new();
    let mut offset = 0;
    for (number, line) in log.split_inclusive('\n').enumerate() {
        offset += line.len();
        let header = line.trim_end();
        if !(header.contains("duration:") && header.ends_with("plan:")) {
            continue;
        }
        let document = match serde_json::Deserializer::from_str(&log[offset..])
            .into_iter::<Value>()
            .next()
        {
            Some(Ok(document)) => document,
            Some(Err(error)) => {
                return Err(format!(
                    "the plan entry at log line {} is unreadable: {error}",
                    number + 1
                ));
            }
            None => {
                return Err(format!(
                    "the plan entry at log line {} has no plan",
                    number + 1
                ));
            }
        };
        let Some(statement) = document["Query Text"].as_str().and_then(Statement::of) else {
            continue;
        };
        plans.push(Plan {
            statement,
            parameters: parse_parameters(document["Query Parameters"].as_str().unwrap_or("")),
            root: document["Plan"].clone(),
        });
    }
    Ok(plans)
}

/// Parses `$1 = 'a', $2 = NULL, $3 = 'it''s'`.
pub(crate) fn parse_parameters(text: &str) -> BTreeMap<usize, String> {
    let mut parameters = BTreeMap::new();
    let mut rest = text;
    while let Some(start) = rest.find('$') {
        rest = &rest[start + 1..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let Ok(number) = digits.parse::<usize>() else {
            continue;
        };
        let Some(after) = rest[digits.len()..].strip_prefix(" = ") else {
            continue;
        };
        let (value, remainder) = if let Some(quoted) = after.strip_prefix('\'') {
            let mut value = String::new();
            let mut chars = quoted.char_indices().peekable();
            let mut end = quoted.len();
            while let Some((i, c)) = chars.next() {
                if c == '\'' {
                    if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                        value.push('\'');
                        chars.next();
                    } else {
                        end = i + 1;
                        break;
                    }
                } else {
                    value.push(c);
                }
            }
            (value, &quoted[end..])
        } else {
            let end = after.find(", $").unwrap_or(after.len());
            (after[..end].to_owned(), &after[end..])
        };
        parameters.insert(number, value);
        rest = remainder;
    }
    parameters
}

fn nodes<'a>(node: &'a Value, found: &mut Vec<&'a Value>) {
    found.push(node);
    if let Some(children) = node["Plans"].as_array() {
        for child in children {
            nodes(child, found);
        }
    }
}

/// `distance <= <max distance>`, as PostgreSQL prints a filter on the candidate column.
fn is_distance_filter(filter: &str) -> bool {
    filter.contains("distance") && filter.contains("<=")
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "PostgreSQL prints a non-negative row count, possibly as a decimal"
)]
fn actual_rows(node: &Value) -> Option<u64> {
    node["Actual Rows"].as_f64().map(|rows| rows.round() as u64)
}

impl Plan {
    fn all_nodes(&self) -> Vec<&Value> {
        let mut found = Vec::new();
        nodes(&self.root, &mut found);
        found
    }

    /// The actual rows of the first node of `node_type` in plan order.
    pub(crate) fn rows_of(&self, node_type: &str) -> Option<u64> {
        self.all_nodes()
            .into_iter()
            .find(|node| node["Node Type"] == node_type)
            .and_then(actual_rows)
    }

    /// The rows after the distance predicate: the actual rows of the one node whose `Filter`
    /// is that predicate, which must sit above the `Limit` (a single-use candidate set is
    /// inlined, so PostgreSQL shows it as a `Subquery Scan` over the `Limit`, not a `CTE
    /// Scan`). No such node, or more than one, is an error.
    fn rows_after_distance_filter(&self) -> Result<u64, String> {
        let holders: Vec<&Value> = self
            .all_nodes()
            .into_iter()
            .filter(|node| node["Filter"].as_str().is_some_and(is_distance_filter))
            .collect();
        let [holder] = holders.as_slice() else {
            return Err(format!(
                "{} nodes hold the distance predicate, expected 1",
                holders.len()
            ));
        };
        let mut below = Vec::new();
        nodes(holder, &mut below);
        if !below.iter().any(|node| node["Node Type"] == "Limit") {
            return Err("the distance predicate is not applied above the Limit".to_owned());
        }
        actual_rows(holder).ok_or_else(|| "the filter node reports no actual rows".to_owned())
    }

    /// Whether any node scans an `search_embeddings_hnsw_*` index.
    pub(crate) fn uses_hnsw(&self) -> bool {
        self.all_nodes().into_iter().any(|node| {
            node["Index Name"]
                .as_str()
                .is_some_and(|name| name.starts_with("search_embeddings_hnsw_"))
        })
    }

    fn parameter(&self, number: usize) -> Option<&str> {
        self.parameters.get(&number).map(String::as_str)
    }
}

/// What a measured request must have produced, from the child's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Expect {
    /// The statement the request must have run.
    pub(crate) statement: Statement,
    /// The marker the plan's parameter `$3` must carry: a lexical token, or the decimal
    /// ordinal decoded from the vector's leading components.
    pub(crate) marker: String,
    /// The bound `LIMIT` of this build (200 on baseline, `200 + budget` on the candidate).
    pub(crate) bound: u64,
    /// Rows the `Limit` node must report: `min(bound, visible matches or embeddings)`.
    pub(crate) limit_rows: u64,
    /// Rows after the distance predicate, for the semantic exact arm only.
    pub(crate) filtered_rows: Option<u64>,
    /// The arm must use (`true`) or must not use (`false`) an HNSW index.
    pub(crate) hnsw: bool,
}

/// The marker a plan carries, in [`Expect::marker`]'s form.
fn plan_marker(plan: &Plan) -> Option<String> {
    let value = plan.parameter(MARKER_PARAMETER)?;
    match plan.statement {
        Statement::Lexical => value
            .split_whitespace()
            .find(|word| word.starts_with("zq"))
            .map(str::to_owned)
            .or_else(|| (!value.contains(char::is_whitespace)).then(|| plain_marker(value))),
        Statement::Semantic => crate::seed::decode_marker(value).map(|n| n.to_string()),
    }
}

/// Binds every logged plan to exactly one expectation and back; any gap is "not recorded".
pub(crate) fn bind(plans: &[Plan], expected: &[Expect]) -> Result<(), String> {
    for plan in plans {
        let marker = plan_marker(plan)
            .ok_or_else(|| format!("{:?} plan without a recorded marker", plan.statement))?;
        let owners = expected
            .iter()
            .filter(|e| e.statement == plan.statement && e.marker == marker)
            .count();
        if owners != 1 {
            return Err(format!(
                "{:?} marker {marker}: {owners} expectations",
                plan.statement
            ));
        }
    }
    for want in expected {
        let matching: Vec<&Plan> = plans
            .iter()
            .filter(|p| {
                p.statement == want.statement && plan_marker(p).as_deref() == Some(&want.marker)
            })
            .collect();
        let [plan] = matching.as_slice() else {
            return Err(format!(
                "{:?} marker {}: {} plans, expected 1",
                want.statement,
                want.marker,
                matching.len()
            ));
        };
        check(plan, want)
            .map_err(|why| format!("{:?} marker {}: {why}", want.statement, want.marker))?;
    }
    Ok(())
}

fn check(plan: &Plan, want: &Expect) -> Result<(), String> {
    let visible = plan.parameter(plan.statement.visible_parameter());
    if visible.is_none_or(|value| value == "NULL") {
        return Err("no visible array bound (wrong path)".to_owned());
    }
    let bound = plan
        .parameter(plan.statement.limit_parameter())
        .and_then(|v| v.parse::<u64>().ok());
    if bound != Some(want.bound) {
        return Err(format!("bound LIMIT {bound:?}, expected {}", want.bound));
    }
    let limit_rows = plan.rows_of("Limit");
    if limit_rows != Some(want.limit_rows) {
        return Err(format!(
            "LIMIT rows {limit_rows:?}, expected {}",
            want.limit_rows
        ));
    }
    if let Some(filtered) = want.filtered_rows {
        let rows = plan.rows_after_distance_filter()?;
        if rows != filtered {
            return Err(format!(
                "rows after the distance predicate {rows}, expected {filtered}"
            ));
        }
    }
    if plan.statement == Statement::Semantic && plan.uses_hnsw() != want.hnsw {
        return Err(format!(
            "HNSW index use is {}, expected {}",
            plan.uses_hnsw(),
            want.hnsw
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::seed::{Corpus, EXACT_TOTAL, mark};

    pub(crate) fn vector(ordinal: u16) -> String {
        let v = mark(Corpus::new(EXACT_TOTAL).query_vector(0), ordinal);
        format!(
            "[{}]",
            v.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    }

    /// One `auto_explain` log entry, shaped like PostgreSQL's JSON output.
    pub(crate) fn entry(query: &str, parameters: &str, plan: &Value) -> String {
        let document = serde_json::json!({ "Query Text": query, "Query Parameters": parameters, "Plan": plan });
        format!(
            "2026-01-01 00:00:00 UTC [42] LOG:  duration: 0.1 ms  plan:\n\t{}\n",
            serde_json::to_string_pretty(&document)
                .unwrap()
                .replace('\n', "\n\t")
        )
    }

    pub(crate) fn lexical_plan(rows: u64) -> Value {
        serde_json::json!({"Node Type": "Limit", "Actual Rows": rows, "Plans": [{"Node Type": "Sort", "Actual Rows": rows}]})
    }

    /// The shape PostgreSQL printed for the semantic statement on the exact arm (EXPLAIN
    /// ANALYZE, FORMAT JSON, PostgreSQL 19, 4,000 embeddings, 2,000 visible, LIMIT 200): the
    /// single-use candidate set is inlined, so the distance filter sits on a `Subquery Scan`
    /// above the `Limit`. Row counts are parameters; sort keys and index conditions are cut.
    pub(crate) fn semantic_plan(inner: u64, filtered: u64, hnsw: bool) -> Value {
        let scan = if hnsw {
            serde_json::json!({"Node Type": "Index Scan", "Index Name": "search_embeddings_hnsw_clip", "Actual Rows": inner})
        } else {
            serde_json::json!({"Node Type": "Sort", "Actual Rows": inner, "Plans": [{"Node Type": "Nested Loop", "Join Type": "Anti", "Actual Rows": 2000}]})
        };
        serde_json::json!({
            "Node Type": "Incremental Sort", "Actual Rows": filtered,
            "Sort Key": ["candidates.distance", "candidates.updated_at DESC", "candidates.object_id DESC"],
            "Plans": [{
                "Node Type": "Subquery Scan", "Parent Relationship": "Outer", "Alias": "candidates",
                "Filter": "(candidates.distance <= '0.3'::double precision)",
                "Rows Removed by Filter": inner - filtered, "Actual Rows": filtered,
                "Plans": [{"Node Type": "Limit", "Parent Relationship": "Subquery", "Actual Rows": inner, "Plans": [scan]}]
            }]
        })
    }

    pub(crate) const LEXICAL: &str = "SELECT d.object_id FROM core.search_documents d, (SELECT websearch_to_tsquery($2::regconfig, $3)) q ORDER BY ts_rank_cd(d.tsv, q.tsq, 32) DESC LIMIT $8";
    pub(crate) const SEMANTIC: &str =
        "SELECT e.embedding <=> $3::vector(64) FROM core.search_embeddings e LIMIT $10";

    /// The binding of what a log holds to what the record expects.
    fn bound(log: &str, expected: &[Expect]) -> Result<(), String> {
        bind(&extract_plans(log)?, expected)
    }

    fn plans(log: &str) -> Vec<Plan> {
        extract_plans(log).unwrap()
    }

    fn lexical_entry(token: &str, limit: u64, rows: u64) -> String {
        entry(
            LEXICAL,
            &format!("$1 = '{{a,b}}', $2 = 'simple', $3 = 'term05 or {token}', $8 = '{limit}'"),
            &lexical_plan(rows),
        )
    }

    fn semantic_parameters(ordinal: u16, limit: u64) -> String {
        format!(
            "$3 = '{}', $4 = '{{a,b}}', $9 = '0.3', $10 = '{limit}'",
            vector(ordinal)
        )
    }

    fn semantic_entry(ordinal: u16, limit: u64, inner: u64, filtered: u64, hnsw: bool) -> String {
        entry(
            SEMANTIC,
            &semantic_parameters(ordinal, limit),
            &semantic_plan(inner, filtered, hnsw),
        )
    }

    fn lexical_expect(token: &str, bound: u64, rows: u64) -> Expect {
        Expect {
            statement: Statement::Lexical,
            marker: token.to_owned(),
            bound,
            limit_rows: rows,
            filtered_rows: None,
            hnsw: false,
        }
    }

    fn semantic_expect(
        ordinal: u16,
        bound: u64,
        rows: u64,
        filtered: Option<u64>,
        hnsw: bool,
    ) -> Expect {
        Expect {
            statement: Statement::Semantic,
            marker: ordinal.to_string(),
            bound,
            limit_rows: rows,
            filtered_rows: filtered,
            hnsw,
        }
    }

    #[test]
    fn parameters_parse_quotes_nulls_and_truncation() {
        let parsed =
            parse_parameters("$1 = 'a, $2 = x', $2 = NULL, $3 = 'it''s', $10 = '[0.01,-0.0...");

        assert_eq!(parsed[&1], "a, $2 = x");
        assert_eq!(parsed[&2], "NULL");
        assert_eq!(parsed[&3], "it's");
        assert_eq!(parsed[&10], "[0.01,-0.0...");
    }

    #[test]
    fn only_measured_statements_are_extracted() {
        let log = format!(
            "{}{}{}",
            entry(
                "INSERT INTO core.search_documents VALUES ($1)",
                "$1 = 'x'",
                &lexical_plan(1)
            ),
            lexical_entry("zqabc12345x1", 200, 200),
            "LOG:  checkpoint starting: time\n"
        );

        let found = plans(&log);

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].statement, Statement::Lexical);
        assert_eq!(found[0].rows_of("Limit"), Some(200));
    }

    #[test]
    fn a_complete_hybrid_request_binds_on_both_arms() {
        let log = format!(
            "{}{}",
            lexical_entry("zqabc12345x1", 800, 800),
            semantic_entry(1, 800, 800, 640, false)
        );

        let result = bind(
            &plans(&log),
            &[
                lexical_expect("zqabc12345x1", 800, 800),
                semantic_expect(1, 800, 800, Some(640), false),
            ],
        );

        assert_eq!(result, Ok(()));
    }

    #[test]
    fn baseline_reads_min_of_bound_and_matches() {
        let log = lexical_entry("zqabc12345x1", 200, 200);

        assert_eq!(
            bind(&plans(&log), &[lexical_expect("zqabc12345x1", 200, 200)]),
            Ok(())
        );
    }

    #[test]
    fn binding_rejects_every_gap() {
        let one = lexical_entry("zqabc12345x1", 800, 800);
        let two = lexical_entry("zqabc12345x2", 800, 800);
        let wanted = [lexical_expect("zqabc12345x1", 800, 800)];

        assert!(
            bind(&plans(&format!("{one}{one}")), &wanted).is_err(),
            "duplicate plan"
        );
        assert!(
            bind(&plans(&format!("{one}{two}")), &wanted).is_err(),
            "unrecorded request"
        );
        assert!(bind(&[], &wanted).is_err(), "missing plan");
        assert!(
            bind(&plans(&lexical_entry("zqabc12345x1", 200, 200)), &wanted).is_err(),
            "bound LIMIT 200 instead of 800"
        );
        assert!(
            bind(&plans(&lexical_entry("zqabc12345x1", 800, 640)), &wanted).is_err(),
            "640 of 800 rows"
        );
    }

    #[test]
    fn arms_are_told_apart_by_the_index() {
        let hnsw = semantic_entry(9, 800, 800, 700, true);
        let exact = semantic_entry(9, 800, 800, 700, false);

        assert!(bind(&plans(&hnsw), &[semantic_expect(9, 800, 800, None, true)]).is_ok());
        assert!(bind(&plans(&hnsw), &[semantic_expect(9, 800, 800, None, false)]).is_err());
        assert!(bind(&plans(&exact), &[semantic_expect(9, 800, 800, None, true)]).is_err());
        assert!(
            bind(
                &plans(&semantic_entry(9, 800, 640, 600, true)),
                &[semantic_expect(9, 800, 800, None, true)]
            )
            .is_err(),
            "underfilled HNSW"
        );
    }

    #[test]
    fn a_plan_without_the_visible_array_is_the_wrong_path() {
        let log = entry(
            LEXICAL,
            "$1 = NULL, $3 = 'term05 or zqabc12345x1', $8 = '200'",
            &lexical_plan(200),
        );

        let result = bind(&plans(&log), &[lexical_expect("zqabc12345x1", 200, 200)]);

        assert!(result.unwrap_err().contains("no visible array"));
    }

    /// The first 60% of `entry`, as a log cut off mid-plan.
    fn truncated(entry: &str) -> String {
        entry[..entry.len() * 6 / 10].to_owned()
    }

    /// `entry` with another process's log line written into the middle of its JSON.
    fn interleaved(entry: &str) -> String {
        let mut lines: Vec<&str> = entry.split_inclusive('\n').collect();
        lines.insert(
            4,
            "2026-01-01 00:00:01 UTC [43] LOG:  duration: 0.2 ms  statement: SELECT 1\n",
        );
        lines.concat()
    }

    #[test]
    fn an_unreadable_entry_among_valid_matches_is_not_recorded() {
        let wanted = [
            lexical_expect("zqabc12345x1", 800, 800),
            lexical_expect("zqabc12345x2", 800, 800),
        ];
        let first = lexical_entry("zqabc12345x1", 800, 800);
        let last = lexical_entry("zqabc12345x2", 800, 800);
        let stray = lexical_entry("zqabc12345x3", 800, 800);

        assert_eq!(bound(&format!("{first}{last}"), &wanted), Ok(()));
        for broken in [truncated(&stray), interleaved(&stray)] {
            let log = format!("{first}{broken}\n{last}");
            let why = bound(&log, &wanted).unwrap_err();
            assert!(why.contains("unreadable"), "{why}");
        }
    }

    #[test]
    fn the_distance_filter_binds_to_the_one_node_that_holds_it() {
        let wanted = [semantic_expect(1, 800, 800, Some(640), false)];
        let with = |plan: Value| {
            bound(
                &entry(SEMANTIC, &semantic_parameters(1, 800), &plan),
                &wanted,
            )
        };
        let real = semantic_plan(800, 640, false);
        assert_eq!(with(real.clone()), Ok(()));

        // The rows come from the filter node, not from the plan's top node.
        let mut other_top = real.clone();
        other_top["Actual Rows"] = serde_json::json!(999);
        assert_eq!(with(other_top), Ok(()));
        let mut wrong_rows = real.clone();
        wrong_rows["Plans"][0]["Actual Rows"] = serde_json::json!(700);
        assert!(with(wrong_rows).unwrap_err().contains("700"));

        // No node holds the filter, e.g. the old `CTE Scan` shape without one.
        let mut none = real.clone();
        none["Plans"][0]["Filter"] = serde_json::json!("(candidates.kind = 'note'::text)");
        assert!(with(none).unwrap_err().contains("0 nodes hold"));

        // Two nodes hold it: ambiguous, so rejected.
        let mut two = real.clone();
        two["Filter"] = serde_json::json!("(distance <= 0.3)");
        assert!(with(two).unwrap_err().contains("2 nodes hold"));

        // A Limit exists (and satisfies the Limit check) but sits above the filter, so the
        // filter is not applied above it.
        let mut unlimited = real["Plans"][0].clone();
        unlimited["Plans"] = serde_json::json!([{"Node Type": "Sort", "Actual Rows": 800}]);
        let limit_above = serde_json::json!({
            "Node Type": "Limit", "Actual Rows": 800, "Plans": [unlimited]
        });
        assert_eq!(
            with(limit_above).unwrap_err(),
            "Semantic marker 1: the distance predicate is not applied above the Limit"
        );
    }

    fn plain_entry(text: &str, bound: u64, rows: u64) -> String {
        entry(
            LEXICAL,
            &format!("$1 = '{{a,b}}', $2 = 'simple', $3 = '{text}', $8 = '{bound}'"),
            &lexical_plan(rows),
        )
    }

    #[test]
    fn an_unmarked_lexical_probe_binds_to_its_plain_text() {
        let log = format!(
            "{}{}",
            lexical_entry("zqabc12345x1", 800, 800),
            plain_entry("term05", 800, 800)
        );
        let wanted = [
            lexical_expect("zqabc12345x1", 800, 800),
            lexical_expect(&plain_marker("term05"), 800, 800),
        ];

        assert_eq!(bind(&plans(&log), &wanted), Ok(()));
    }

    #[test]
    fn a_plain_plan_nobody_expects_or_expects_but_is_missing_is_not_recorded() {
        let marked = lexical_entry("zqabc12345x1", 800, 800);
        let wanted = [lexical_expect("zqabc12345x1", 800, 800)];
        let probe = [lexical_expect(&plain_marker("term05"), 800, 800)];

        assert!(
            bind(
                &plans(&format!("{marked}{}", plain_entry("term05", 800, 800))),
                &wanted
            )
            .is_err(),
            "an unmarked plan nothing expects"
        );
        assert!(
            bind(
                &plans(&marked),
                &[wanted.as_slice(), probe.as_slice()].concat()
            )
            .is_err(),
            "a probe with no plan"
        );
        let other = bind(
            &plans(&format!(
                "{marked}{}",
                plain_entry("term05 or another", 800, 800)
            )),
            &[wanted.as_slice(), probe.as_slice()].concat(),
        );
        assert!(
            other.unwrap_err().contains("without a recorded marker"),
            "a multi-word text without a token is not a plain probe"
        );
        assert!(
            bind(
                &plans(&format!("{marked}{}", plain_entry("term05", 200, 200))),
                &[wanted.as_slice(), probe.as_slice()].concat()
            )
            .is_err(),
            "the probe's own bound is checked"
        );
    }
}
