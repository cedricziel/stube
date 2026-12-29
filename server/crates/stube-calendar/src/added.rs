//! Collections that a person adds beside the ones that `stube_sdk::collections` makes, each
//! with a name. This file does not say what a collection holds, so that a second module can
//! take it over.
//!
//! The table has the columns of `stube_sdk::collections` and `added`, `name` and `deleted_at`,
//! and those that the module needs beside them. The SDK gets a view of the rows that are not
//! `added`.
use stube_sdk::{
    CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem,
    authz::{AuthzTypeDef, MAX_BATCH, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx::{self, AssertSqlSafe, QueryBuilder},
    time::{Duration, OffsetDateTime},
};
use uuid::Uuid;

/// What a module calls the collections that people add.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Added {
    pub(crate) module: &'static str,
    /// The local name of the object type.
    pub(crate) name: &'static str,
    pub(crate) table: &'static str,
}

/// How many one person can have. Deleted ones count until they are gone for good.
pub(crate) const LIMIT: i64 = 20;
/// How long a deleted one can come back.
const KEPT_DAYS: i32 = 30;

/// Columns that only the module knows, with their values.
pub(crate) type Columns<'a> = &'a [(&'static str, &'a str)];

/// A collection that the caller may use.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Row {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) deleted_at: Option<OffsetDateTime>,
}

impl Row {
    /// When a deleted one is gone for good.
    pub(crate) fn kept_until(&self) -> Option<OffsetDateTime> {
        let days = Duration::days(KEPT_DAYS.into());
        self.deleted_at.map(|deleted| deleted + days)
    }
}

fn failed(error: sqlx::Error) -> Problem {
    // A diagnostic can contain the name.
    drop(error);
    Problem::core(CoreProblem::Internal)
}

fn account(principal: &Principal) -> Result<Uuid, Problem> {
    let account = principal.account_id();
    Ok(account
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?
        .uuid())
}

impl Added {
    /// Managing the household gives no access to one, and a guest has none.
    pub(crate) fn authz_type(self) -> AuthzTypeDef {
        let people = [SubjectType::ACCOUNT, SubjectType::HOUSEHOLD_EDIT];
        AuthzTypeDef::new(self.name)
            .relation("owner", [SubjectType::ACCOUNT])
            .relation("viewer", people.clone())
            .relation("editor", people)
            .members_only_relation("owner")
            .members_only_relation("viewer")
            .members_only_relation("editor")
            .permission("edit", ["owner", "editor"])
            .permission("view", ["viewer", "edit"])
            .permission("share", ["owner"])
            .permission("delete", ["owner"])
            .visibility("view")
    }

    pub(crate) fn object(self, id: Uuid) -> ObjectRef {
        ObjectRef::new(format!("{}/{}", self.module, self.name), id)
    }

    fn sql(self, statement: &str) -> AssertSqlSafe<String> {
        AssertSqlSafe(statement.replace("{table}", self.table))
    }

    /// Those on which the caller holds `permission`, the oldest first. All other access goes
    /// through these. The caller checks the scopes of the token.
    pub(crate) async fn open(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
    ) -> Result<Vec<Row>, Problem> {
        let rows = sqlx::query_as(self.sql(
            "SELECT id,name,deleted_at FROM {table}
             WHERE household_id=$1 AND added AND deleted_at IS NULL ORDER BY id",
        ))
        .bind(tx.household().uuid())
        .fetch_all(tx.conn())
        .await
        .map_err(failed)?;
        self.held(ctx, tx, principal, permission, rows).await
    }

    /// Those that the caller deleted and can still bring back, the oldest first.
    pub(crate) async fn deleted(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
    ) -> Result<Vec<Row>, Problem> {
        let rows = sqlx::query_as(self.sql(
            "SELECT id,name,deleted_at FROM {table}
             WHERE household_id=$1 AND added AND deleted_at>now()-make_interval(days=>$2)
             ORDER BY id",
        ))
        .bind(tx.household().uuid())
        .bind(KEPT_DAYS)
        .fetch_all(tx.conn())
        .await
        .map_err(failed)?;
        self.held(ctx, tx, principal, "delete", rows).await
    }

    async fn held(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        permission: &str,
        rows: Vec<Row>,
    ) -> Result<Vec<Row>, Problem> {
        let objects: Vec<_> = rows.iter().map(|row| self.object(row.id)).collect();
        let mut held = Vec::with_capacity(rows.len());
        for objects in objects.chunks(MAX_BATCH) {
            let authz = ctx.authz()?;
            held.extend(
                authz
                    .check_batch(tx, principal, permission, objects)
                    .await?,
            );
        }
        let rows = rows.into_iter().zip(held);
        Ok(rows.filter_map(|(row, held)| held.then_some(row)).collect())
    }

    /// Makes one that only the caller sees. The caller of this function refuses guests.
    pub(crate) async fn create(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        name: &str,
        more: Columns<'_>,
    ) -> Result<Row, Problem> {
        let (household, account) = (tx.household().uuid(), account(principal)?);
        // One request of a person at a time, so that they stay within the limit.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("{}:added:{household}:{account}", self.module))
            .execute(tx.conn())
            .await
            .map_err(failed)?;
        let count: i64 =
            sqlx::query_scalar(self.sql(
                "SELECT count(*) FROM {table} WHERE household_id=$1 AND account_id=$2 AND added",
            ))
            .bind(household)
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .map_err(failed)?;
        if count >= LIMIT {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        let id = Uuid::now_v7();
        let mut insert = QueryBuilder::new("INSERT INTO ");
        insert.push(self.table);
        insert.push("(household_id,id,account_id,added,name");
        for (column, _) in more {
            insert.push(",").push(column);
        }
        insert.push(") VALUES (").push_bind(household);
        insert.push(",").push_bind(id);
        insert.push(",").push_bind(account);
        insert.push(",true,").push_bind(name);
        for (_, value) in more {
            insert.push(",").push_bind(*value);
        }
        insert.push(")");
        insert.build().execute(tx.conn()).await.map_err(failed)?;
        let owner = SubjectRef::new("core/account", account);
        let owns = TupleWrite::permanent(TupleKey::new(self.object(id), "owner", owner));
        ctx.authz()?.write(tx, principal, &[owns], &[]).await?;
        Ok(Row {
            id,
            name: name.to_owned(),
            deleted_at: None,
        })
    }

    /// Changes one that the caller owns, for everyone who sees it.
    pub(crate) async fn change(
        self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
        name: Option<&str>,
        more: Columns<'_>,
    ) -> Result<Row, Problem> {
        let mut update = QueryBuilder::new("UPDATE ");
        update.push(self.table);
        update.push(" SET name=coalesce(").push_bind(name);
        update.push(",name)");
        for (column, value) in more {
            update.push(",").push(column);
            update.push("=").push_bind(*value);
        }
        update.push(" WHERE household_id=");
        update.push_bind(tx.household().uuid());
        update.push(" AND id=").push_bind(id);
        update.push(" AND account_id=");
        update.push_bind(account(principal)?);
        update.push(" AND added AND deleted_at IS NULL RETURNING id,name,deleted_at");
        let changed = update.build_query_as().fetch_optional(tx.conn()).await;
        changed
            .map_err(failed)?
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
    }

    /// Deletes one that the caller can see. It is unknown from then on, and everything in it
    /// is kept for its owner's change of mind.
    pub(crate) async fn delete(
        self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<(), Problem> {
        let object = self.object(id);
        let authz = ctx.authz()?;
        if !authz.check(tx, principal, "delete", &object).await? {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        self.set_deleted(tx, id, "now()", "deleted_at IS NULL")
            .await
    }

    /// Brings back one of those that [`Added::deleted`] found, for its owner only.
    pub(crate) async fn restore(self, tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
        self.set_deleted(tx, id, "NULL", "deleted_at IS NOT NULL")
            .await
    }

    async fn set_deleted(
        self,
        tx: &mut HouseholdTx,
        id: Uuid,
        to: &'static str,
        from: &'static str,
    ) -> Result<(), Problem> {
        let changed = sqlx::query(self.sql(&format!(
            "UPDATE {{table}} SET deleted_at={to}
             WHERE household_id=$1 AND id=$2 AND added AND {from}"
        )))
        .bind(tx.household().uuid())
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        // Another request was first.
        if changed.rows_affected() == 0 {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        Ok(())
    }
}
