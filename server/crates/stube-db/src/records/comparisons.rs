//! Host-only comparison bindings, crossings and checks under the collection lock.
use super::RecordStore;
use std::collections::BTreeMap;
use stube_sdk::authz::is_valid_type_name;
use stube_sdk::events::EventId;
use stube_sdk::records::{Collection, ComparisonApproval, ComparisonSource, FieldKind, Value};
use stube_sdk::{AccountId, CoreProblem, GlobalId, HouseholdTx, Principal, Problem};
use uuid::Uuid;

const MAX_BINDINGS_PER_ROW: i64 = 16;

fn hidden() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}

fn decimal(cells: &BTreeMap<Uuid, Value>, field: Uuid) -> Option<&str> {
    let value = cells.get(&field)?;
    if !FieldKind::Decimal.accepts(value) {
        return None;
    }
    match value {
        Value::Decimal(text) => Some(text),
        _ => None,
    }
}

fn bound_decimal(table: &Collection, field: Uuid) -> bool {
    table
        .fields
        .iter()
        .any(|candidate| candidate.id == field && candidate.kind == FieldKind::Decimal)
}

fn qualified_consumer(consumer: &str) -> bool {
    let Some((module, rest)) = consumer.split_once('.') else {
        return false;
    };
    is_valid_type_name(module)
        && rest.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                && bytes.all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                })
        })
}

impl RecordStore {
    fn require_comparisons(&self) -> Result<(), Problem> {
        if self.comparisons {
            Ok(())
        } else {
            Err(hidden())
        }
    }

    fn validate_binding(generation: i64, consumer: &str) -> Result<(), Problem> {
        if qualified_consumer(consumer) && generation > 0 {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    /// Validate a comparison source under the collection lock and live grants.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, missing, managed or foreign reference,
    /// forbidden for a non-member, and validation for non-distinct or non-decimal
    /// operands.
    pub async fn check_comparison(
        &self,
        actor: &Principal,
        source: &ComparisonSource,
    ) -> Result<(), Problem> {
        self.require_comparisons()?;
        let (mut tx, _) = self.begin(actor).await?;
        self.check_comparison_in(&mut tx, actor, source).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Validate a comparison source inside the caller's transaction under the collection lock.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, another household, missing, managed or foreign
    /// reference, forbidden for a non-member, and validation for non-distinct or
    /// non-decimal operands.
    pub async fn check_comparison_in(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        source: &ComparisonSource,
    ) -> Result<(), Problem> {
        self.require_comparisons()?;
        let (scope, account) = Self::scope(actor)?;
        if scope.household() != tx.household() {
            return Err(hidden());
        }
        let table = self
            .authorized(tx, account, source.collection.uuid(), true)
            .await?;
        self.verify_comparison(tx, &table, source).await?;
        Ok(())
    }

    /// Bind a comparison inside the caller's transaction under the collection lock.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, another household, hidden or foreign binding,
    /// forbidden for a non-member, and validation for a malformed consumer, non-positive
    /// generation, stale or changed same-generation binding or full row.
    pub async fn bind_comparison_in(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        source: &ComparisonSource,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) -> Result<(), Problem> {
        self.require_comparisons()?;
        Self::validate_binding(generation, consumer)?;
        let (scope, account) = Self::scope(actor)?;
        if scope.household() != tx.household() {
            return Err(hidden());
        }
        let table = self
            .authorized(tx, account, source.collection.uuid(), true)
            .await?;
        if !Self::member(tx, account).await? {
            return Err(hidden());
        }
        self.verify_comparison(tx, &table, source).await?;
        let peers: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.record_comparisons
             WHERE module = $1 AND row_id = $2
               AND NOT (binding_id = $3 AND creator_id = $4
                 AND consumer IS NOT DISTINCT FROM $5)",
        )
        .bind(self.module)
        .bind(source.row.uuid())
        .bind(binding)
        .bind(account)
        .bind(consumer)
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
                stock_field_id, minimum_field_id, creator_id, consumer)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             ON CONFLICT (household_id, binding_id) DO UPDATE SET
               generation = EXCLUDED.generation,
               collection_id = EXCLUDED.collection_id,
               row_id = EXCLUDED.row_id,
               stock_field_id = EXCLUDED.stock_field_id,
               minimum_field_id = EXCLUDED.minimum_field_id
             WHERE record_comparisons.creator_id = EXCLUDED.creator_id
               AND record_comparisons.module = EXCLUDED.module
               AND record_comparisons.consumer = EXCLUDED.consumer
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
        .bind(consumer)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if saved.rows_affected() == 0 {
            let owner: Option<(AccountId, String, Option<String>)> = sqlx::query_as(
                "SELECT creator_id, module, consumer FROM core.record_comparisons
                 WHERE binding_id = $1",
            )
            .bind(binding)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            return match owner {
                Some((creator, module, stored))
                    if creator == account
                        && module == self.module
                        && stored.as_deref() == Some(consumer) =>
                {
                    Err(invalid())
                }
                _ => Err(hidden()),
            };
        }
        Ok(())
    }

    /// Disable the creator's binding generation inside the caller's transaction.
    ///
    /// # Errors
    /// Returns not-found for another household, another creator's, consumer's or
    /// module's binding or a non-member, validation for a malformed consumer or
    /// non-positive generation, and conflict when the generation is stale.
    pub async fn disable_comparison_in(
        tx: &mut HouseholdTx,
        actor: &Principal,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) -> Result<(), Problem> {
        Self::validate_binding(generation, consumer)?;
        let (scope, account) = Self::scope(actor)?;
        if scope.household() != tx.household() {
            return Err(hidden());
        }
        let module: Option<String> = sqlx::query_scalar(
            "SELECT module FROM core.record_comparisons
             WHERE binding_id = $1 AND creator_id = $2 AND consumer = $3",
        )
        .bind(binding)
        .bind(account)
        .bind(consumer)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let Some(module) = module else {
            return Err(hidden());
        };
        Self::disable_owned(tx, &module, account, binding, generation, consumer).await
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

    /// Hold the collection lock and exact active comparison binding in the caller's
    /// action transaction, rechecking live source access before returning.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, a mismatched or non-member actor, an unknown or
    /// malformed consumer, a non-positive generation, a wrong record global ID, a hidden,
    /// stale, disabled or changed binding, lost source grants, or a missing or changed
    /// source row.
    pub async fn lock_comparison_for_action(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        binding: Uuid,
        generation: i64,
        consumer: &str,
        row: &GlobalId,
    ) -> Result<(), Problem> {
        if !self.comparisons
            || generation <= 0
            || !qualified_consumer(consumer)
            || row.module() != self.module
            || row.type_name() != "record"
        {
            return Err(hidden());
        }
        let Ok((scope, account)) = Self::scope(actor) else {
            return Err(hidden());
        };
        if scope.household() != tx.household() {
            return Err(hidden());
        }
        let Some((Some(collection), _)) =
            Self::owner_binding(tx, self.module, binding, account, consumer).await?
        else {
            return Err(hidden());
        };
        self.lock_collection(tx, collection).await?;
        if !Self::member(tx, account).await? {
            return Err(hidden());
        }
        let table = self.authorized(tx, account, collection, false).await?;
        let locked: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT stock_field_id, minimum_field_id
             FROM core.record_comparisons
             WHERE household_id = $1 AND module = $2 AND binding_id = $3
               AND creator_id = $4 AND consumer = $5 AND generation = $6
               AND collection_id = $7 AND row_id = $8
               AND stock_field_id IS NOT NULL AND minimum_field_id IS NOT NULL
             FOR SHARE",
        )
        .bind(tx.household())
        .bind(self.module)
        .bind(binding)
        .bind(account)
        .bind(consumer)
        .bind(generation)
        .bind(collection)
        .bind(row.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let Some((stock, minimum)) = locked else {
            return Err(hidden());
        };
        let source = ComparisonSource {
            collection: GlobalId::from_parts(self.module, "collection", table.id)
                .map_err(|_| hidden())?,
            row: row.clone(),
            stock: GlobalId::from_parts(self.module, "field", stock).map_err(|_| hidden())?,
            minimum: GlobalId::from_parts(self.module, "field", minimum).map_err(|_| hidden())?,
        };
        self.verify_comparison(tx, &table, &source).await?;
        Ok(())
    }

    /// Confirm one active comparison approval inside the caller's transaction,
    /// holding the collection, membership, direct grant, binding and approval in
    /// that order.
    ///
    /// # Errors
    /// Returns forbidden for missing required scopes, not-found for an opt-out,
    /// foreign or absent binding or changed source, and conflict when the binding
    /// already holds a different approval.
    #[expect(
        clippy::too_many_lines,
        reason = "one confirmation under the D8 lock order"
    )]
    pub async fn confirm_comparison_in(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        approval: &ComparisonApproval,
        required_scopes: &[&str],
    ) -> Result<(), Problem> {
        type Existing = (
            String,
            i64,
            String,
            Vec<String>,
            String,
            sqlx::types::Json<serde_json::Value>,
            Option<Uuid>,
        );
        if !self.comparisons || approval.generation <= 0 || !qualified_consumer(&approval.consumer)
        {
            return Err(hidden());
        }
        let Ok((scope, account)) = Self::scope(actor) else {
            return Err(hidden());
        };
        let mut approved: Vec<String> = required_scopes.iter().map(ToString::to_string).collect();
        approved.sort_unstable();
        approved.dedup();
        if approved.is_empty()
            || !approved
                .iter()
                .all(|scope| !scope.is_empty() && actor.scopes().has(scope))
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        if scope.household() != tx.household() {
            return Err(hidden());
        }
        let Some((Some(collection), _)) = Self::owner_binding(
            tx,
            self.module,
            approval.binding,
            account,
            &approval.consumer,
        )
        .await?
        else {
            return Err(hidden());
        };
        self.lock_collection(tx, collection).await?;
        if !Self::member(tx, account).await? {
            return Err(hidden());
        }
        let table = self.authorized(tx, account, collection, false).await?;
        let tuple_id = if table.role == stube_sdk::records::Role::Owner {
            None
        } else {
            let found: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM core.authz_tuples
                 WHERE household_id = $1 AND object_type = $2 AND object_id = $3
                   AND relation IN ('reader', 'editor') AND subject_type = 'core/account'
                   AND subject_id = $4 AND subject_relation IS NULL
                   AND (expires_at IS NULL OR expires_at > clock_timestamp())
                 ORDER BY relation DESC LIMIT 1 FOR SHARE",
            )
            .bind(tx.household())
            .bind(self.object(collection).type_name)
            .bind(collection)
            .bind(account)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            Some(found.ok_or_else(hidden)?)
        };
        let (stock, minimum) = (approval.source.stock.uuid(), approval.source.minimum.uuid());
        let locked: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT stock_field_id, minimum_field_id
             FROM core.record_comparisons
             WHERE household_id = $1 AND module = $2 AND binding_id = $3
               AND creator_id = $4 AND consumer = $5 AND generation = $6
               AND collection_id = $7 AND row_id = $8
               AND stock_field_id = $9 AND minimum_field_id = $10
             FOR SHARE",
        )
        .bind(tx.household())
        .bind(self.module)
        .bind(approval.binding)
        .bind(account)
        .bind(&approval.consumer)
        .bind(approval.generation)
        .bind(collection)
        .bind(approval.source.row.uuid())
        .bind(stock)
        .bind(minimum)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if locked.is_none() {
            return Err(hidden());
        }
        self.verify_comparison(tx, &table, &approval.source).await?;
        let (rule, target) = (approval.rule.to_string(), approval.target.to_string());
        let existing: Option<Existing> = sqlx::query_as(
            "SELECT rule, generation, action, approved_scopes, target, input, tuple_id
             FROM core.record_approvals
             WHERE household_id = $1 AND binding_id = $2
             FOR UPDATE",
        )
        .bind(tx.household())
        .bind(approval.binding)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if let Some(tuple_id) = tuple_id {
            let live: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                   SELECT 1 FROM core.authz_tuples
                   WHERE household_id = $1 AND id = $2
                     AND object_type = $3 AND object_id = $4
                     AND relation IN ('reader', 'editor')
                     AND subject_type = 'core/account' AND subject_id = $5
                     AND subject_relation IS NULL
                     AND (expires_at IS NULL OR expires_at > clock_timestamp())
                 )",
            )
            .bind(tx.household())
            .bind(tuple_id)
            .bind(self.object(collection).type_name)
            .bind(collection)
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if !live {
                return Err(hidden());
            }
        }
        if let Some((saved_rule, generation, action, scopes, saved_target, input, saved_tuple)) =
            existing
        {
            return if saved_rule == rule
                && generation == approval.generation
                && action == approval.action
                && scopes == approved
                && saved_target == target
                && input.0 == approval.input
                && saved_tuple == tuple_id
            {
                Ok(())
            } else {
                Err(Problem::core(CoreProblem::Conflict))
            };
        }
        sqlx::query(
            "INSERT INTO core.record_approvals
               (household_id, binding_id, approval_id, rule, generation, module,
                collection_id, row_id, stock_field_id, minimum_field_id, creator_id,
                consumer, tuple_id, approved_scopes, action, target, input)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                     $15, $16, $17)",
        )
        .bind(tx.household())
        .bind(approval.binding)
        .bind(Uuid::now_v7())
        .bind(&rule)
        .bind(approval.generation)
        .bind(self.module)
        .bind(collection)
        .bind(approval.source.row.uuid())
        .bind(stock)
        .bind(minimum)
        .bind(account)
        .bind(&approval.consumer)
        .bind(tuple_id)
        .bind(approved)
        .bind(&approval.action)
        .bind(&target)
        .bind(&approval.input)
        .execute(tx.conn())
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(err)
                if err.code().as_deref() == Some("P0001")
                    && err.message()
                        == "shared approval requires an exact direct reader or editor grant" =>
            {
                hidden()
            }
            _ => Problem::internal(&e),
        })?;
        Ok(())
    }

    /// Bind one host-owned comparison to a row under the collection lock.
    ///
    /// `consumer` is the fully qualified registered subscriber selected by the host
    /// from the contribution registry, never inferred from the source module or public
    /// input. It is stored when the binding is created and must match exactly forever.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, hidden, foreign, another creator's or another
    /// consumer's binding (including a legacy binding without a consumer), and validation
    /// for an empty or malformed consumer name, a non-positive generation, a stale or
    /// changed same-generation binding or a full row.
    pub async fn bind_comparison(
        &self,
        actor: &Principal,
        source: &ComparisonSource,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) -> Result<(), Problem> {
        self.require_comparisons()?;
        Self::validate_binding(generation, consumer)?;
        let (mut tx, _) = self.begin(actor).await?;
        self.bind_comparison_in(&mut tx, actor, source, binding, generation, consumer)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn owner_binding(
        tx: &mut HouseholdTx,
        module: &str,
        binding: Uuid,
        account: AccountId,
        consumer: &str,
    ) -> Result<Option<(Option<Uuid>, i64)>, Problem> {
        sqlx::query_as(
            "SELECT collection_id, generation FROM core.record_comparisons
             WHERE module = $1 AND binding_id = $2 AND creator_id = $3 AND consumer = $4",
        )
        .bind(module)
        .bind(binding)
        .bind(account)
        .bind(consumer)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))
    }

    async fn disable_owned(
        tx: &mut HouseholdTx,
        module: &str,
        account: AccountId,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) -> Result<(), Problem> {
        let Some((collection, current)) =
            Self::owner_binding(tx, module, binding, account, consumer).await?
        else {
            return Err(hidden());
        };
        let Some(collection) = collection else {
            if !Self::member(tx, account).await? {
                return Err(hidden());
            }
            return if current == generation {
                Ok(())
            } else {
                Err(Problem::core(CoreProblem::PreconditionFailed))
            };
        };
        let locked: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM core.record_collections
             WHERE module = $1 AND id = $2 FOR UPDATE",
        )
        .bind(module)
        .bind(collection)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if locked.is_none() || !Self::member(tx, account).await? {
            return Err(hidden());
        }
        let cleared = sqlx::query(
            "UPDATE core.record_comparisons
             SET collection_id = NULL, row_id = NULL,
                 stock_field_id = NULL, minimum_field_id = NULL
             WHERE module = $1 AND binding_id = $2 AND creator_id = $3
               AND generation = $4 AND collection_id = $5 AND consumer = $6",
        )
        .bind(module)
        .bind(binding)
        .bind(account)
        .bind(generation)
        .bind(collection)
        .bind(consumer)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if cleared.rows_affected() == 0 {
            return match Self::owner_binding(tx, module, binding, account, consumer).await? {
                Some((None, current)) if current == generation => Ok(()),
                Some(_) => Err(Problem::core(CoreProblem::PreconditionFailed)),
                None => Err(hidden()),
            };
        }
        Ok(())
    }

    /// Disable the creator's binding generation under the collection lock, even after
    /// the creator lost source grants.
    ///
    /// `consumer` must be the same host-selected fully qualified registered subscriber
    /// that created the binding; the host must select it from the contribution registry.
    ///
    /// # Errors
    /// Returns not-found for an opt-out, hidden, foreign, another creator's or another
    /// consumer's binding (including a legacy binding without a consumer), validation
    /// for an empty or malformed consumer name or non-positive generation, and conflict
    /// when the owner's generation is stale.
    pub async fn disable_comparison(
        &self,
        actor: &Principal,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) -> Result<(), Problem> {
        self.require_comparisons()?;
        Self::validate_binding(generation, consumer)?;
        let (mut tx, account) = self.begin(actor).await?;
        Self::disable_owned(&mut tx, self.module, account, binding, generation, consumer).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn crossing_bindings(
        &self,
        tx: &mut HouseholdTx,
        table: &Collection,
        row_id: Uuid,
        previous: &BTreeMap<Uuid, Value>,
        next: &BTreeMap<Uuid, Value>,
    ) -> Result<Vec<(Uuid, i64)>, Problem> {
        let bindings: Vec<(Uuid, i64, Uuid, Uuid)> = sqlx::query_as(
            "SELECT binding_id, generation, stock_field_id, minimum_field_id
             FROM core.record_comparisons
             WHERE module = $1 AND collection_id = $2 AND row_id = $3
             ORDER BY binding_id LIMIT $4 FOR SHARE",
        )
        .bind(self.module)
        .bind(table.id)
        .bind(row_id)
        .bind(MAX_BINDINGS_PER_ROW)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let mut candidates = Vec::new();
        let mut generations = Vec::new();
        let mut old_stock = Vec::new();
        let mut old_minimum = Vec::new();
        let mut new_stock = Vec::new();
        let mut new_minimum = Vec::new();
        for (binding, generation, stock, minimum) in bindings {
            if !bound_decimal(table, stock) || !bound_decimal(table, minimum) {
                continue;
            }
            let (Some(os), Some(om), Some(ns), Some(nm)) = (
                decimal(previous, stock),
                decimal(previous, minimum),
                decimal(next, stock),
                decimal(next, minimum),
            ) else {
                continue;
            };
            candidates.push(binding);
            generations.push(generation);
            old_stock.push(os.to_owned());
            old_minimum.push(om.to_owned());
            new_stock.push(ns.to_owned());
            new_minimum.push(nm.to_owned());
        }
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let matched: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT item.binding_id, item.generation
             FROM unnest($1::uuid[], $2::bigint[], $3::text[], $4::text[], $5::text[], $6::text[])
               AS item(binding_id, generation, old_stock, old_minimum, new_stock, new_minimum)
             WHERE (item.old_stock)::numeric >= (item.old_minimum)::numeric
               AND (item.new_stock)::numeric < (item.new_minimum)::numeric",
        )
        .bind(candidates)
        .bind(generations)
        .bind(old_stock)
        .bind(old_minimum)
        .bind(new_stock)
        .bind(new_minimum)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(matched)
    }

    pub(super) async fn record_crossings(
        &self,
        tx: &mut HouseholdTx,
        row_id: Uuid,
        revision: i64,
        event: EventId,
        crossings: &[(Uuid, i64)],
    ) -> Result<(), Problem> {
        if crossings.is_empty() {
            return Ok(());
        }
        let (bindings, generations): (Vec<_>, Vec<_>) = crossings.iter().copied().unzip();
        sqlx::query(
            "INSERT INTO core.record_crossings
               (household_id, binding_id, generation, event_id, module, row_id, revision)
             SELECT $1::uuid, item.binding_id, item.generation, $2::uuid, $3::text,
                    $4::uuid, $5::bigint
             FROM unnest($6::uuid[], $7::bigint[]) AS item(binding_id, generation)",
        )
        .bind(tx.household())
        .bind(event.uuid())
        .bind(self.module)
        .bind(row_id)
        .bind(revision)
        .bind(bindings)
        .bind(generations)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(())
    }
}
