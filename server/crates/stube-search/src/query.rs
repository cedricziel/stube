//! Candidate queries, filters and browse ordering (D5). Queries accept an optional
//! pre-authorized object set; callers without a bounded set authorize the returned
//! window afterward.

use std::collections::BTreeMap;

use stube_sdk::HouseholdTx;
use stube_sdk::search::{MAX_LIMIT, SearchQuery};
use stube_sdk::time::OffsetDateTime;
use uuid::Uuid;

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

/// The largest post-filter window accepted by the search configuration.
pub(crate) const MAX_SCAN_WINDOW: usize = 2_000;

/// The lexical list: the household-language tsquery OR the `simple` one, ranked by
/// `ts_rank_cd`, ties on `updated_at DESC, object_id DESC`. `$1` visible ids, `$2` the
/// language, `$3` the query, `$4` types, `$5` facets, `$6`/`$7` the `updated_at`
/// window, `$8` the limit.
const LEXICAL_SQL: &str = "\
  SELECT d.object_id, d.kind, d.updated_at FROM core.search_documents d, \
    (SELECT websearch_to_tsquery($2::regconfig, $3) \
            || websearch_to_tsquery('simple', $3) AS tsq) q \
  WHERE ($1::uuid[] IS NULL OR d.object_id = ANY($1)) AND d.tsv @@ q.tsq \
    AND (cardinality($4::text[]) = 0 OR d.kind = ANY($4)) \
    AND NOT EXISTS ( \
          SELECT 1 FROM jsonb_each($5::jsonb) AS f(key, values) \
          WHERE NOT EXISTS ( \
            SELECT 1 FROM jsonb_array_elements(f.values) AS v \
            WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
    AND ($6::timestamptz IS NULL OR d.updated_at >= $6) \
    AND ($7::timestamptz IS NULL OR d.updated_at <= $7) \
  ORDER BY ts_rank_cd(d.tsv, q.tsq, 32) DESC, d.updated_at DESC, d.object_id DESC \
  LIMIT $8";

/// Browse: the keyset on `(updated_at, object_id)` descending. `$1` visible ids, `$2`
/// types, `$3` facets, `$4`/`$5` the `updated_at` window, `$6`/`$7` the keyset's
/// `updated_at` and `object_id`, `$8` the limit.
const BROWSE_SQL: &str = "\
  SELECT d.object_id, d.kind, d.updated_at FROM core.search_documents d \
  WHERE ($1::uuid[] IS NULL OR d.object_id = ANY($1)) \
    AND (cardinality($2::text[]) = 0 OR d.kind = ANY($2)) \
    AND NOT EXISTS ( \
          SELECT 1 FROM jsonb_each($3::jsonb) AS f(key, values) \
          WHERE NOT EXISTS ( \
            SELECT 1 FROM jsonb_array_elements(f.values) AS v \
            WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
    AND ($4::timestamptz IS NULL OR d.updated_at >= $4) \
    AND ($5::timestamptz IS NULL OR d.updated_at <= $5) \
    AND ($6::timestamptz IS NULL OR (d.updated_at, d.object_id) < ($6, $7)) \
  ORDER BY d.updated_at DESC, d.object_id DESC LIMIT $8";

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

/// Retrieves the lexical list, optionally constrained to a pre-authorized object set.
pub(crate) async fn lexical_candidates(
    tx: &mut HouseholdTx,
    lang: &str,
    query: &str,
    filters: &Filters,
    visible: Option<&[Uuid]>,
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    if query.trim().is_empty() || visible.is_some_and(<[Uuid]>::is_empty) {
        return Ok(Vec::new());
    }
    let rows: Vec<Row> = sqlx::query_as(LEXICAL_SQL)
        .bind(visible)
        .bind(lang)
        .bind(query)
        .bind(&filters.types)
        .bind(facets(filters))
        .bind(filters.updated_after)
        .bind(filters.updated_before)
        .bind(scan_limit(limit))
        .fetch_all(tx.conn())
        .await?;
    Ok(rows.into_iter().map(candidate).collect())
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
    if visible.is_some_and(<[Uuid]>::is_empty) {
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

/// Builds snippets from at most the first 16 KiB of each indexed body.
pub(crate) async fn snippets(
    tx: &mut HouseholdTx,
    lang: &str,
    query: &str,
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
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT object_id, body FROM core.search_documents \
         WHERE household_id = $1 AND object_id = ANY($2)",
    )
    .bind(tx.household())
    .bind(ids)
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
    let snippets: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT input.object_id, \
         CASE WHEN $3::text = '' THEN left(input.body, 300) \
         ELSE ts_headline($2::regconfig, input.body, \
           websearch_to_tsquery($2::regconfig, $3) || websearch_to_tsquery('simple', $3), \
           'MaxFragments=2,MaxWords=20,MinWords=5') END \
         FROM jsonb_to_recordset($1::jsonb) AS input(object_id uuid, body text)",
    )
    .bind(serde_json::Value::Array(bodies))
    .bind(lang)
    .bind(query)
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

        /// Indexes one document the way the drain does (`index.rs`'s upsert: title and
        /// body weighted in the document's language, then `simple` for the exact
        /// tokens). `language` is the document's declared tag; absent or unsupported it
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
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'notes/note', 1, $3, $4, $5::regconfig, $6, $7, $7, 1, \
                  setweight(to_tsvector($5::regconfig, $3), 'A') \
                  || setweight(to_tsvector($5::regconfig, $4), 'C') \
                  || setweight(to_tsvector('simple', $3), 'B') \
                  || setweight(to_tsvector('simple', $4), 'D'))",
            )
            .bind(self.household)
            .bind(object_id)
            .bind(title)
            .bind(body)
            .bind(&lang)
            .bind(&facets)
            .bind(updated_at)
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
}
