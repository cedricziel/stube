//! Collections that a person adds beside the ones that `stube_sdk::collections` makes, each
//! with a name and a colour. This file does not say what a collection holds, so that a second
//! module can take it over.
//!
//! The table has the columns of `stube_sdk::collections` and `added`, `name`, `colour` and
//! `deleted_at`. The SDK gets a view of the rows that are not `added`.
use stube_sdk::{
    CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem,
    authz::{AuthzTypeDef, MAX_BATCH, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx::{self, AssertSqlSafe},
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

/// A collection that the caller may use.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Row {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) colour: String,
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
        let rows: Vec<Row> = sqlx::query_as(self.sql(
            "SELECT id,name,colour FROM {table}
             WHERE household_id=$1 AND added AND deleted_at IS NULL ORDER BY id",
        ))
        .bind(tx.household().uuid())
        .fetch_all(tx.conn())
        .await
        .map_err(failed)?;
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
        (name, colour): (&str, &str),
    ) -> Result<Uuid, Problem> {
        let (household, account) = (tx.household().uuid(), account(principal)?);
        // One request of a person at a time, so that they stay within the limit.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("{}:added:{household}:{account}", self.module))
            .execute(tx.conn())
            .await
            .map_err(failed)?;
        let id = Uuid::now_v7();
        let made = sqlx::query(self.sql(
            "INSERT INTO {table}(household_id,id,account_id,added,name,colour)
             SELECT $1,$2,$3,true,$4,$5 WHERE $6 >
               (SELECT count(*) FROM {table} WHERE household_id=$1 AND account_id=$3 AND added)",
        ))
        .bind(household)
        .bind(id)
        .bind(account)
        .bind(name)
        .bind(colour)
        .bind(LIMIT)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
        if made.rows_affected() == 0 {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        let owner = SubjectRef::new("core/account", account);
        let owns = TupleWrite::permanent(TupleKey::new(self.object(id), "owner", owner));
        ctx.authz()?.write(tx, principal, &[owns], &[]).await?;
        Ok(id)
    }

    /// Gives one that the caller owns another name or colour, for everyone who sees it.
    pub(crate) async fn change(
        self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
        (name, colour): (Option<&str>, Option<&str>),
    ) -> Result<Row, Problem> {
        sqlx::query_as(self.sql(
            "UPDATE {table} SET name=coalesce($4,name),colour=coalesce($5,colour)
             WHERE household_id=$1 AND id=$2 AND account_id=$3 AND added AND deleted_at IS NULL
             RETURNING id,name,colour",
        ))
        .bind(tx.household().uuid())
        .bind(id)
        .bind(account(principal)?)
        .bind(name)
        .bind(colour)
        .fetch_optional(tx.conn())
        .await
        .map_err(failed)?
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
    }
}
