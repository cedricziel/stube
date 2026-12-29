//! Schema edits run under the same collection lock as grant and row mutations.
use super::{RecordStore, owner};
use stube_sdk::records::{Collection, FieldKind, SchemaChange};
use stube_sdk::{CoreProblem, HouseholdTx, Principal, Problem};
use uuid::Uuid;

// Even 256 fully JSON-escaped 256-byte labels fit the gateway's 1 MiB replay budget.
const MAX_FIELDS: usize = 256;

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}

pub(super) fn label(name: &str) -> Result<&str, Problem> {
    let name = name.trim();
    if name.is_empty() || name.len() > 256 || name.contains('\0') {
        return Err(invalid());
    }
    Ok(name)
}

impl RecordStore {
    /// Apply a managed edit from the host's module-bound provisioning context.
    /// The public Records service never exposes this entry point.
    ///
    /// # Errors
    /// Requires a current owner, managed collection, matching revision and valid edit.
    pub async fn provision(
        &self,
        actor: &Principal,
        id: Uuid,
        revision: i64,
        change: SchemaChange,
    ) -> Result<Collection, Problem> {
        let (mut tx, account) = self.begin(actor).await?;
        let table = self.authorized(&mut tx, account, id, true).await?;
        self.edit_schema(&mut tx, table, revision, change, true)
            .await?;
        let updated = self.authorized(&mut tx, account, id, false).await?;
        Self::finish(tx, None, updated).await
    }

    pub(super) async fn edit_schema(
        &self,
        tx: &mut HouseholdTx,
        table: Collection,
        revision: i64,
        change: SchemaChange,
        provisioning: bool,
    ) -> Result<(), Problem> {
        owner(&table)?;
        let managed: bool = sqlx::query_scalar(
            "SELECT managed FROM core.record_collections WHERE module = $1 AND id = $2",
        )
        .bind(self.module)
        .bind(table.id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        if managed != provisioning {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        if table.revision != revision {
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        }
        let mut title = table.title;
        match change {
            SchemaChange::Rename(name) => title = label(&name)?.into(),
            SchemaChange::Add { name, kind } => {
                let name = label(&name)?;
                if table.fields.len() >= MAX_FIELDS || table.fields.iter().any(|f| f.name == name) {
                    return Err(invalid());
                }
                let kind = match kind {
                    FieldKind::Text => "text",
                    FieldKind::Decimal => "decimal",
                    FieldKind::Boolean => "boolean",
                    FieldKind::Date => "date",
                };
                sqlx::query(
                    "INSERT INTO core.record_fields
                    (household_id,module,collection_id,id,name,kind,ordinal)
                    VALUES ($1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(tx.household())
                .bind(self.module)
                .bind(table.id)
                .bind(Uuid::now_v7())
                .bind(name)
                .bind(kind)
                .bind(i32::try_from(table.fields.len()).map_err(|_| invalid())?)
                .execute(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            }
            SchemaChange::RenameField { id, name } => {
                let name = label(&name)?;
                if !table.fields.iter().any(|f| f.id == id)
                    || table.fields.iter().any(|f| f.id != id && f.name == name)
                {
                    return Err(invalid());
                }
                sqlx::query(
                    "UPDATE core.record_fields SET name = $4
                    WHERE module = $1 AND collection_id = $2 AND id = $3",
                )
                .bind(self.module)
                .bind(table.id)
                .bind(id)
                .bind(name)
                .execute(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            }
            SchemaChange::ChangeType { .. } => return Err(invalid()),
        }
        sqlx::query(
            "UPDATE core.record_collections SET title = $3, revision = revision + 1
                     WHERE module = $1 AND id = $2",
        )
        .bind(self.module)
        .bind(table.id)
        .bind(title)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(())
    }
}
