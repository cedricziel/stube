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
pub(crate) fn extract_plans(log: &str) -> Vec<Plan> {
    let mut plans = Vec::new();
    for (at, _) in log.match_indices("plan:") {
        let rest = log[at + "plan:".len()..].trim_start();
        let Some(Ok(document)) = serde_json::Deserializer::from_str(rest)
            .into_iter::<Value>()
            .next()
        else {
            continue;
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
    plans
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

impl Plan {
    fn all_nodes(&self) -> Vec<&Value> {
        let mut found = Vec::new();
        nodes(&self.root, &mut found);
        found
    }

    /// The actual rows of the first node of `node_type` in plan order.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "PostgreSQL prints a non-negative row count, possibly as a decimal"
    )]
    pub(crate) fn rows_of(&self, node_type: &str) -> Option<u64> {
        self.all_nodes()
            .into_iter()
            .find(|node| node["Node Type"] == node_type)
            .and_then(|node| node["Actual Rows"].as_f64())
            .map(|rows| rows.round() as u64)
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
            .map(str::to_owned),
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
        let rows = plan.rows_of("CTE Scan");
        if rows != Some(filtered) {
            return Err(format!(
                "rows after the distance predicate {rows:?}, expected {filtered}"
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
mod tests {
    use super::*;
    use crate::seed::{Corpus, EXACT_TOTAL, mark};

    fn vector(ordinal: u16) -> String {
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
    fn entry(query: &str, parameters: &str, plan: &Value) -> String {
        let document = serde_json::json!({ "Query Text": query, "Query Parameters": parameters, "Plan": plan });
        format!(
            "2026-01-01 00:00:00 UTC [42] LOG:  duration: 0.1 ms  plan:\n\t{}\n",
            serde_json::to_string_pretty(&document)
                .unwrap()
                .replace('\n', "\n\t")
        )
    }

    fn lexical_plan(rows: u64) -> Value {
        serde_json::json!({"Node Type": "Limit", "Actual Rows": rows, "Plans": [{"Node Type": "Sort", "Actual Rows": rows}]})
    }

    fn semantic_plan(inner: u64, filtered: u64, hnsw: bool) -> Value {
        let scan = if hnsw {
            serde_json::json!({"Node Type": "Index Scan", "Index Name": "search_embeddings_hnsw_clip", "Actual Rows": inner})
        } else {
            serde_json::json!({"Node Type": "Sort", "Actual Rows": inner})
        };
        serde_json::json!({"Node Type": "CTE Scan", "Actual Rows": filtered, "Plans": [{"Node Type": "Limit", "Actual Rows": inner, "Plans": [scan]}]})
    }

    const LEXICAL: &str = "SELECT d.object_id FROM core.search_documents d, (SELECT websearch_to_tsquery($2::regconfig, $3)) q ORDER BY ts_rank_cd(d.tsv, q.tsq, 32) DESC LIMIT $8";
    const SEMANTIC: &str =
        "SELECT e.embedding <=> $3::vector(64) FROM core.search_embeddings e LIMIT $10";

    fn lexical_entry(token: &str, limit: u64, rows: u64) -> String {
        entry(
            LEXICAL,
            &format!("$1 = '{{a,b}}', $2 = 'simple', $3 = 'term05 or {token}', $8 = '{limit}'"),
            &lexical_plan(rows),
        )
    }

    fn semantic_entry(ordinal: u16, limit: u64, inner: u64, filtered: u64, hnsw: bool) -> String {
        let parameters = format!(
            "$3 = '{}', $4 = '{{a,b}}', $9 = '0.3', $10 = '{limit}'",
            vector(ordinal)
        );
        entry(SEMANTIC, &parameters, &semantic_plan(inner, filtered, hnsw))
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

        let plans = extract_plans(&log);

        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].statement, Statement::Lexical);
        assert_eq!(plans[0].rows_of("Limit"), Some(200));
    }

    #[test]
    fn a_complete_hybrid_request_binds_on_both_arms() {
        let log = format!(
            "{}{}",
            lexical_entry("zqabc12345x1", 800, 800),
            semantic_entry(1, 800, 800, 640, false)
        );

        let result = bind(
            &extract_plans(&log),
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
            bind(
                &extract_plans(&log),
                &[lexical_expect("zqabc12345x1", 200, 200)]
            ),
            Ok(())
        );
    }

    #[test]
    fn binding_rejects_every_gap() {
        let one = lexical_entry("zqabc12345x1", 800, 800);
        let two = lexical_entry("zqabc12345x2", 800, 800);
        let wanted = [lexical_expect("zqabc12345x1", 800, 800)];

        assert!(
            bind(&extract_plans(&format!("{one}{one}")), &wanted).is_err(),
            "duplicate plan"
        );
        assert!(
            bind(&extract_plans(&format!("{one}{two}")), &wanted).is_err(),
            "unrecorded request"
        );
        assert!(bind(&[], &wanted).is_err(), "missing plan");
        assert!(
            bind(
                &extract_plans(&lexical_entry("zqabc12345x1", 200, 200)),
                &wanted
            )
            .is_err(),
            "bound LIMIT 200 instead of 800"
        );
        assert!(
            bind(
                &extract_plans(&lexical_entry("zqabc12345x1", 800, 640)),
                &wanted
            )
            .is_err(),
            "640 of 800 rows"
        );
    }

    #[test]
    fn arms_are_told_apart_by_the_index() {
        let hnsw = semantic_entry(9, 800, 800, 700, true);
        let exact = semantic_entry(9, 800, 800, 700, false);

        assert!(
            bind(
                &extract_plans(&hnsw),
                &[semantic_expect(9, 800, 800, None, true)]
            )
            .is_ok()
        );
        assert!(
            bind(
                &extract_plans(&hnsw),
                &[semantic_expect(9, 800, 800, None, false)]
            )
            .is_err()
        );
        assert!(
            bind(
                &extract_plans(&exact),
                &[semantic_expect(9, 800, 800, None, true)]
            )
            .is_err()
        );
        assert!(
            bind(
                &extract_plans(&semantic_entry(9, 800, 640, 600, true)),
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

        let result = bind(
            &extract_plans(&log),
            &[lexical_expect("zqabc12345x1", 200, 200)],
        );

        assert!(result.unwrap_err().contains("no visible array"));
    }
}
