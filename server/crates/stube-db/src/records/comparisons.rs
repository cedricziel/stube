//! Host-only comparison bindings and checks under the collection lock.
use super::RecordStore;
use stube_sdk::records::{Collection, ComparisonSource, FieldKind};
use stube_sdk::{AccountId, CoreProblem, HouseholdTx, Principal, Problem};
use uuid::Uuid;

const MAX_BINDINGS_PER_ROW: i64 = 16;

fn hidden() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}

impl RecordStore {
    /// Validate a comparison source under the collection lock and live grants.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, missing, managed or foreign reference,
    /// and validation for non-distinct or non-decimal operands.
    pub async fn check_comparison(
        &self,
        actor: &Principal,
        source: &ComparisonSource,
    ) -> Result<(), Problem> {
        if !self.comparisons {
            return Err(hidden());
        }
        let (mut tx, account) = self.begin(actor).await?;
        let table = self
            .authorized(&mut tx, account, source.collection.uuid(), true)
            .await?;
        self.verify_comparison(&mut tx, &table, source).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Check a source inside the caller's transaction while it holds the lock.
    pub(crate) async fn verify_comparison(
        &self,
        tx: &mut HouseholdTx,
        table: &Collection,
        source: &ComparisonSource,
    ) -> Result<(), Problem> {
        if !self.comparisons {
            return Err(hidden());
        }
        if source.collection.module() != self.module
            || source.collection.type_name() != "collection"
            || source.collection.uuid() != table.id
        {
            return Err(hidden());
        }
        if source.row.module() != self.module || source.row.type_name() != "record" {
            return Err(hidden());
        }
        for field in [&source.stock, &source.minimum] {
            if field.module() != self.module || field.type_name() != "field" {
                return Err(hidden());
            }
        }
        let (stock, minimum) = (source.stock.uuid(), source.minimum.uuid());
        let managed: Option<bool> = sqlx::query_scalar(
            "SELECT managed FROM core.record_collections WHERE module = $1 AND id = $2",
        )
        .bind(self.module)
        .bind(table.id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if managed != Some(false) {
            return Err(hidden());
        }
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS (
               SELECT 1 FROM core.record_rows
               WHERE module = $1 AND collection_id = $2 AND id = $3
             )",
        )
        .bind(self.module)
        .bind(table.id)
        .bind(source.row.uuid())
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if !live {
            return Err(hidden());
        }
        let kinds = [stock, minimum].map(|id| {
            table
                .fields
                .iter()
                .find(|field| field.id == id)
                .map(|field| field.kind)
        });
        let [Some(stock_kind), Some(minimum_kind)] = kinds else {
            return Err(hidden());
        };
        if stock == minimum
            || stock_kind != FieldKind::Decimal
            || minimum_kind != FieldKind::Decimal
        {
            return Err(invalid());
        }
        Ok(())
    }

    /// Bind one host-owned comparison to a row under the collection lock.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, hidden, foreign or another creator's binding,
    /// and validation for a non-positive generation, a stale or changed same-generation
    /// binding or a full row.
    pub async fn bind_comparison(
        &self,
        actor: &Principal,
        source: &ComparisonSource,
        binding: Uuid,
        generation: i64,
    ) -> Result<(), Problem> {
        if !self.comparisons {
            return Err(hidden());
        }
        if generation <= 0 {
            return Err(invalid());
        }
        let (mut tx, account) = self.begin(actor).await?;
        let table = self
            .authorized(&mut tx, account, source.collection.uuid(), true)
            .await?;
        self.verify_comparison(&mut tx, &table, source).await?;
        let peers: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.record_comparisons
             WHERE module = $1 AND row_id = $2 AND binding_id <> $3",
        )
        .bind(self.module)
        .bind(source.row.uuid())
        .bind(binding)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if peers >= MAX_BINDINGS_PER_ROW {
            return Err(invalid());
        }
        let (stock, minimum) = (source.stock.uuid(), source.minimum.uuid());
        let saved = sqlx::query(
            "INSERT INTO core.record_comparisons
               (household_id, binding_id, generation, module, collection_id, row_id,
                stock_field_id, minimum_field_id, creator_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (household_id, binding_id) DO UPDATE SET
               generation = EXCLUDED.generation,
               collection_id = EXCLUDED.collection_id,
               row_id = EXCLUDED.row_id,
               stock_field_id = EXCLUDED.stock_field_id,
               minimum_field_id = EXCLUDED.minimum_field_id
             WHERE record_comparisons.creator_id = EXCLUDED.creator_id
               AND record_comparisons.module = EXCLUDED.module
               AND (
                 EXCLUDED.generation > record_comparisons.generation
                 OR (
                   EXCLUDED.generation = record_comparisons.generation
                   AND record_comparisons.collection_id = EXCLUDED.collection_id
                   AND record_comparisons.row_id = EXCLUDED.row_id
                   AND record_comparisons.stock_field_id = EXCLUDED.stock_field_id
                   AND record_comparisons.minimum_field_id = EXCLUDED.minimum_field_id
                 )
               )",
        )
        .bind(tx.household())
        .bind(binding)
        .bind(generation)
        .bind(self.module)
        .bind(table.id)
        .bind(source.row.uuid())
        .bind(stock)
        .bind(minimum)
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if saved.rows_affected() == 0 {
            let owner: Option<(AccountId, String)> = sqlx::query_as(
                "SELECT creator_id, module FROM core.record_comparisons
                 WHERE binding_id = $1",
            )
            .bind(binding)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            return match owner {
                Some((creator, module)) if creator == account && module == self.module => {
                    Err(invalid())
                }
                _ => Err(hidden()),
            };
        }
        tx.commit().await?;
        Ok(())
    }

    async fn owner_binding(
        &self,
        tx: &mut HouseholdTx,
        binding: Uuid,
        account: AccountId,
    ) -> Result<Option<(Option<Uuid>, i64)>, Problem> {
        sqlx::query_as(
            "SELECT collection_id, generation FROM core.record_comparisons
             WHERE module = $1 AND binding_id = $2 AND creator_id = $3",
        )
        .bind(self.module)
        .bind(binding)
        .bind(account)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))
    }

    /// Disable the creator's binding generation under the collection lock, even after
    /// the creator lost source grants.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, hidden, foreign or other creator's binding,
    /// and conflict when the owner's generation is stale.
    pub async fn disable_comparison(
        &self,
        actor: &Principal,
        binding: Uuid,
        generation: i64,
    ) -> Result<(), Problem> {
        if !self.comparisons {
            return Err(hidden());
        }
        if generation <= 0 {
            return Err(invalid());
        }
        let (mut tx, account) = self.begin(actor).await?;
        if !Self::member(&mut tx, account).await? {
            return Err(hidden());
        }
        let Some((collection, current)) = self.owner_binding(&mut tx, binding, account).await?
        else {
            return Err(hidden());
        };
        let Some(collection) = collection else {
            if current == generation {
                tx.commit().await?;
                return Ok(());
            }
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        };
        let locked: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM core.record_collections
             WHERE module = $1 AND id = $2 FOR UPDATE",
        )
        .bind(self.module)
        .bind(collection)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if locked.is_none() {
            return Err(hidden());
        }
        let cleared = sqlx::query(
            "UPDATE core.record_comparisons
             SET collection_id = NULL, row_id = NULL,
                 stock_field_id = NULL, minimum_field_id = NULL
             WHERE module = $1 AND binding_id = $2 AND creator_id = $3
               AND generation = $4 AND collection_id = $5",
        )
        .bind(self.module)
        .bind(binding)
        .bind(account)
        .bind(generation)
        .bind(collection)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if cleared.rows_affected() == 0 {
            return match self.owner_binding(&mut tx, binding, account).await? {
                Some((None, current)) if current == generation => {
                    tx.commit().await?;
                    Ok(())
                }
                Some(_) => Err(Problem::core(CoreProblem::PreconditionFailed)),
                None => Err(hidden()),
            };
        }
        sqlx::query(
            "DELETE FROM core.record_crossings
             WHERE module = $1 AND binding_id = $2",
        )
        .bind(self.module)
        .bind(binding)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        tx.commit().await?;
        Ok(())
    }
}
