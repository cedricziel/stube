//! Collections that a person adds beside the ones that `stube_sdk::collections` makes, each
//! with a name and a colour. This file does not say what a collection holds, so that a second
//! module can take it over.
//!
//! The table has the columns of `stube_sdk::collections` and `added`, `name`, `colour` and
//! `deleted_at`. The SDK gets a view of the rows that are not `added`.
use stube_sdk::{
    CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem,
    authz::{AuthzTypeDef, MAX_BATCH, ObjectRef, SubjectType},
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
}
