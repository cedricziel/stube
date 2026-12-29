//! Candidate queries, filters and browse ordering (D5). Queries accept an optional
//! pre-authorized object set; callers without a bounded set authorize the returned
//! window afterward.

use std::collections::BTreeMap;

use stube_sdk::HouseholdTx;
use stube_sdk::search::{MAX_LIMIT, SearchQuery};
use stube_sdk::time::OffsetDateTime;
use uuid::Uuid;

use crate::audience::{Audiences, visible_to_caller};

/// The filters a query applies before ranking: `type`, `facet.<key>=<value>` and the
/// `updated_at` window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Filters {
    /// `<module>/<type>` to include; empty includes every source.
    pub types: Vec<String>,
    /// Facet key to its accepted values: keys are AND-ed, the values of one key OR-ed.
    pub facets: BTreeMap<String, Vec<String>>,
    /// Keep documents updated at or after this instant.
    pub updated_after: Option<OffsetDateTime>,
    /// Keep documents updated at or before this instant.
    pub updated_before: Option<OffsetDateTime>,
    /// The collections whose documents the caller finds; the default finds none of them.
    pub(crate) audiences: Audiences,
}

impl From<&SearchQuery> for Filters {
    fn from(query: &SearchQuery) -> Self {
        let mut facets: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for filter in &query.facet_filters {
            facets
                .entry(filter.key.clone())
                .or_default()
                .extend(filter.values.iter().cloned());
        }
        Self {
            types: query.types.clone(),
            facets,
            updated_after: query.updated_after,
            updated_before: query.updated_before,
            audiences: Audiences::default(),
        }
    }
}

/// A matching document, in the order the statement returned it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Candidate {
    /// The object's id, the trailing segment of its global id.
    pub object_id: Uuid,
    /// Its `<module>/<type>`.
    pub kind: String,
    /// Its `updated_at`: the ranking tie-breaker and the browse keyset.
    pub updated_at: OffsetDateTime,
}

type Row = (Uuid, String, OffsetDateTime);

/// A near-title row: the candidate, then the folded title and the folded query.
type NearRow = (Uuid, String, OffsetDateTime, String, String);

/// The largest post-filter window accepted by the search configuration.
pub(crate) const MAX_SCAN_WINDOW: usize = 2_000;

/// The lexical list: the household-language tsquery OR the `simple` one, over folded
/// text (`core.search_fold_query`), plus the last word as a prefix where the person is
/// typing one (`core.search_match_query`). Ranked by a title equal to the query, then a
/// whole-word match before a prefix-only one, then `ts_rank_cd` of the whole query (a
/// prefix-only row ranks 0, so the many rows a short prefix matches are not ranked), then
/// `updated_at DESC, object_id DESC`.
///
/// The queries come from a subquery that cannot be pulled up (`OFFSET 0`): built per row
/// they cost ten times as much. A row the refold job has not rewritten is
/// matched the way it was indexed: `fold = 2` with the separator-folded query (and its prefix),
/// `fold < 2` with the query as typed.
///
/// `$1` visible ids, `$2` the language, `$3` the query, `$4` types, `$5` facets,
/// `$6`/`$7` the `updated_at` window, `$8` the limit, `$9` the prefix word and `$10` the
/// query before it (both empty without a prefix), `$11`/`$12` the audiences.
const LEXICAL_SQL: &str = concat!(
    "\
  SELECT d.object_id, d.kind, d.updated_at FROM core.search_documents d, \
    (SELECT core.search_whole_query3($2::regconfig, $3) AS tsq, \
            core.search_match_query3($2::regconfig, $3, $10, $9) AS matching, \
            core.search_whole_query($2::regconfig, $3) AS tsq2, \
            core.search_match_query($2::regconfig, $3, $10, $9) AS matching2, \
            websearch_to_tsquery($2::regconfig, $3) \
            || websearch_to_tsquery('simple', $3) AS legacy \
     OFFSET 0) q \
  WHERE ",
    visible_to_caller!("$1", "$11", "$12"),
    " AND ((d.fold >= 3 AND d.tsv @@ q.matching) \
         OR (d.fold = 2 AND d.tsv @@ q.matching2) \
         OR (d.fold < 2 AND d.tsv @@ q.legacy)) \
    AND (cardinality($4::text[]) = 0 OR d.kind = ANY($4)) \
    AND NOT EXISTS ( \
          SELECT 1 FROM jsonb_each($5::jsonb) AS f(key, values) \
          WHERE NOT EXISTS ( \
            SELECT 1 FROM jsonb_array_elements(f.values) AS v \
            WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
    AND ($6::timestamptz IS NULL OR d.updated_at >= $6) \
    AND ($7::timestamptz IS NULL OR d.updated_at <= $7) \
  ORDER BY (lower(d.title) = lower(btrim($3))) DESC, \
           (d.fold < 2 OR (d.fold = 2 AND d.tsv @@ q.tsq2) OR (d.fold >= 3 AND d.tsv @@ q.tsq)) DESC, \
           CASE WHEN d.fold < 2 THEN ts_rank_cd(d.tsv, q.legacy, 32) \
                WHEN d.fold = 2 AND d.tsv @@ q.tsq2 THEN ts_rank_cd(d.tsv, q.tsq2, 32) \
                WHEN d.fold >= 3 AND d.tsv @@ q.tsq THEN ts_rank_cd(d.tsv, q.tsq, 32) \
                ELSE 0 END DESC, \
           d.updated_at DESC, d.object_id DESC \
  LIMIT $8"
);

/// Browse: the keyset on `(updated_at, object_id)` descending. `$1` visible ids, `$2`
/// types, `$3` facets, `$4`/`$5` the `updated_at` window, `$6`/`$7` the keyset's
/// `updated_at` and `object_id`, `$8` the limit, `$9`/`$10` the audiences.
const BROWSE_SQL: &str = concat!(
    "\
  SELECT d.object_id, d.kind, d.updated_at FROM core.search_documents d \
  WHERE ",
    visible_to_caller!("$1", "$9", "$10"),
    " AND (cardinality($2::text[]) = 0 OR d.kind = ANY($2)) \
    AND NOT EXISTS ( \
          SELECT 1 FROM jsonb_each($3::jsonb) AS f(key, values) \
          WHERE NOT EXISTS ( \
            SELECT 1 FROM jsonb_array_elements(f.values) AS v \
            WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
    AND ($4::timestamptz IS NULL OR d.updated_at >= $4) \
    AND ($5::timestamptz IS NULL OR d.updated_at <= $5) \
    AND ($6::timestamptz IS NULL OR (d.updated_at, d.object_id) < ($6, $7)) \
  ORDER BY d.updated_at DESC, d.object_id DESC LIMIT $8"
);

/// The top `limit` documents of `visible` that match `query` (D5's lexical list), most
/// relevant first. Word stems come from `lang`, the household's language, and exact
/// tokens match through the `simple` part of the query, so a document in another
/// language stays findable. An empty `query` has no candidates; that is a browse, which
/// [`browse`] serves.
///
/// # Errors
///
/// The database failed.
pub async fn lexical(
    tx: &mut HouseholdTx,
    lang: &str,
    query: &str,
    filters: &Filters,
    visible: &[Uuid],
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    lexical_candidates(
        tx,
        lang,
        query,
        filters,
        Some(visible),
        usize::try_from(page_limit(limit)).unwrap_or(1),
    )
    .await
}

/// The prefix word and the query before it, as the statements bind them; both empty when
/// the query has no prefix.
pub(crate) fn prefix_binds(query: &str) -> (String, String) {
    crate::prefix::parse(query)
        .map(|prefix| (prefix.word, prefix.rest))
        .unwrap_or_default()
}

/// Retrieves the lexical list, optionally constrained to a pre-authorized object set.
pub(crate) async fn lexical_candidates(
    tx: &mut HouseholdTx,
    lang: &str,
    query: &str,
    filters: &Filters,
    visible: Option<&[Uuid]>,
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    if query.trim().is_empty() || filters.audiences.finds_nothing(visible) {
        return Ok(Vec::new());
    }
    let (prefix_word, prefix_rest) = prefix_binds(query);
    // Not persistent: a named statement gets a generic plan after five runs, which costs
    // ten times as much here (the planner cannot see the size of `$1`).
    let rows: Vec<Row> = sqlx::query_as(LEXICAL_SQL)
        .persistent(false)
        .bind(visible)
        .bind(lang)
        .bind(query)
        .bind(&filters.types)
        .bind(facets(filters))
        .bind(filters.updated_after)
        .bind(filters.updated_before)
        .bind(scan_limit(limit))
        .bind(prefix_word)
        .bind(prefix_rest)
        .bind(&filters.audiences.sources)
        .bind(&filters.audiences.visible)
        .fetch_all(tx.conn())
        .await?;
    Ok(rows.into_iter().map(candidate).collect())
}

/// A search adds titles that contain the query inside a longer word when it has fewer word
/// hits than this.
pub(crate) const NEAR_BELOW: usize = 5;

/// The most near titles one search adds.
pub(crate) const NEAR_LIMIT: usize = 50;

/// The fewest letters (and digits) of a query that is checked against titles for a near match.
const NEAR_MIN_LETTERS: usize = 4;

/// How much of the query must lie inside a title (`pg_trgm.word_similarity_threshold`) for a
/// misspelling: one slipped key or two swapped letters in a seven-letter word stay above it.
const NEAR_THRESHOLD: &str = "0.5";

/// The two kinds of near title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Near {
    /// The query, as folded for titles, lies inside the title (`vertrag` in `Mietvertrag`).
    Contained,
    /// The title is similar to the query without containing it (a slipped key).
    Misspelled,
}

/// The title text contains the query text; `%`, `_` and `\` of the query match themselves.
macro_rules! contains_query {
    () => {
        "core.search_trigram_text(d.title) LIKE '%' || \
           replace(replace(replace(core.search_trigram_text($2), '\\', '\\\\'), '%', '\\%'), '_', '\\_') \
           || '%'"
    };
}

/// Titles that nearly match the query, best match first, titles only. `$1` visible ids, `$2`
/// the query, `$3` documents already found, `$4` types, `$5` facets, `$6`/`$7` the
/// `updated_at` window, `$8` the limit, `$9`/`$10` the audiences. The argument is the kind's
/// condition.
macro_rules! near_sql {
    ($cond:expr) => {
        concat!(
            "SELECT d.object_id, d.kind, d.updated_at, core.search_trigram_text(d.title), \
                    core.search_trigram_text($2) FROM core.search_documents d \
             WHERE ",
            visible_to_caller!("$1", "$9", "$10"),
            " AND ",
            $cond,
            " AND d.object_id <> ALL($3::uuid[]) \
             AND (cardinality($4::text[]) = 0 OR d.kind = ANY($4)) \
             AND NOT EXISTS ( \
                   SELECT 1 FROM jsonb_each($5::jsonb) AS f(key, values) \
                   WHERE NOT EXISTS ( \
                     SELECT 1 FROM jsonb_array_elements(f.values) AS v \
                     WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
             AND ($6::timestamptz IS NULL OR d.updated_at >= $6) \
             AND ($7::timestamptz IS NULL OR d.updated_at <= $7) \
             ORDER BY word_similarity(core.search_trigram_text($2), \
                                      core.search_trigram_text(d.title)) DESC, \
                      d.updated_at DESC, d.object_id DESC \
             LIMIT $8"
        )
    };
}

const CONTAINED_SQL: &str = near_sql!(contains_query!());
const MISSPELLED_SQL: &str = near_sql!(concat!(
    "core.search_trigram_text($2) <% core.search_trigram_text(d.title) AND NOT (",
    contains_query!(),
    ")"
));

/// Set once the first near-title statement failed and was reported.
static NEAR_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The query as a near-title match sees it, or `None` when it asks for exactly what it says:
/// a quoted phrase, an excluded word, query syntax (`miet:*`, `a OR b`), or fewer than four
/// letters.
fn near_text(query: &str) -> Option<&str> {
    let query = query.trim();
    let exact_intent = query.contains(['"', ':', '*', '&', '|', '!', '(', ')', '<', '>', '\\'])
        || query
            .split_whitespace()
            .any(|term| term.starts_with('-') || term.eq_ignore_ascii_case("or"));
    let letters = query.chars().filter(|c| c.is_alphanumeric()).count();
    (!exact_intent && letters >= NEAR_MIN_LETTERS).then_some(query)
}

/// Documents whose title nearly matches `query` in the way `near` says, best first, leaving out
/// `exclude` (what was found already). Empty for a query that asks for exactly what it says.
///
/// This never fails the search: without the trigram extension, or when its statement errors
/// for any other reason, the answer is empty, with a warning that does not carry the query.
///
/// # Errors
///
/// The savepoint around the statement could not be set or undone: the transaction is unusable.
pub(crate) async fn fuzzy_titles(
    tx: &mut HouseholdTx,
    near: Near,
    query: &str,
    filters: &Filters,
    visible: Option<&[Uuid]>,
    exclude: &[Uuid],
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    let Some(text) = near_text(query) else {
        return Ok(Vec::new());
    };
    if limit == 0
        || filters.audiences.finds_nothing(visible)
        || (near == Near::Misspelled && !crate::misspelling::could_slip(text))
    {
        return Ok(Vec::new());
    }
    sqlx::query("SAVEPOINT stube_search_near")
        .execute(tx.conn())
        .await?;
    let attempt = async {
        sqlx::query("SELECT set_config('pg_trgm.word_similarity_threshold', $1, true)")
            .bind(NEAR_THRESHOLD)
            .execute(&mut *tx.conn())
            .await?;
        sqlx::query_as::<_, NearRow>(match near {
            Near::Contained => CONTAINED_SQL,
            Near::Misspelled => MISSPELLED_SQL,
        })
        .persistent(false)
        .bind(visible)
        .bind(text)
        .bind(exclude)
        .bind(&filters.types)
        .bind(facets(filters))
        .bind(filters.updated_after)
        .bind(filters.updated_before)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .bind(&filters.audiences.sources)
        .bind(&filters.audiences.visible)
        .fetch_all(&mut *tx.conn())
        .await
    }
    .await;
    match attempt {
        Ok(rows) => {
            sqlx::query("RELEASE SAVEPOINT stube_search_near")
                .execute(tx.conn())
                .await?;
            Ok(rows
                .into_iter()
                .filter(|(.., title, query)| {
                    near == Near::Contained || crate::misspelling::is_misspelling(query, title)
                })
                .map(|(object_id, kind, updated_at, ..)| candidate((object_id, kind, updated_at)))
                .collect())
        }
        Err(error) => {
            sqlx::query("ROLLBACK TO SAVEPOINT stube_search_near")
                .execute(tx.conn())
                .await?;
            if !NEAR_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                let sqlstate = error
                    .as_database_error()
                    .and_then(sqlx::error::DatabaseError::code)
                    .map(std::borrow::Cow::into_owned);
                tracing::warn!(
                    ?sqlstate,
                    "near-title search is unavailable; answering from words"
                );
            }
            Ok(Vec::new())
        }
    }
}

/// The `visible` documents matching `filters` with no query text, newest `updated_at`
/// first (D5's browse), taking the keyset `after` when the caller continues a page.
///
/// # Errors
///
/// The database failed.
pub async fn browse(
    tx: &mut HouseholdTx,
    filters: &Filters,
    visible: &[Uuid],
    after: Option<(OffsetDateTime, Uuid)>,
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    browse_candidates(
        tx,
        filters,
        Some(visible),
        after,
        usize::try_from(page_limit(limit)).unwrap_or(1),
    )
    .await
}

/// Retrieves the browse list, optionally constrained to a pre-authorized object set.
pub(crate) async fn browse_candidates(
    tx: &mut HouseholdTx,
    filters: &Filters,
    visible: Option<&[Uuid]>,
    after: Option<(OffsetDateTime, Uuid)>,
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    if filters.audiences.finds_nothing(visible) {
        return Ok(Vec::new());
    }
    let rows: Vec<Row> = sqlx::query_as(BROWSE_SQL)
        .bind(visible)
        .bind(&filters.types)
        .bind(facets(filters))
        .bind(filters.updated_after)
        .bind(filters.updated_before)
        .bind(after.map(|(updated_at, _)| updated_at))
        .bind(after.map(|(_, object_id)| object_id))
        .bind(scan_limit(limit))
        .bind(&filters.audiences.sources)
        .bind(&filters.audiences.visible)
        .fetch_all(tx.conn())
        .await?;
    Ok(rows.into_iter().map(candidate).collect())
}

/// The household's search language: the PostgreSQL configuration the query is stemmed
/// with, `simple` until the household chooses one (D4).
///
/// # Errors
///
/// The database failed.
pub async fn household_language(tx: &mut HouseholdTx) -> Result<String, sqlx::Error> {
    let language: Option<String> =
        sqlx::query_scalar("SELECT lang::text FROM core.search_settings")
            .fetch_optional(tx.conn())
            .await?;
    Ok(language.unwrap_or_else(|| "simple".to_owned()))
}

#[cfg(test)]
tokio::task_local! {
    /// The object ids every `snippets` call of the running test received, in call order.
    pub(crate) static SNIPPET_INPUT: std::sync::Arc<std::sync::Mutex<Vec<Uuid>>>;
}

/// Builds snippets from at most the first 16 KiB of each indexed body. A document that moved
/// out of the caller's sight since it was found has none.
pub(crate) async fn snippets(
    tx: &mut HouseholdTx,
    lang: &str,
    query: &str,
    audiences: &Audiences,
    candidates: &[Candidate],
) -> Result<BTreeMap<Uuid, String>, sqlx::Error> {
    #[cfg(test)]
    let _ = SNIPPET_INPUT.try_with(|seen| {
        seen.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(candidates.iter().map(|candidate| candidate.object_id));
    });
    let ids: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.object_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<(Uuid, String)> = sqlx::query_as(concat!(
        "SELECT d.object_id, d.body FROM core.search_documents d \
         WHERE d.household_id = $1 AND d.object_id = ANY($2) AND ",
        visible_to_caller!("NULL", "$3", "$4"),
    ))
    .bind(tx.household())
    .bind(ids)
    .bind(&audiences.sources)
    .bind(&audiences.visible)
    .fetch_all(tx.conn())
    .await?;
    let bodies: Vec<_> = rows
        .into_iter()
        .map(|(object_id, body)| {
            let mut end = body.len().min(16 * 1024);
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            serde_json::json!({"object_id": object_id.to_string(), "body": &body[..end]})
        })
        .collect();
    let (prefix_word, prefix_rest) = prefix_binds(query);
    let snippets: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT input.object_id, \
         CASE WHEN $3::text = '' THEN left(input.body, 300) \
         ELSE ts_headline($2::regconfig, input.body, \
           core.search_match_query($2::regconfig, $3, $5, $4) \
             || websearch_to_tsquery($2::regconfig, $3) \
             || websearch_to_tsquery('simple', $3), \
           'MaxFragments=2,MaxWords=20,MinWords=5') END \
         FROM jsonb_to_recordset($1::jsonb) AS input(object_id uuid, body text)",
    )
    .bind(serde_json::Value::Array(bodies))
    .bind(lang)
    .bind(query)
    .bind(prefix_word)
    .bind(prefix_rest)
    .fetch_all(tx.conn())
    .await?;
    Ok(snippets
        .into_iter()
        .map(|(id, snippet)| (id, snippet.chars().take(300).collect()))
        .collect())
}

/// A browse page's row limit as a bind parameter, within the public page ceiling.
pub(crate) fn page_limit(limit: usize) -> i64 {
    i64::try_from(limit.clamp(1, MAX_LIMIT as usize)).unwrap_or(1)
}

/// Candidate retrieval limit, including the larger post-filter scan window.
pub(crate) fn scan_limit(limit: usize) -> i64 {
    i64::try_from(limit.clamp(1, MAX_SCAN_WINDOW)).unwrap_or(1)
}

/// `filters.facets` as the JSONB the statements read: one array of accepted values per
/// key.
pub(crate) fn facets(filters: &Filters) -> serde_json::Value {
    serde_json::Value::Object(
        filters
            .facets
            .iter()
            .map(|(key, values)| {
                let values = values
                    .iter()
                    .map(|value| serde_json::Value::String(value.clone()))
                    .collect();
                (key.clone(), serde_json::Value::Array(values))
            })
            .collect(),
    )
}

fn candidate((object_id, kind, updated_at): Row) -> Candidate {
    Candidate {
        object_id,
        kind,
        updated_at,
    }
}

#[cfg(test)]
mod tests {
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_db::{Db, ModuleTxSource};
    use stube_sdk::{HouseholdId, TxScope, TxSource};

    use super::*;

    /// A migrated database with one household and its search tables.
    struct Fixture {
        test_db: TestDb,
        household: HouseholdId,
    }

    impl Fixture {
        async fn new() -> Self {
            let test_db = TestDb::with_max_connections(5).await.unwrap();
            migrate(
                test_db.db(),
                &[stube_db::core_migrations(), crate::migrations()],
            )
            .await
            .unwrap();
            let household = Households::new(test_db.db().clone())
                .create("home")
                .await
                .unwrap()
                .id;
            Self { test_db, household }
        }

        fn db(&self) -> &Db {
            self.test_db.db()
        }

        async fn begin(&self) -> HouseholdTx {
            ModuleTxSource::core(self.db().clone())
                .begin(&TxScope::for_job(self.household, "test"))
                .await
                .unwrap()
        }

        /// Records the household's search language, as a settings write would.
        async fn language(&self, language: &str) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.search_settings (household_id, lang) \
                 VALUES ($1, $2::regconfig)",
            )
            .bind(self.household)
            .bind(language)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// Indexes one document the way the drain does (`index.rs`'s upsert, through
        /// `core.search_tsv`). `language` is the document's declared tag; absent or unsupported it
        /// is the household's.
        async fn document(
            &self,
            object_id: Uuid,
            title: &str,
            body: &str,
            language: Option<&str>,
            facets: serde_json::Value,
            updated_at: OffsetDateTime,
        ) {
            self.indexed(object_id, title, body, language, facets, updated_at, 3)
                .await;
        }

        /// A document as it was before words of a name were found across separators:
        /// the default parser over the raw text, `fold = 1`.
        async fn unfolded(&self, object_id: Uuid, title: &str) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'notes/note', 1, $3, '', 'simple', '{}', $4, $4, 1, \
                  setweight(to_tsvector('simple', $3), 'B'))",
            )
            .bind(self.household)
            .bind(object_id)
            .bind(title)
            .bind(at(0))
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        #[expect(
            clippy::too_many_arguments,
            reason = "one argument per column the fixture writes"
        )]
        async fn indexed(
            &self,
            object_id: Uuid,
            title: &str,
            body: &str,
            language: Option<&str>,
            facets: serde_json::Value,
            updated_at: OffsetDateTime,
            fold: i16,
        ) {
            let mut tx = self.begin().await;
            let household: String =
                sqlx::query_scalar("SELECT lang::text FROM core.search_settings")
                    .fetch_optional(tx.conn())
                    .await
                    .unwrap()
                    .unwrap_or_else(|| "simple".to_owned());
            let lang = crate::language::configuration(language, &household);
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv, fold) \
                 VALUES ($1, $2, 'notes/note', 1, $3, $4, $5::regconfig, $6, $7, $7, 1, \
                  core.search_tsv3($5::regconfig, $3, $4), $8)",
            )
            .bind(self.household)
            .bind(object_id)
            .bind(title)
            .bind(body)
            .bind(&lang)
            .bind(&facets)
            .bind(updated_at)
            .bind(fold)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// A document in a given version of the index: `tsv_function` is the function that
        /// built its vector and `fold` the version it records.
        async fn indexed_with(&self, object_id: Uuid, title: &str, tsv_function: &str, fold: i16) {
            let mut tx = self.begin().await;
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv, fold) \
                 VALUES ($1, $2, 'notes/note', 1, $3, '', 'simple', '{{}}', $4, $4, 1, \
                  {tsv_function}('simple', $3, ''), $5)"
            )))
            .bind(self.household)
            .bind(object_id)
            .bind(title)
            .bind(at(0))
            .bind(fold)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// The ids of the visible set: every document the household indexed.
        async fn visible(&self) -> Vec<Uuid> {
            let mut tx = self.begin().await;
            let ids = sqlx::query_scalar("SELECT object_id FROM core.search_documents")
                .fetch_all(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            ids
        }

        async fn ids(&self, filters: &Filters, after: Option<(OffsetDateTime, Uuid)>) -> Vec<Uuid> {
            let visible = self.visible().await;
            let mut tx = self.begin().await;
            let candidates = browse(&mut tx, filters, &visible, after, 10).await.unwrap();
            tx.commit().await.unwrap();
            candidates.iter().map(|c| c.object_id).collect()
        }
    }

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000 + seconds).unwrap()
    }

    #[test]
    fn scan_limit_covers_post_filter_window() {
        assert_eq!(scan_limit(500), 500);
        assert_eq!(scan_limit(usize::MAX), 2_000);
        assert_eq!(scan_limit(0), 1);
    }

    #[tokio::test]
    async fn stems_in_household_language() {
        let fx = Fixture::new().await;
        fx.language("english").await;
        let id = Uuid::now_v7();
        fx.document(id, "Running shoes", "", None, serde_json::json!({}), at(0))
            .await;

        let mut tx = fx.begin().await;
        let lang = household_language(&mut tx).await.unwrap();
        let visible = fx.visible().await;
        let found = lexical(&mut tx, &lang, "run", &Filters::default(), &visible, 10)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(found.iter().map(|c| c.object_id).collect::<Vec<_>>(), [id]);
    }

    #[tokio::test]
    async fn matches_exact_token_across_languages() {
        let fx = Fixture::new().await;
        fx.language("english").await;
        let id = Uuid::now_v7();
        fx.document(
            id,
            "Steuererklärung",
            "",
            Some("de"),
            serde_json::json!({}),
            at(0),
        )
        .await;

        // The spec's cross-language scenario: the household speaks English, the document
        // is German. The document carries its own unstemmed tokens (the drain's `simple`
        // half), so the exact word finds it.
        let mut tx = fx.begin().await;
        let lang = household_language(&mut tx).await.unwrap();
        let visible = fx.visible().await;
        let found = lexical(
            &mut tx,
            &lang,
            "Steuererklärung",
            &Filters::default(),
            &visible,
            10,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(found.iter().map(|c| c.object_id).collect::<Vec<_>>(), [id]);
    }

    #[tokio::test]
    async fn matches_plain_token_the_household_stemmer_would_change() {
        let fx = Fixture::new().await;
        fx.language("english").await;
        let id = Uuid::now_v7();
        // A German document holding an English word: its German (`running`) and
        // `simple` (`running`) vectors are the plain token, while the household's
        // English stemmer turns the query into `run`. Only the query's `simple` half
        // finds it, which is the fallback D5's tsquery exists for.
        fx.document(id, "running", "", Some("de"), serde_json::json!({}), at(0))
            .await;

        let mut tx = fx.begin().await;
        let lang = household_language(&mut tx).await.unwrap();
        let visible = fx.visible().await;
        let found = lexical(&mut tx, &lang, "running", &Filters::default(), &visible, 10)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(found.iter().map(|c| c.object_id).collect::<Vec<_>>(), [id]);
    }

    #[tokio::test]
    async fn facet_filter_ands_keys_ors_values() {
        let fx = Fixture::new().await;
        let both = Uuid::now_v7();
        let year_only = Uuid::now_v7();
        let month_only = Uuid::now_v7();
        fx.document(
            both,
            "receipt",
            "",
            None,
            serde_json::json!({"year": ["2025"], "month": ["1"]}),
            at(0),
        )
        .await;
        fx.document(
            year_only,
            "receipt",
            "",
            None,
            serde_json::json!({"year": ["2024"], "month": ["2"]}),
            at(1),
        )
        .await;
        fx.document(
            month_only,
            "receipt",
            "",
            None,
            serde_json::json!({"year": ["2023"], "month": ["1"]}),
            at(2),
        )
        .await;

        let mut filters = Filters::default();
        filters
            .facets
            .insert("year".into(), vec!["2024".into(), "2025".into()]);
        filters.facets.insert("month".into(), vec!["1".into()]);

        // Year 2024 or 2025 (OR within the key) and month 1 (AND across keys).
        assert_eq!(fx.ids(&filters, None).await, [both]);

        // The lexical statement applies the same predicate: all three match "receipt",
        // only the document with both facets passes the filter.
        let visible = fx.visible().await;
        let mut tx = fx.begin().await;
        let found = lexical(&mut tx, "simple", "receipt", &filters, &visible, 10)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            found.iter().map(|c| c.object_id).collect::<Vec<_>>(),
            [both]
        );
    }

    #[tokio::test]
    async fn types_and_time_window_filter() {
        let fx = Fixture::new().await;
        let inside = Uuid::now_v7();
        let too_old = Uuid::now_v7();
        let too_new = Uuid::now_v7();
        fx.document(inside, "invoice", "", None, serde_json::json!({}), at(10))
            .await;
        fx.document(too_old, "invoice", "", None, serde_json::json!({}), at(0))
            .await;
        fx.document(too_new, "invoice", "", None, serde_json::json!({}), at(30))
            .await;

        let filters = Filters {
            updated_after: Some(at(1)),
            updated_before: Some(at(20)),
            ..Filters::default()
        };
        assert_eq!(fx.ids(&filters, None).await, [inside]);

        // The type filter: a kind nobody indexed matches nothing.
        let filters = Filters {
            types: vec!["photos/photo".into()],
            ..Filters::default()
        };
        assert_eq!(fx.ids(&filters, None).await, Vec::<Uuid>::new());
        let filters = Filters {
            types: vec!["notes/note".into()],
            ..Filters::default()
        };
        assert_eq!(fx.ids(&filters, None).await.len(), 3);
    }

    #[tokio::test]
    async fn ranks_title_matches_above_body_matches() {
        let fx = Fixture::new().await;
        let in_title = Uuid::now_v7();
        let in_body = Uuid::now_v7();
        fx.document(in_title, "invoice", "", None, serde_json::json!({}), at(0))
            .await;
        fx.document(
            in_body,
            "receipt",
            "an invoice",
            None,
            serde_json::json!({}),
            at(10),
        )
        .await;

        let visible = fx.visible().await;
        let mut tx = fx.begin().await;
        let found = lexical(
            &mut tx,
            "simple",
            "invoice",
            &Filters::default(),
            &visible,
            10,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // The title carries weight A, the body C, so the title match ranks first even
        // though it is older.
        assert_eq!(
            found.iter().map(|c| c.object_id).collect::<Vec<_>>(),
            [in_title, in_body]
        );
    }

    #[tokio::test]
    async fn browse_orders_by_updated_at() {
        let fx = Fixture::new().await;
        let oldest = Uuid::now_v7();
        let newest = Uuid::now_v7();
        let middle = Uuid::now_v7();
        fx.document(oldest, "oldest", "", None, serde_json::json!({}), at(0))
            .await;
        fx.document(newest, "newest", "", None, serde_json::json!({}), at(20))
            .await;
        fx.document(middle, "middle", "", None, serde_json::json!({}), at(10))
            .await;

        assert_eq!(
            fx.ids(&Filters::default(), None).await,
            [newest, middle, oldest]
        );
        // The keyset continues after the last shown document.
        assert_eq!(
            fx.ids(&Filters::default(), Some((at(10), middle))).await,
            [oldest]
        );
    }

    #[tokio::test]
    async fn browse_scan_uses_window_beyond_public_page_limit() {
        let fx = Fixture::new().await;
        let mut tx = fx.begin().await;
        let updated_at = at(0);
        for value in 1..=u128::from(MAX_LIMIT) + 1 {
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'notes/note', 1, 'title', 'body', 'simple', '{}', \
                         $3, $3, 1, to_tsvector('simple', 'body'))",
            )
            .bind(fx.household)
            .bind(Uuid::from_u128(value))
            .bind(updated_at)
            .execute(tx.conn())
            .await
            .unwrap();
        }

        let candidates = browse_candidates(
            &mut tx,
            &Filters::default(),
            None,
            None,
            usize::try_from(MAX_LIMIT).unwrap() + 1,
        )
        .await
        .unwrap();

        assert_eq!(candidates.len(), usize::try_from(MAX_LIMIT).unwrap() + 1);
    }

    /// The ids `query` finds among the household's documents, best first.
    async fn found(fx: &Fixture, query: &str) -> Vec<Uuid> {
        let mut tx = fx.begin().await;
        let lang = household_language(&mut tx).await.unwrap();
        let visible = fx.visible().await;
        let found = lexical(&mut tx, &lang, query, &Filters::default(), &visible, 10)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        found.iter().map(|c| c.object_id).collect()
    }

    async fn names(titles: &[&str]) -> (Fixture, Vec<Uuid>) {
        let fx = Fixture::new().await;
        fx.language("german").await;
        let mut ids = Vec::new();
        for (index, title) in titles.iter().enumerate() {
            let id = Uuid::now_v7();
            fx.document(
                id,
                title,
                "",
                None,
                serde_json::json!({}),
                at(i64::try_from(index).unwrap()),
            )
            .await;
            ids.push(id);
        }
        (fx, ids)
    }

    #[tokio::test]
    async fn words_of_a_name_are_found_across_separators() {
        let (fx, ids) = names(&[
            "Mietvertrag.txt",
            "Grüße & Notiz.txt",
            "Stromrechnung.pdf.txt",
            "steuer_2026-final.txt",
            "renamed.bin",
            "Miete März (Entwurf).docx",
        ])
        .await;

        for (query, expected) in [
            ("Mietvertrag", ids[0]),
            ("Notiz", ids[1]),
            ("Stromrechnung", ids[2]),
            ("pdf", ids[2]),
            ("steuer", ids[3]),
            ("2026", ids[3]),
            ("final", ids[3]),
            ("steuer-2026", ids[3]),
            ("renamed", ids[4]),
            ("entwurf", ids[5]),
            ("Mietvertrag.txt", ids[0]),
            ("steuer_2026-final.txt", ids[3]),
        ] {
            assert_eq!(found(&fx, query).await, [expected], "{query}");
        }
    }

    #[tokio::test]
    async fn the_full_name_ranks_before_longer_names() {
        // The longer names are newer and would win the tie on `updated_at`.
        let (fx, ids) = names(&[
            "Stromrechnung.pdf",
            "Stromrechnung.pdf.txt",
            "Stromrechnung.pdf.bak",
        ])
        .await;

        assert_eq!(
            found(&fx, "Stromrechnung.pdf").await,
            [ids[0], ids[2], ids[1]]
        );
        assert_eq!(found(&fx, "stromrechnung.PDF").await[0], ids[0]);
    }

    #[tokio::test]
    async fn quotes_and_exclusion_split_names_like_the_index() {
        let (fx, ids) = names(&[
            "steuer_2026-final.txt",
            "Stromrechnung.pdf.txt",
            "Stromrechnung.pdf",
        ])
        .await;

        for (query, expected) in [
            ("\"steuer 2026\"", vec![ids[0]]),
            ("\"steuer_2026\"", vec![ids[0]]),
            ("\"2026 steuer\"", vec![]),
            ("steuer -final", vec![]),
            ("steuer -nothing", vec![ids[0]]),
            ("-steuer_2026 steuer", vec![]),
            ("Stromrechnung -pdf.txt", vec![ids[2]]),
            ("Stromrechnung -txt", vec![ids[2]]),
            ("Stromrechnung -\"pdf txt\"", vec![ids[2]]),
        ] {
            let mut got = found(&fx, query).await;
            got.sort();
            let mut expected = expected;
            expected.sort();
            assert_eq!(got, expected, "{query}");
        }
    }

    #[tokio::test]
    async fn rows_not_yet_refolded_are_found_as_they_were_indexed() {
        let fx = Fixture::new().await;
        let old = Uuid::now_v7();
        let new = Uuid::now_v7();
        fx.unfolded(old, "Mietvertrag.txt").await;
        fx.document(
            new,
            "Mietvertrag.pdf",
            "",
            None,
            serde_json::json!({}),
            at(1),
        )
        .await;

        // The full name finds the old row the way it always did; the new row is found by
        // its word. The old row's word waits for the refold.
        assert_eq!(found(&fx, "Mietvertrag.txt").await, [old]);
        assert_eq!(found(&fx, "Mietvertrag").await, [new]);
        assert_eq!(found(&fx, "Mietvertrag.pdf").await, [new]);
    }

    #[tokio::test]
    async fn the_beginning_of_the_last_word_finds_a_name() {
        let (fx, ids) = names(&[
            "Mietvertrag.txt",
            "Miete März (Entwurf).docx",
            "steuer_2026-final.txt",
            "Notiz.txt",
        ])
        .await;

        for (query, expected) in [
            ("mietver", vec![ids[0]]),
            ("Mietvertrag.txt", vec![ids[0]]),
            ("miet", vec![ids[0], ids[1]]),
            ("steuer 202", vec![ids[2]]),
            ("steuer_2026-fin", vec![ids[2]]),
            ("entw", vec![ids[1]]),
            ("not", vec![ids[3]]),
            // Two characters are too short, and a whole word needs no prefix.
            ("mi", vec![]),
            ("Mietvertrag.tx", vec![]),
            ("mietvertrag", vec![ids[0]]),
        ] {
            let mut got = found(&fx, query).await;
            got.sort();
            let mut expected = expected;
            expected.sort();
            assert_eq!(got, expected, "{query}");
        }
    }

    #[tokio::test]
    async fn whole_words_rank_before_prefix_matches_and_the_full_name_first() {
        // The prefix match is the newest and would win the tie on `updated_at`.
        let (fx, ids) = names(&["Miet Liste.txt", "Miet.txt", "Mietvertrag.txt"]).await;
        assert_eq!(found(&fx, "miet").await, [ids[1], ids[0], ids[2]]);
        // A title equal to the query is first, a whole word before a longer name.
        let (fx, ids) = names(&["Mietvertrag Entwurf", "Mietvertrag.txt", "miet"]).await;
        assert_eq!(found(&fx, "miet").await[0], ids[2]);
        assert_eq!(found(&fx, "Mietvertrag.txt").await[0], ids[1]);
    }

    #[tokio::test]
    async fn no_prefix_for_a_finished_quoted_or_excluded_word() {
        let (fx, ids) = names(&["Mietvertrag.txt", "Rechnung.txt"]).await;

        for (query, expected) in [
            ("mietver ", vec![]),
            ("\"mietver\"", vec![]),
            ("\"mietver", vec![]),
            ("txt mietver", vec![ids[0]]),
            // `-miet` excludes the word `miet`, not everything that starts with it.
            ("txt -miet", vec![ids[0], ids[1]]),
            ("txt -mietvertrag", vec![ids[1]]),
            // After `or` the word is not a prefix, but `rechnung` still matches.
            ("rechnung or mietver", vec![ids[1]]),
        ] {
            let mut got = found(&fx, query).await;
            got.sort();
            let mut expected = expected;
            expected.sort();
            assert_eq!(got, expected, "{query}");
        }
    }

    /// A named, cached statement is planned for its parameters five times and then
    /// generically; for these two the generic plan is up to a hundred times slower. So
    /// neither may be prepared by name.
    #[tokio::test]
    async fn the_match_statements_are_never_cached_by_name() {
        let (fx, _) = names(&["Mietvertrag.txt", "Rechnung.txt"]).await;
        let mut tx = fx.begin().await;
        let lang = household_language(&mut tx).await.unwrap();
        let visible = fx.visible().await;
        for query in [
            "mietver",
            "rechnung",
            "txt",
            "miet",
            "rech",
            "vertrag",
            "mietvertrag",
            "txt",
        ] {
            lexical(&mut tx, &lang, query, &Filters::default(), &visible, 10)
                .await
                .unwrap();
            crate::facets::documents(
                &mut tx,
                &Filters::default(),
                Some(&visible),
                None,
                &lang,
                query,
            )
            .await
            .unwrap();
        }
        let named: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_prepared_statements \
             WHERE statement LIKE '%core.search_match_query%' \
               AND statement NOT LIKE '%pg_prepared_statements%'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(named, 0);
    }

    #[tokio::test]
    async fn any_input_is_a_query_and_never_an_error() {
        let (fx, ids) = names(&["Mietvertrag.txt", "it's here.txt"]).await;

        for query in [
            "\"",
            "\"\"",
            "\\",
            "mie\\",
            "mie:*",
            "ab:*c",
            "a&b",
            "a|b",
            "!a",
            "!!",
            "a'b",
            "'",
            "''",
            "mi'",
            "😀",
            "mi😀",
            "😀mi",
            "...",
            ":*",
            "-",
            "--",
            "-\"",
            "\"a\" or",
            "a<->b",
            "a <-> mi",
            "(a | b) & !c",
            "miet\u{0301}",
            "or",
            "or or",
            "mi or",
            "mi:*:*",
        ] {
            let _ = found(&fx, query).await;
        }
        // Operator characters are punctuation, never tsquery syntax.
        assert_eq!(found(&fx, "mietver&").await, Vec::<Uuid>::new());
        assert_eq!(found(&fx, "txt & mietver").await, [ids[0]]);
        assert_eq!(found(&fx, "it's").await, [ids[1]]);
    }

    #[tokio::test]
    async fn facet_counts_and_results_agree_for_a_prefix() {
        let (fx, ids) = names(&["Mietvertrag.txt", "Miete März.txt", "Rechnung.txt"]).await;
        let mut tx = fx.begin().await;
        let visible = fx.visible().await;

        let hits = lexical(&mut tx, "simple", "miet", &Filters::default(), &visible, 10)
            .await
            .unwrap();
        let documents = crate::facets::documents(
            &mut tx,
            &Filters::default(),
            Some(&visible),
            None,
            "simple",
            "miet",
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut hit_ids: Vec<_> = hits.iter().map(|c| c.object_id).collect();
        let mut document_ids: Vec<_> = documents.iter().map(|d| d.object_id).collect();
        hit_ids.sort();
        document_ids.sort();
        assert_eq!(hit_ids, document_ids);
        assert_eq!(hit_ids.len(), 2);
        assert!(!hit_ids.contains(&ids[2]));
    }

    /// Documents titled `titles` in a household whose language is `language` (`None`: the
    /// default, which matches German and English together).
    async fn names_in(language: Option<&str>, titles: &[&str]) -> (Fixture, Vec<Uuid>) {
        let fx = Fixture::new().await;
        if let Some(language) = language {
            fx.language(language).await;
        }
        let mut ids = Vec::new();
        for (index, title) in titles.iter().enumerate() {
            let id = Uuid::now_v7();
            fx.document(
                id,
                title,
                "",
                None,
                serde_json::json!({}),
                at(i64::try_from(index).unwrap()),
            )
            .await;
            ids.push(id);
        }
        (fx, ids)
    }

    /// Spellings of one word that must find each other: singular and plural, with dots,
    /// transliterated and with the plain vowel.
    const SAME_WORD: &[&[&str]] = &[
        &["Steuer", "Steuern"],
        &["Frau", "Frauen"],
        &["Haus", "Häuser", "Haeuser", "Hauser"],
        &["Buch", "Bücher", "Buecher", "Bucher"],
        &["Tür", "Türen", "Tuer", "Tueren", "Tur"],
        &["Rechnung", "Rechnungen"],
        &["Mutter", "Mütter", "Muetter", "Mutter"],
        &["Käse", "Kaese", "Kase"],
        &["Straße", "Strasse", "Straßen", "Strassen"],
        &["Größe", "Groesse", "Grosse"],
        &["Öl", "Oel", "Ol"],
        &["neu", "neue"],
        &["Müller", "Mueller", "Muller"],
        &["Grüße", "gruesse", "grusse"],
    ];

    /// English forms: matched in the default household, which has the English stemmer.
    const ENGLISH: &[&[&str]] = &[
        &["house", "houses"],
        &["photo", "photos"],
        &["queue", "queues"],
        &["blue", "blues"],
    ];

    /// Words that are only themselves: found by their own spelling, whatever the fold does.
    const ONLY_ITSELF: &[&str] = &["Israel", "Michael", "Poesie"];

    #[tokio::test]
    async fn spellings_of_a_word_find_each_other() {
        let titles: Vec<String> = SAME_WORD
            .iter()
            .chain(ENGLISH)
            .flat_map(|group| group.iter())
            .chain(ONLY_ITSELF)
            .map(|word| format!("{word}.txt"))
            .collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        // The default household, and one that chose German.
        for language in [None, Some("german")] {
            let (fx, ids) = names_in(language, &titles).await;
            let id_of = |word: &str| {
                ids[titles
                    .iter()
                    .position(|t| *t == format!("{word}.txt"))
                    .unwrap()]
            };
            let groups = SAME_WORD
                .iter()
                .chain(if language.is_none() { ENGLISH } else { &[] });
            for group in groups {
                for query in *group {
                    let got = found(&fx, query).await;
                    for word in *group {
                        assert!(
                            got.contains(&id_of(word)),
                            "{language:?}: `{query}` should find `{word}`"
                        );
                    }
                }
            }
            for word in ONLY_ITSELF {
                assert!(found(&fx, word).await.contains(&id_of(word)), "{word}");
            }
        }
    }

    #[tokio::test]
    async fn spellings_that_differ_do_not_match() {
        let titles = [
            "Steuer.txt",
            "Stur.txt",
            "Frau.txt",
            "Fru.txt",
            "Bauer.txt",
            "Baer.txt",
            "Quelle.txt",
            "Qulle.txt",
            "Haus.txt",
            "Hass.txt",
            "Kaese.txt",
            "Kese.txt",
            "house.txt",
            "hose.txt",
        ];
        let (fx, ids) = names_in(None, &titles).await;
        for (query, wrong) in [
            ("Steuer", "Stur"),
            ("Stur", "Steuer"),
            ("Frau", "Fru"),
            ("Bauer", "Baer"),
            ("Baer", "Bauer"),
            ("Quelle", "Qulle"),
            ("Haus", "Hass"),
            ("Kaese", "Kese"),
            ("house", "hose"),
        ] {
            let wrong = ids[titles
                .iter()
                .position(|t| *t == format!("{wrong}.txt"))
                .unwrap()];
            assert!(
                !found(&fx, query).await.contains(&wrong),
                "`{query}` must not find `{wrong}`"
            );
        }
    }

    #[tokio::test]
    async fn an_explicit_language_keeps_its_stemmer() {
        // English chosen: German endings are not stemmed, the exact word still matches.
        let (fx, ids) = names_in(Some("english"), &["Rechnung.txt", "houses.txt"]).await;
        assert!(!found(&fx, "Rechnungen").await.contains(&ids[0]));
        assert!(found(&fx, "Rechnung").await.contains(&ids[0]));
        assert!(found(&fx, "house").await.contains(&ids[1]));
        // German chosen: its forms and the letters.
        let (fx, ids) = names_in(Some("german"), &["Rechnung.txt", "Müller.txt"]).await;
        assert!(found(&fx, "Rechnungen").await.contains(&ids[0]));
        assert!(found(&fx, "Mueller").await.contains(&ids[1]));
    }

    #[tokio::test]
    async fn typing_a_word_never_loses_its_hit() {
        // Every spelling, letter by letter from the third: the hit must not vanish and come
        // back.
        let words = [
            ("Müller.txt", "Müller"),
            ("Müller.txt", "Mueller"),
            ("Müller.txt", "Muller"),
            ("Häuser.txt", "Häuser"),
            ("Häuser.txt", "Haeuser"),
            ("Straße.txt", "Straße"),
            ("Straße.txt", "Strasse"),
            ("Größe.txt", "Groesse"),
            ("Größe.txt", "Größe"),
            ("Steuern.txt", "Steuern"),
            ("Frauen.txt", "Frauen"),
            ("Bücher.txt", "Buecher"),
            ("Poesie.txt", "Poesie"),
            ("Israel.txt", "Israel"),
            ("Michael.txt", "Michael"),
            ("Kaese.txt", "Käse Kaese"),
        ];
        let titles: Vec<&str> = words.iter().map(|(title, _)| *title).collect();
        let (fx, ids) = names_in(None, &titles).await;
        for (index, (title, typed)) in words.iter().enumerate() {
            let typed = typed.split(' ').next_back().unwrap();
            let letters: Vec<char> = typed.chars().collect();
            for length in 3..=letters.len() {
                let prefix: String = letters[..length].iter().collect();
                assert!(
                    found(&fx, &prefix).await.contains(&ids[index]),
                    "typing `{prefix}` toward `{title}` lost its hit"
                );
            }
        }
    }

    #[tokio::test]
    async fn a_query_of_stop_words_finds_the_title_that_is_exactly_that() {
        let (fx, ids) = names_in(None, &["der", "the", "Der Vertrag.txt", "other.txt"]).await;
        assert_eq!(found(&fx, "der").await.first(), Some(&ids[0]));
        assert_eq!(found(&fx, "the").await.first(), Some(&ids[1]));
    }

    #[tokio::test]
    async fn facet_counts_and_results_agree_for_a_spelling() {
        let (fx, ids) = names_in(None, &["Müller Rechnung.pdf", "Mueller.txt", "Notiz.txt"]).await;
        let mut tx = fx.begin().await;
        let visible = fx.visible().await;
        for query in ["muller", "Rechnungen", "Mue"] {
            let lang = household_language(&mut tx).await.unwrap();
            let hits = lexical(&mut tx, &lang, query, &Filters::default(), &visible, 10)
                .await
                .unwrap();
            let documents = crate::facets::documents(
                &mut tx,
                &Filters::default(),
                Some(&visible),
                None,
                &lang,
                query,
            )
            .await
            .unwrap();
            let mut hit_ids: Vec<_> = hits.iter().map(|c| c.object_id).collect();
            let mut document_ids: Vec<_> = documents.iter().map(|d| d.object_id).collect();
            hit_ids.sort();
            document_ids.sort();
            assert_eq!(hit_ids, document_ids, "{query}");
            assert!(!hit_ids.contains(&ids[2]), "{query}");
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn rows_indexed_before_the_letter_fold_are_found_as_they_were() {
        let fx = Fixture::new().await;
        let old = Uuid::now_v7();
        // Indexed by the previous version: separators folded (`fold = 2`), letters as written.
        fx.indexed_with(old, "Müller Rechnung.pdf", "core.search_tsv", 2)
            .await;
        assert_eq!(found(&fx, "Müller").await, [old]);
        assert_eq!(found(&fx, "Rechnung").await, [old]);
        // The other spellings wait for the rewrite.
        assert_eq!(found(&fx, "Muller").await, Vec::<Uuid>::new());
        assert_eq!(found(&fx, "Mueller").await, Vec::<Uuid>::new());
    }
    /// The titles of one kind of near match for `query`, every document visible.
    async fn near_of(fx: &Fixture, kind: Near, query: &str, exclude: &[Uuid]) -> Vec<Uuid> {
        let mut tx = fx.begin().await;
        let visible = fx.visible().await;
        let hits = fuzzy_titles(
            &mut tx,
            kind,
            query,
            &Filters::default(),
            Some(&visible),
            exclude,
            10,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        hits.iter().map(|c| c.object_id).collect()
    }

    /// The near-title list for `query`, the way the service asks for it when no word hit
    /// exists: the titles that contain it, then the misspelled ones.
    async fn near(fx: &Fixture, query: &str) -> Vec<Uuid> {
        let mut found = near_of(fx, Near::Contained, query, &[]).await;
        let misspelled = near_of(fx, Near::Misspelled, query, &found).await;
        found.extend(misspelled);
        found
    }

    /// Queries that must reach a title: a slipped key, a word inside a compound, transliteration.
    const NEAR: &[(&str, &str)] = &[
        ("Mietvertrag.pdf", "Mietvertag"),
        ("Mietvertrag.pdf", "Mitevertrag"),
        ("Mietvertrag.pdf", "vertrag"),
        ("Mietvertrag Entwurf.pdf", "vertrag"),
        ("Rechnung.pdf", "Rechnug"),
        ("Kündigung.pdf", "Kuendigung"),
        ("Müller Rechnung.pdf", "Mueller Rechnug"),
        ("Rechnung 2026.pdf", "Rechnug 2026"),
        ("Haftpflichtversicherung.pdf", "versicherung"),
    ];

    #[tokio::test]
    async fn near_titles_find_the_title() {
        for (title, query) in NEAR {
            let (fx, ids) = names_in(None, &[title, "Urlaub.jpg", "Zahlungsplan.docx"]).await;
            assert_eq!(
                near(&fx, query).await,
                [ids[0]],
                "`{query}` should reach `{title}`"
            );
        }
    }

    #[tokio::test]
    async fn a_misspelling_is_kept_apart_from_a_title_that_contains_the_query() {
        let (fx, ids) = names_in(
            None,
            &["Mietvertrag.pdf", "Mietvertag Kopie.pdf", "Urlaub.jpg"],
        )
        .await;

        // `Mietvertag` lies inside the second title; the first is a slip away from it.
        assert_eq!(
            near_of(&fx, Near::Contained, "Mietvertag", &[]).await,
            [ids[1]]
        );
        assert_eq!(
            near_of(&fx, Near::Misspelled, "Mietvertag", &[]).await,
            [ids[0]]
        );
        // Nothing is a slip of the start of a word.
        assert_eq!(
            near_of(&fx, Near::Misspelled, "mietver", &[]).await,
            Vec::<Uuid>::new()
        );
    }

    #[tokio::test]
    async fn a_separator_in_the_query_is_not_a_wildcard() {
        let (fx, ids) = names_in(None, &["a_b Vertrag.pdf", "axb Vertrag.pdf"]).await;

        assert_eq!(
            near_of(&fx, Near::Contained, "a_b Vertrag", &[]).await,
            [ids[0]]
        );
    }

    #[tokio::test]
    async fn titles_that_differ_are_not_near() {
        let (fx, _) = names_in(
            None,
            &["Zahlungsplan.docx", "Urlaub.jpg", "Reise Strand.txt"],
        )
        .await;
        for query in ["Vertrag", "Mietvertrag", "Rechnung", "Kuendigung"] {
            assert_eq!(near(&fx, query).await, Vec::<Uuid>::new(), "{query}");
        }
    }

    #[tokio::test]
    async fn exact_intent_gets_no_near_titles() {
        let (fx, _) = names_in(None, &["Mietvertrag.pdf"]).await;
        assert_eq!(near(&fx, "vertrag").await.len(), 1);
        for query in [
            "\"vertrag\"",
            "-vertrag draft",
            "vertrag -draft",
            "ver",
            " ve ",
            "vertr:*",
            "vertrag & mieten",
            "(vertrag)",
        ] {
            assert_eq!(near(&fx, query).await, Vec::<Uuid>::new(), "{query}");
        }
    }

    #[tokio::test]
    async fn an_or_between_words_is_query_syntax_and_gets_no_near_titles() {
        let (fx, _) = names_in(None, &["Seafood or Barbecue.pdf", "Urlaub.jpg"]).await;

        for query in ["food OR bar", "food or bar", "Food Or Bar"] {
            assert_eq!(near(&fx, query).await, Vec::<Uuid>::new(), "{query}");
        }
        // A word that only contains the letters is an ordinary query.
        assert_eq!(near(&fx, "food").await.len(), 1);
    }

    #[tokio::test]
    async fn a_year_does_not_lift_a_short_word_over_the_misspelling_limit() {
        let (fx, ids) = names_in(
            None,
            &[
                "Marienplatz 2026.jpg",
                "Rechnung 2026.pdf",
                "Romantik 2025.pdf",
                "Strand 2026.jpg",
                "Mietspiegel.pdf",
                "Kindle.pdf",
                "Schulden.pdf",
                "Märzbericht 2026.pdf",
            ],
        )
        .await;

        for query in [
            "März 2026",
            "Rom 2025",
            "Strom 2026",
            "mietver",
            "Kinder",
            "Schule",
        ] {
            assert_eq!(
                near_of(&fx, Near::Misspelled, query, &[]).await,
                Vec::<Uuid>::new(),
                "{query}"
            );
        }
        // The title that holds the word is another matter, and so is a real slip with a year.
        assert_eq!(
            near_of(&fx, Near::Contained, "März 2026", &[]).await,
            Vec::<Uuid>::new()
        );
        assert_eq!(
            near_of(&fx, Near::Misspelled, "Rechnug 2026", &[]).await,
            [ids[1]]
        );
    }

    #[tokio::test]
    async fn a_title_the_word_hits_already_hold_is_not_added_again() {
        let (fx, ids) = names_in(None, &["Mietvertrag.pdf", "Kaufvertrag.pdf"]).await;
        let mut tx = fx.begin().await;
        let visible = fx.visible().await;
        let hits = fuzzy_titles(
            &mut tx,
            Near::Contained,
            "vertrag",
            &Filters::default(),
            Some(&visible),
            &[ids[0]],
            10,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            hits.iter().map(|c| c.object_id).collect::<Vec<_>>(),
            [ids[1]]
        );
    }

    #[tokio::test]
    async fn near_titles_honour_the_visible_set_and_the_filters() {
        let (fx, ids) = names_in(None, &["Mietvertrag.pdf", "Mietvertrag Kopie.pdf"]).await;
        let mut tx = fx.begin().await;
        let only_second = Filters {
            types: vec!["files/file".to_owned()],
            ..Filters::default()
        };
        let none = fuzzy_titles(
            &mut tx,
            Near::Misspelled,
            "Mietvertag",
            &only_second,
            Some(&ids),
            &[],
            10,
        )
        .await
        .unwrap();
        let one = fuzzy_titles(
            &mut tx,
            Near::Misspelled,
            "Mietvertag",
            &Filters::default(),
            Some(&ids[1..]),
            &[],
            10,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        // The fixture's documents are notes: the type filter excludes them, the visible set
        // narrows to one.
        assert_eq!(none.len(), 0);
        assert_eq!(
            one.iter().map(|c| c.object_id).collect::<Vec<_>>(),
            [ids[1]]
        );
    }

    /// Removes the extension and the right to create it, as on a database whose role may not.
    async fn without_trigram_support(fx: &Fixture) {
        let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(fx.test_db.admin_url())
            .await
            .unwrap();
        let name: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&mut admin)
            .await
            .unwrap();
        sqlx::query("DROP EXTENSION pg_trgm CASCADE")
            .execute(&mut admin)
            .await
            .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "REVOKE CREATE ON DATABASE {name} FROM {name}"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
    }

    /// A restore leaves the trigram index out; the server's start brings it back.
    #[tokio::test]
    async fn the_trigram_index_comes_back_at_start() {
        let (fx, ids) = names_in(None, &["Mietvertrag.pdf"]).await;
        let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(fx.test_db.admin_url())
            .await
            .unwrap();
        // What a restore from a backup leaves: no index (the extension stays in a database
        // that has it).
        sqlx::query("DROP INDEX core.search_documents_title_trgm")
            .execute(&mut admin)
            .await
            .unwrap();
        let indexes = || async {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM pg_indexes WHERE indexname = 'search_documents_title_trgm'",
            )
            .fetch_one(fx.test_db.db().pool())
            .await
            .unwrap()
        };
        assert_eq!(indexes().await, 0);

        crate::ensure_trigram(fx.test_db.db()).await;
        // And again, as at the next start.
        crate::ensure_trigram(fx.test_db.db()).await;

        assert_eq!(indexes().await, 1);
        assert_eq!(near(&fx, "Mietvertag").await, [ids[0]]);
    }

    #[tokio::test]
    async fn ensure_trigram_returns_false_without_privilege() {
        let (fx, _) = names_in(None, &["Mietvertrag.pdf"]).await;
        without_trigram_support(&fx).await;
        let mut tx = fx.begin().await;

        let ready: bool = sqlx::query_scalar("SELECT core.search_ensure_trigram()")
            .fetch_one(tx.conn())
            .await
            .unwrap();

        tx.commit().await.unwrap();
        assert!(!ready);
    }

    #[tokio::test]
    async fn search_works_without_trigram_support() {
        let (fx, ids) = names_in(None, &["Mietvertrag.pdf"]).await;
        without_trigram_support(&fx).await;

        // No near title, no error, and the word search is untouched.
        assert_eq!(near(&fx, "Mietvertag").await, Vec::<Uuid>::new());
        assert_eq!(found(&fx, "Mietvertrag").await, [ids[0]]);
    }
}
