//! Host-only comparison checks under the collection lock and live grants.
use super::RecordStore;
use stube_sdk::records::{Collection, ComparisonSource, FieldKind};
use stube_sdk::{CoreProblem, HouseholdTx, Principal, Problem};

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
}
