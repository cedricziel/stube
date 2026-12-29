use std::collections::{BTreeMap, BTreeSet};

use stube_sdk::HouseholdTx;
use stube_sdk::search::{FacetCount, FacetValues};
use uuid::Uuid;

use crate::audience::visible_to_caller;
use crate::query::{self, Filters};

pub(crate) struct FacetDocument {
    pub(crate) object_id: Uuid,
    pub(crate) kind: String,
    pub(crate) values: BTreeMap<String, Vec<String>>,
}

/// The documents that match the query and the filters, with their facets. As in
/// `query::LEXICAL_SQL`, the queries come from a subquery that cannot be pulled up
/// (`OFFSET 0`): built per row they cost ten times as much. `$6` the query, `$7` the
/// language, `$8` the prefix word and `$9` the query before it, `$10`/`$11` the audiences,
/// `$12` the documents to stay within.
const FACET_DOCUMENTS_SQL: &str = concat!(
    "\
  SELECT d.object_id, d.kind, d.facets \
  FROM core.search_documents d, \
    (SELECT core.search_match_query3($7::regconfig, $6, $9, $8) AS matching, \
            core.search_match_query($7::regconfig, $6, $9, $8) AS matching2, \
            websearch_to_tsquery($7::regconfig, $6) \
            || websearch_to_tsquery('simple', $6) AS legacy \
     OFFSET 0) q \
  WHERE ",
    visible_to_caller!("$1", "$10", "$11"),
    " AND ($12::uuid[] IS NULL OR d.object_id = ANY($12)) \
    AND (cardinality($2::text[]) = 0 OR d.kind = ANY($2)) \
    AND NOT EXISTS ( \
          SELECT 1 FROM jsonb_each($3::jsonb) AS f(key, values) \
          WHERE NOT EXISTS ( \
            SELECT 1 FROM jsonb_array_elements(f.values) AS v \
            WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
    AND ($4::timestamptz IS NULL OR d.updated_at >= $4) \
    AND ($5::timestamptz IS NULL OR d.updated_at <= $5) \
    AND ($6::text = '' \
         OR (d.fold >= 3 AND d.tsv @@ q.matching) \
         OR (d.fold = 2 AND d.tsv @@ q.matching2) \
         OR (d.fold < 2 AND d.tsv @@ q.legacy))"
);

/// `visible` is the pre-authorized object set, beside which every document of a visible
/// collection counts too. `within` narrows both, to the hits of a query whose counts are not
/// exact.
pub(crate) async fn documents(
    tx: &mut HouseholdTx,
    filters: &Filters,
    visible: Option<&[Uuid]>,
    within: Option<&[Uuid]>,
    lang: &str,
    query: &str,
) -> Result<Vec<FacetDocument>, sqlx::Error> {
    if filters.audiences.finds_nothing(visible) || within.is_some_and(<[Uuid]>::is_empty) {
        return Ok(Vec::new());
    }
    let (prefix_word, prefix_rest) = query::prefix_binds(query);
    let rows: Vec<(Uuid, String, serde_json::Value)> = sqlx::query_as(FACET_DOCUMENTS_SQL)
        .persistent(false)
        .bind(visible)
        .bind(&filters.types)
        .bind(query::facets(filters))
        .bind(filters.updated_after)
        .bind(filters.updated_before)
        .bind(query)
        .bind(lang)
        .bind(prefix_word)
        .bind(prefix_rest)
        .bind(&filters.audiences.sources)
        .bind(&filters.audiences.visible)
        .bind(within)
        .fetch_all(tx.conn())
        .await?;
    rows.into_iter()
        .map(|(object_id, kind, values)| {
            serde_json::from_value(values)
                .map(|values| FacetDocument {
                    object_id,
                    kind,
                    values,
                })
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))
        })
        .collect()
}

pub(crate) fn counts(
    keys: &[String],
    documents: &[FacetDocument],
    visible: &BTreeSet<(String, Uuid)>,
    exact: bool,
) -> (Vec<FacetValues>, bool) {
    let visible: BTreeSet<_> = visible.iter().cloned().collect();
    let values = keys
        .iter()
        .map(|key| {
            let mut counts = BTreeMap::<String, u64>::new();
            for document in documents {
                if !visible.contains(&(document.kind.clone(), document.object_id)) {
                    continue;
                }
                if let Some(values) = document.values.get(key) {
                    for value in values.iter().collect::<BTreeSet<_>>() {
                        *counts.entry((*value).clone()).or_default() += 1;
                    }
                }
            }
            let mut values: Vec<_> = counts.into_iter().collect();
            values.sort_by(|(left_value, left_count), (right_value, right_count)| {
                right_count
                    .cmp(left_count)
                    .then_with(|| left_value.cmp(right_value))
            });
            values.truncate(20);
            FacetValues::new(
                key.clone(),
                values
                    .into_iter()
                    .map(|(value, count)| FacetCount::new(value, count))
                    .collect(),
            )
        })
        .collect();
    (values, exact)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use uuid::Uuid;

    use super::*;

    fn document(id: u128, value: &str) -> FacetDocument {
        FacetDocument {
            object_id: Uuid::from_u128(id),
            kind: "files/file".to_owned(),
            values: BTreeMap::from([("year".to_owned(), vec![value.to_owned()])]),
        }
    }

    #[test]
    fn counts_exclude_hidden_documents() {
        let documents = [
            document(1, "2025"),
            document(2, "2025"),
            document(3, "2025"),
        ];
        let visible = BTreeSet::from([
            ("files/file".to_owned(), Uuid::from_u128(1)),
            ("files/file".to_owned(), Uuid::from_u128(2)),
        ]);

        let (facets, exact) = counts(&["year".to_owned()], &documents, &visible, true);

        assert!(exact);
        assert_eq!(facets[0].values[0].count, 2);
    }

    #[test]
    fn hidden_only_facet_value_returns_empty() {
        let documents = [document(1, "private")];

        let (facets, _) = counts(&["year".to_owned()], &documents, &BTreeSet::new(), true);

        assert_eq!(facets[0].values, []);
    }

    #[test]
    fn facets_exact_false_in_post_filter() {
        let (_, exact) = counts(&["year".to_owned()], &[], &BTreeSet::new(), false);

        assert!(!exact);
    }
}
