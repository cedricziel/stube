//! Household transactions for the Records service, bound at registration.
mod comparisons;
mod export;
mod query;
mod rows;
mod schema;
use crate::{Db, DbError, ModuleTxSource};
pub use export::export_owned;
use std::collections::BTreeMap;
use std::sync::Arc;
use stube_sdk::authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::records::{Collection, Field, Grant, Records, Role, SchemaChange};
use stube_sdk::records::{Deleted, Page, Query, Row, Snapshot, Value};
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, HouseholdTx, IdempotencyCompletion, Principal, Problem,
    StoredResponse, TxScope, TxSource,
};
use stube_sdk::{Changes, Cursors, events::Events};
use uuid::Uuid;

/// Deletes the collections, fields and rows that `module` keeps for `tx`'s household. Rules of
/// other modules that watch one of the rows stay without a source, and the history of their runs
/// stays, as after deleting that row.
///
/// # Errors
/// `internal` when the database refuses a delete; `tx` must then roll back.
pub async fn purge_module(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    let household = tx.household();
    for statement in [
        "DELETE FROM core.record_rows WHERE household_id = $1 AND module = $2",
        "DELETE FROM core.record_fields WHERE household_id = $1 AND module = $2",
        "DELETE FROM core.record_collections WHERE household_id = $1 AND module = $2",
    ] {
        sqlx::query(statement)
            .bind(household)
            .bind(module)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
    }
    Ok(())
}

/// Deletes the comparison bindings and executions consumed by `module` in `tx`'s household.
///
/// # Errors
/// `internal` when the database refuses a delete; `tx` must then roll back.
pub async fn purge_consumer_comparisons(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    let bindings: Vec<Uuid> = sqlx::query_scalar(
        "SELECT binding_id FROM core.record_comparisons \
         WHERE household_id = $1 AND split_part(consumer, '.', 1) = $2 \
         ORDER BY binding_id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(module)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    delete_comparisons(tx, &bindings).await
}

/// Deletes the comparison bindings and executions created by `account` in `tx`'s household.
///
/// # Errors
/// `internal` when the database refuses a delete; `tx` must then roll back.
pub async fn purge_account_comparisons(tx: &mut HouseholdTx, account: Uuid) -> Result<(), Problem> {
    let bindings: Vec<Uuid> = sqlx::query_scalar(
        "SELECT binding_id FROM core.record_comparisons \
         WHERE household_id = $1 AND creator_id = $2 \
         ORDER BY binding_id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    delete_comparisons(tx, &bindings).await
}

async fn delete_comparisons(tx: &mut HouseholdTx, bindings: &[Uuid]) -> Result<(), Problem> {
    if bindings.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "DELETE FROM core.record_executions \
         WHERE household_id = $1 AND binding_id = ANY($2)",
    )
    .bind(tx.household())
    .bind(bindings)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    sqlx::query(
        "DELETE FROM core.record_comparisons \
         WHERE household_id = $1 AND binding_id = ANY($2)",
    )
    .bind(tx.household())
    .bind(bindings)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// One module's Records provider. Never accepts a namespace from the caller.
pub struct RecordStore {
    module: &'static str,
    source: ModuleTxSource,
    authz: Arc<dyn Authz>,
    changes: Arc<dyn Changes>,
    events: Arc<dyn Events>,
    cursors: Arc<dyn Cursors>,
    comparisons: bool,
}

impl std::fmt::Debug for RecordStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordStore")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl RecordStore {
    /// Bind the manifest ID to the transaction source and every SQL operation.
    ///
    /// # Errors
    /// Returns an error for an invalid module ID.
    pub fn new(
        db: Db,
        module: &'static str,
        authz: Arc<dyn Authz>,
        changes: Arc<dyn Changes>,
        events: Arc<dyn Events>,
        cursors: Arc<dyn Cursors>,
    ) -> Result<Self, DbError> {
        Ok(Self {
            module,
            authz,
            changes,
            events,
            cursors,
            comparisons: false,
            source: ModuleTxSource::new(db, module)?,
        })
    }

    /// Opt this module's store into host-owned comparison bindings.
    #[must_use]
    pub fn with_comparisons(mut self) -> Self {
        self.comparisons = true;
        self
    }

    fn scope(actor: &Principal) -> Result<(TxScope, AccountId), Problem> {
        let scope = TxScope::from_principal(actor)?;
        let account = actor
            .account_id()
            .filter(|_| actor.membership_role().is_some())
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        Ok((scope, account))
    }

    async fn begin(&self, actor: &Principal) -> Result<(HouseholdTx, AccountId), Problem> {
        let (scope, account) = Self::scope(actor)?;
        Ok((self.source.begin(&scope).await?, account))
    }

    fn object(&self, id: Uuid) -> ObjectRef {
        ObjectRef::new(format!("{}/collection", self.module), id)
    }

    async fn visible(
        module: &str,
        tx: &mut HouseholdTx,
        actor: AccountId,
        id: Option<Uuid>,
    ) -> Result<Vec<Collection>, Problem> {
        // Private collections predating grants have an immutable owner_id but no
        // tuple. Membership is required even for the creator.
        type Metadata = (Uuid, String, i64, bool, bool, sqlx::types::Json<Vec<Field>>);
        let rows: Vec<Metadata> = sqlx::query_as(
            "SELECT c.id, c.title, c.revision, c.owner_id = $2, COALESCE(t.relation = 'editor', false),
               COALESCE((SELECT jsonb_agg(jsonb_build_object('id', f.id, 'name', f.name, 'kind', f.kind)
                                          ORDER BY f.ordinal)
                         FROM core.record_fields f
                         WHERE f.household_id = c.household_id AND f.module = c.module
                           AND f.collection_id = c.id), '[]'::jsonb)
             FROM core.record_collections c
             LEFT JOIN core.authz_tuples t ON t.household_id = c.household_id
               AND t.object_type = $1 || '/collection' AND t.object_id = c.id
               AND t.subject_type = 'core/account' AND t.subject_id = $2
               AND t.subject_relation IS NULL AND (t.expires_at IS NULL OR t.expires_at > now())
               AND t.relation IN ('reader','editor')
             JOIN core.memberships m ON m.household_id = c.household_id AND m.account_id = $2
             WHERE c.module = $1 AND ($3::uuid IS NULL OR c.id = $3)
               AND (c.owner_id = $2 OR t.subject_id IS NOT NULL)
             ORDER BY c.id",
        )
        .bind(module)
        .bind(actor)
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(rows
            .into_iter()
            .map(|(id, title, revision, owner, editor, fields)| Collection {
                fields: fields.0,
                id,
                title,
                revision,
                role: if owner {
                    Role::Owner
                } else if editor {
                    Role::Editor
                } else {
                    Role::Reader
                },
            })
            .collect())
    }

    async fn lock_collection(&self, tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
        sqlx::query(
            "SELECT id FROM core.record_collections WHERE module = $1 AND id = $2 FOR UPDATE",
        )
        .bind(self.module)
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(())
    }

    async fn authorized(
        &self,
        tx: &mut HouseholdTx,
        actor: AccountId,
        id: Uuid,
        write: bool,
    ) -> Result<Collection, Problem> {
        if write {
            self.lock_collection(tx, id).await?;
        }
        Self::visible(self.module, tx, actor, Some(id))
            .await?
            .pop()
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    async fn member(tx: &mut HouseholdTx, account: AccountId) -> Result<bool, Problem> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.memberships WHERE account_id = $1 FOR KEY SHARE)",
        )
        .bind(account)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))
    }

    async fn finish<T: serde::Serialize>(
        mut tx: HouseholdTx,
        completion: Option<&IdempotencyCompletion>,
        created: T,
    ) -> Result<T, Problem> {
        if let Some(ticket) = completion {
            let response = StoredResponse {
                status: 200,
                headers: vec![("content-type".into(), "application/json".into())],
                body: serde_json::to_vec(&created)
                    .map_err(|e| Problem::internal(&e))?
                    .into(),
            };
            ticket.complete(tx.conn(), &response).await?;
        }
        tx.commit().await?;
        Ok(created)
    }
}

fn tuple(object: ObjectRef, role: &str, account: AccountId) -> TupleKey {
    TupleKey::new(
        object,
        role,
        SubjectRef::new("core/account", account.uuid()),
    )
}

fn owner(collection: &Collection) -> Result<(), Problem> {
    if collection.role != Role::Owner {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

impl Records for RecordStore {
    fn export<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Box<dyn Snapshot>, Problem>> {
        Box::pin(self.snapshot(actor, id))
    }
    fn query<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
        query: Query,
    ) -> BoxFuture<'a, Result<Page, Problem>> {
        Box::pin(self.page(actor, id, query))
    }
    fn insert<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        cells: BTreeMap<Uuid, Value>,
    ) -> BoxFuture<'a, Result<Row, Problem>> {
        Box::pin(async move {
            self.save(
                actor,
                completion,
                id,
                None,
                cells.into_iter().map(|(k, v)| (k, Some(v))).collect(),
            )
            .await
        })
    }
    fn get<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
        row: Uuid,
    ) -> BoxFuture<'a, Result<Row, Problem>> {
        Box::pin(async move {
            let (mut tx, account) = self.begin(actor).await?;
            // Read schema and cells under the same lock as edits.
            let table = self.authorized(&mut tx, account, id, true).await?;
            let found = self.load(&mut tx, &table, row).await?;
            tx.commit().await?;
            Ok(found)
        })
    }
    fn patch<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        row: Uuid,
        revision: i64,
        cells: BTreeMap<Uuid, Option<Value>>,
    ) -> BoxFuture<'a, Result<Row, Problem>> {
        Box::pin(async move {
            self.save(actor, completion, id, Some((row, revision)), cells)
                .await
        })
    }
    fn delete<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        row: Uuid,
        revision: i64,
    ) -> BoxFuture<'a, Result<Deleted, Problem>> {
        Box::pin(async move { self.erase(actor, completion, id, row, revision).await })
    }

    fn alter<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        revision: i64,
        change: SchemaChange,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async move {
            let (mut tx, account) = self.begin(actor).await?;
            let table = self.authorized(&mut tx, account, id, true).await?;
            self.edit_schema(&mut tx, table, revision, change, false)
                .await?;
            let updated = self.authorized(&mut tx, account, id, false).await?;
            Self::finish(tx, completion, updated).await
        })
    }

    fn grants<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<Grant>, Problem>> {
        Box::pin(async move {
            let (mut tx, account) = self.begin(actor).await?;
            owner(&self.authorized(&mut tx, account, id, false).await?)?;
            let rows: Vec<(AccountId, bool)> = sqlx::query_as(
                "SELECT t.subject_id, t.relation = 'editor' FROM core.authz_tuples t
                 JOIN core.memberships m ON m.household_id = t.household_id AND m.account_id = t.subject_id
                 WHERE t.object_type = $1 AND t.object_id = $2 AND t.subject_type = 'core/account'
                   AND t.subject_relation IS NULL AND t.relation IN ('reader','editor')
                   AND (t.expires_at IS NULL OR t.expires_at > now()) ORDER BY t.subject_id",
            )
            .bind(self.object(id).type_name)
            .bind(id)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
            Ok(rows
                .into_iter()
                .map(|(account_id, editor)| Grant {
                    account_id,
                    role: if editor { Role::Editor } else { Role::Reader },
                })
                .collect())
        })
    }

    fn grant<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        revision: i64,
        account: AccountId,
        role: Option<Role>,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async move {
            let (mut tx, caller) = self.begin(actor).await?;
            let mut table = self.authorized(&mut tx, caller, id, true).await?;
            owner(&table)?;
            if table.revision != revision {
                return Err(Problem::core(CoreProblem::PreconditionFailed));
            }
            if caller == account
                || role == Some(Role::Owner)
                || !Self::member(&mut tx, account).await?
            {
                return Err(Problem::core(CoreProblem::Validation));
            }
            let mut add = Vec::new();
            let mut remove = Vec::new();
            for (name, value) in [("reader", Role::Reader), ("editor", Role::Editor)] {
                let key = tuple(self.object(id), name, account);
                if role == Some(value) {
                    add.push(TupleWrite::permanent(key));
                } else {
                    remove.push(key);
                }
            }
            self.authz.write(&mut tx, actor, &add, &remove).await?;
            table.revision = sqlx::query_scalar(
                "UPDATE core.record_collections SET revision = revision + 1
                 WHERE module = $1 AND id = $2 RETURNING revision",
            )
            .bind(self.module)
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            Self::finish(tx, completion, table).await
        })
    }

    fn create<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        title: &'a str,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async move {
            let (mut tx, owner) = self.begin(actor).await?;
            if !Self::member(&mut tx, owner).await? {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            let title = schema::label(title)?;
            let created = Collection {
                id: Uuid::now_v7(),
                title: title.into(),
                revision: 1,
                role: Role::Owner,
                fields: Vec::new(),
            };
            sqlx::query(
                "INSERT INTO core.record_collections (household_id, module, id, owner_id, title)
                         VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(tx.household())
            .bind(self.module)
            .bind(created.id)
            .bind(owner)
            .bind(title)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            let key = tuple(self.object(created.id), "owner", owner);
            self.authz
                .write(&mut tx, actor, &[TupleWrite::permanent(key)], &[])
                .await?;
            Self::finish(tx, completion, created).await
        })
    }

    fn open<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async move {
            let (mut tx, account) = self.begin(actor).await?;
            let table = self.authorized(&mut tx, account, id, false).await?;
            tx.commit().await?;
            Ok(table)
        })
    }

    fn list<'a>(&'a self, actor: &'a Principal) -> BoxFuture<'a, Result<Vec<Collection>, Problem>> {
        Box::pin(async move {
            let (mut tx, account) = self.begin(actor).await?;
            let tables = Self::visible(self.module, &mut tx, account, None).await?;
            tx.commit().await?;
            Ok(tables)
        })
    }
}
