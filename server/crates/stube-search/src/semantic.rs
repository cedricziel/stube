use stube_sdk::HouseholdTx;
use stube_sdk::search::EmbeddingSpace;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audience::visible_to_caller;
use crate::query::{Candidate, Filters};

/// `$11`/`$12` are the audiences.
const SEMANTIC_SQL: &str = concat!(
    "\
  WITH candidates AS ( \
    SELECT d.object_id, d.kind, d.updated_at, \
           e.embedding::vector(DIMENSION) <=> $3::vector(DIMENSION) AS distance \
    FROM core.search_embeddings e \
    JOIN core.search_documents d USING (household_id, object_id) \
    WHERE e.household_id = $1 AND e.space = $2 \
      AND ",
    visible_to_caller!("$4", "$11", "$12"),
    " \
      AND (cardinality($5::text[]) = 0 OR d.kind = ANY($5)) \
      AND NOT EXISTS ( \
            SELECT 1 FROM jsonb_each($6::jsonb) AS f(key, values) \
            WHERE NOT EXISTS ( \
              SELECT 1 FROM jsonb_array_elements(f.values) AS v \
              WHERE d.facets @> jsonb_build_object(f.key, jsonb_build_array(v)))) \
      AND ($7::timestamptz IS NULL OR d.updated_at >= $7) \
      AND ($8::timestamptz IS NULL OR d.updated_at <= $8) \
    ORDER BY e.embedding::vector(DIMENSION) <=> $3::vector(DIMENSION) \
    LIMIT $10 \
  ) \
  SELECT object_id, kind, updated_at FROM candidates \
  WHERE distance <= $9 \
  ORDER BY distance, updated_at DESC, object_id DESC"
);

type Row = (Uuid, String, OffsetDateTime);

pub(crate) async fn semantic(
    tx: &mut HouseholdTx,
    space: &EmbeddingSpace,
    query_vector: &[f32],
    filters: &Filters,
    visible: Option<&[Uuid]>,
    exact_scan_max: u64,
    limit: usize,
) -> Result<Vec<Candidate>, sqlx::Error> {
    if filters.audiences.finds_nothing(visible) || query_vector.is_empty() {
        return Ok(Vec::new());
    }
    let vector = vector_literal(query_vector);
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.search_embeddings WHERE household_id = $1 AND space = $2",
    )
    .bind(tx.household())
    .bind(&space.name)
    .fetch_one(tx.conn())
    .await?;
    let exact = u64::try_from(total).unwrap_or(u64::MAX) <= exact_scan_max;
    let previous_indexscan = if exact {
        Some(
            sqlx::query_scalar::<_, String>("SELECT current_setting('enable_indexscan')")
                .fetch_one(tx.conn())
                .await?,
        )
    } else {
        None
    };
    if exact {
        // HNSW is shared by the instance, so an exact scan avoids losing a small
        // household's vectors to another household's nearest neighbors.
        sqlx::query("SELECT set_config('enable_indexscan', 'off', true)")
            .execute(tx.conn())
            .await?;
    } else {
        sqlx::query(
            "SELECT set_config('hnsw.iterative_scan', 'relaxed_order', true), \
                    set_config('hnsw.ef_search', '200', true), \
                    set_config('hnsw.max_scan_tuples', '200000', true)",
        )
        .execute(tx.conn())
        .await?;
    }
    // Spaces validates dimensions as 1..=2000; this is the only interpolated SQL value.
    let statement = SEMANTIC_SQL.replace("DIMENSION", &space.dimension.to_string());
    // Not persistent, as in `lexical_candidates`: the generic plan that a named statement gets
    // after five runs costs ten times as much with 100,000 vectors.
    let result = sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(statement))
        .persistent(false)
        .bind(tx.household())
        .bind(&space.name)
        .bind(vector)
        .bind(visible)
        .bind(&filters.types)
        .bind(crate::query::facets(filters))
        .bind(filters.updated_after)
        .bind(filters.updated_before)
        .bind(space.max_distance)
        .bind(i64::try_from(limit.max(1)).unwrap_or(i64::MAX))
        .bind(&filters.audiences.sources)
        .bind(&filters.audiences.visible)
        .fetch_all(tx.conn())
        .await?;
    if let Some(previous) = previous_indexscan {
        sqlx::query("SELECT set_config('enable_indexscan', $1, true)")
            .bind(previous)
            .execute(tx.conn())
            .await?;
    }
    Ok(result.into_iter().map(candidate).collect())
}

fn vector_literal(vector: &[f32]) -> String {
    let values = vector
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!("[{values}]")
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
    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::{HouseholdId, TxScope, TxSource};
    use time::OffsetDateTime;

    use super::*;

    struct Fixture {
        test_db: TestDb,
        household: HouseholdId,
    }

    impl Fixture {
        async fn new() -> Self {
            let test_db = TestDb::new().await.unwrap();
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

        async fn household(&self, name: &str) -> HouseholdId {
            Households::new(self.test_db.db().clone())
                .create(name)
                .await
                .unwrap()
                .id
        }

        async fn begin(&self, household: HouseholdId) -> HouseholdTx {
            ModuleTxSource::core(self.test_db.db().clone())
                .begin(&TxScope::for_job(household, "semantic-test"))
                .await
                .unwrap()
        }

        async fn document(&self, household: HouseholdId, id: Uuid, embedding: &str) {
            let mut tx = self.begin(household).await;
            let at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'photos/photo', 1, 'Object', 'No shared words', \
                         'simple', '{}', $3, $3, 1, to_tsvector('simple', 'Object No shared words'))",
            )
            .bind(household)
            .bind(id)
            .bind(at)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
                 VALUES ($1, $2, 'clip-vit-b32', $3::vector)",
            )
            .bind(household)
            .bind(id)
            .bind(embedding)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn many_documents(&self, household: HouseholdId, count: i32) {
            let mut tx = self.begin(household).await;
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 SELECT $1, ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid, \
                        'photos/photo', 1, 'Object', 'No shared words', 'simple', '{}', \
                        now(), now(), 1, to_tsvector('simple', 'Object No shared words') \
                 FROM generate_series(1, $2) AS n",
            )
            .bind(household)
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
                 SELECT $1, ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid, \
                        'clip-vit-b32', '[1,0]'::vector \
                 FROM generate_series(1, $2) AS n",
            )
            .bind(household)
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn query_for(
            &self,
            household: HouseholdId,
            vector: &[f32],
            exact_scan_max: u64,
        ) -> Vec<Candidate> {
            let mut tx = self.begin(household).await;
            let found = semantic(
                &mut tx,
                &EmbeddingSpace::new("clip-vit-b32", 2, 0.3),
                vector,
                &Filters::default(),
                None,
                exact_scan_max,
                200,
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
            found
        }

        async fn query(&self, vector: &[f32], exact_scan_max: u64) -> Vec<Candidate> {
            self.query_for(self.household, vector, exact_scan_max).await
        }
    }

    #[tokio::test]
    async fn returns_vector_match_without_shared_words() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.document(fixture.household, id, "[1,0]").await;

        let found = fixture.query(&[1.0, 0.0], 0).await;

        assert_eq!(
            found
                .iter()
                .map(|candidate| candidate.object_id)
                .collect::<Vec<_>>(),
            [id]
        );
    }

    #[tokio::test]
    async fn uses_hnsw_above_household_threshold() {
        let fixture = Fixture::new().await;
        fixture.many_documents(fixture.household, 1_000).await;
        let mut tx = fixture.begin(fixture.household).await;
        sqlx::query(
            "CREATE INDEX test_search_embedding_hnsw ON core.search_embeddings \
             USING hnsw ((embedding::vector(2)) vector_cosine_ops) \
             WHERE space = 'clip-vit-b32'",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let found = fixture.query(&[1.0, 0.0], 1).await;

        assert_eq!(found.len(), 200);
    }

    #[tokio::test]
    async fn small_household_in_large_space_has_full_recall() {
        let fixture = Fixture::new().await;
        let large_household = fixture.household("large").await;
        let id = Uuid::now_v7();
        fixture.document(fixture.household, id, "[0,1]").await;
        fixture.many_documents(large_household, 1_000).await;
        let mut tx = fixture.begin(large_household).await;
        sqlx::query(
            "CREATE INDEX test_search_embedding_hnsw ON core.search_embeddings \
             USING hnsw ((embedding::vector(2)) vector_cosine_ops) \
             WHERE space = 'clip-vit-b32'",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let found = fixture.query(&[0.0, 1.0], 1).await;

        assert_eq!(
            found
                .iter()
                .map(|candidate| candidate.object_id)
                .collect::<Vec<_>>(),
            [id]
        );
    }

    #[tokio::test]
    async fn every_search_is_planned_for_its_own_values() {
        let fixture = Fixture::new().await;
        fixture
            .document(fixture.household, Uuid::now_v7(), "[1,0]")
            .await;
        let mut tx = fixture.begin(fixture.household).await;

        for _ in 0..6 {
            let space = EmbeddingSpace::new("clip-vit-b32", 2, 0.3);
            let everyone = Filters::default();
            let found = semantic(&mut tx, &space, &[1.0, 0.0], &everyone, None, 0, 200).await;
            assert_eq!(found.unwrap().len(), 1);
        }

        // PostgreSQL plans a statement anew at every run unless it is kept under a name.
        let kept: Vec<String> = sqlx::query_scalar(
            "SELECT statement FROM pg_prepared_statements WHERE position($1 IN statement) > 0",
        )
        .bind("<=>")
        .fetch_all(tx.conn())
        .await
        .unwrap();
        assert_eq!(kept, Vec::<String>::new());
    }

    #[tokio::test]
    async fn drops_candidates_beyond_max_distance() {
        let fixture = Fixture::new().await;
        let near = Uuid::now_v7();
        fixture.document(fixture.household, near, "[1,0]").await;
        fixture
            .document(fixture.household, Uuid::now_v7(), "[0,1]")
            .await;

        let found = fixture.query(&[1.0, 0.0], 50_000).await;

        assert_eq!(
            found
                .iter()
                .map(|candidate| candidate.object_id)
                .collect::<Vec<_>>(),
            [near]
        );
    }
}
