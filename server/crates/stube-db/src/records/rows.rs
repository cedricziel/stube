//! Collection locks serialize schema, grant and row edits. All effects use that transaction.
use super::{RecordStore, tuple};
use std::collections::BTreeMap;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::events::NewEvent;
use stube_sdk::records::{Collection, Deleted, FieldKind, Role, Row, Value};
use stube_sdk::{
    AccountId, ChangeKind, CoreProblem, GlobalId, HouseholdTx, IdempotencyCompletion, Principal,
    Problem,
};
use uuid::Uuid;

type Cells = BTreeMap<Uuid, serde_json::Value>;

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}

pub(super) fn decode(
    table: &Collection,
    id: Uuid,
    revision: i64,
    mut raw: Cells,
) -> Result<Row, Problem> {
    let mut cells = BTreeMap::new();
    for field in &table.fields {
        let Some(value) = raw.remove(&field.id) else {
            continue;
        };
        let cell = match (field.kind, value) {
            (FieldKind::Text, serde_json::Value::String(s)) => Value::Text(s),
            (FieldKind::Decimal, serde_json::Value::String(s)) => Value::Decimal(s),
            (FieldKind::Boolean, serde_json::Value::Bool(b)) => Value::Boolean(b),
            (FieldKind::Date, serde_json::Value::String(s)) => Value::Date(s),
            _ => return Err(Problem::core(CoreProblem::Internal)),
        };
        cells.insert(field.id, cell);
    }
    if !raw.is_empty() {
        return Err(Problem::core(CoreProblem::Internal));
    }
    Ok(Row {
        id,
        revision,
        cells,
    })
}

fn encode(row: &Row) -> Result<serde_json::Value, Problem> {
    let cells: Cells = row
        .cells
        .iter()
        .map(|(&id, value)| {
            (
                id,
                match value {
                    Value::Text(s) | Value::Decimal(s) | Value::Date(s) => s.clone().into(),
                    Value::Boolean(b) => (*b).into(),
                },
            )
        })
        .collect();
    let json = serde_json::to_value(cells).map_err(|e| Problem::internal(&e))?;
    if json.to_string().len() > 256 * 1024 {
        return Err(invalid());
    }
    Ok(json)
}

impl RecordStore {
    pub(super) async fn load(
        &self,
        tx: &mut HouseholdTx,
        table: &Collection,
        id: Uuid,
    ) -> Result<Row, Problem> {
        let (revision, sqlx::types::Json(raw)) = sqlx::query_as(
            "SELECT revision, cells FROM core.record_rows
             WHERE module = $1 AND collection_id = $2 AND id = $3",
        )
        .bind(self.module)
        .bind(table.id)
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        decode(table, id, revision, raw)
    }

    async fn writable(
        &self,
        actor: &Principal,
        id: Uuid,
    ) -> Result<(HouseholdTx, Collection), Problem> {
        let (mut tx, account) = self.begin(actor).await?;
        let table = self.authorized(&mut tx, account, id, true).await?;
        if table.role == Role::Reader {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        Ok((tx, table))
    }

    async fn advance(
        &self,
        tx: &mut HouseholdTx,
        table: &Collection,
        id: Uuid,
        revision: i64,
    ) -> Result<Row, Problem> {
        let mut row = self.load(tx, table, id).await?;
        if row.revision != revision {
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        }
        row.revision += 1;
        Ok(row)
    }

    pub(super) async fn save(
        &self,
        actor: &Principal,
        completion: Option<&IdempotencyCompletion>,
        id: Uuid,
        existing: Option<(Uuid, i64)>,
        edits: BTreeMap<Uuid, Option<Value>>,
    ) -> Result<Row, Problem> {
        let (mut tx, table) = self.writable(actor, id).await?;
        let mut row = if let Some((key, revision)) = existing {
            self.advance(&mut tx, &table, key, revision).await?
        } else {
            Row {
                id: Uuid::now_v7(),
                revision: 1,
                cells: BTreeMap::new(),
            }
        };
        let previous = existing.map(|_| row.cells.clone());
        let mut changed = Vec::new();
        for (key, value) in edits {
            let field = table
                .fields
                .iter()
                .find(|f| f.id == key)
                .ok_or_else(invalid)?;
            if row.cells.get(&key) == value.as_ref() {
                continue;
            }
            if let Some(value) = value {
                if !field.kind.accepts(&value) {
                    return Err(invalid());
                }
                row.cells.insert(key, value);
            } else {
                row.cells.remove(&key);
            }
            changed.push(key);
        }
        let cells = encode(&row)?;
        let crossings = match previous.as_ref() {
            Some(previous) if self.comparisons => {
                self.crossing_bindings(&mut tx, &table, row.id, previous, &row.cells)
                    .await?
            }
            _ => Vec::new(),
        };
        let kind = if existing.is_some() {
            sqlx::query(
                "UPDATE core.record_rows SET cells = $4, revision = $5
                 WHERE module = $1 AND collection_id = $2 AND id = $3",
            )
            .bind(self.module)
            .bind(id)
            .bind(row.id)
            .bind(cells)
            .bind(row.revision)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            ChangeKind::Updated
        } else {
            sqlx::query(
                "INSERT INTO core.record_rows (household_id, module, collection_id, id, cells)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(tx.household())
            .bind(self.module)
            .bind(id)
            .bind(row.id)
            .bind(cells)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            self.attach(&mut tx, actor, id, row.id).await?;
            ChangeKind::Created
        };
        self.publish(&mut tx, id, &row, kind, &changed, &crossings)
            .await?;
        Self::finish(tx, completion, row).await
    }

    async fn attach(
        &self,
        tx: &mut HouseholdTx,
        actor: &Principal,
        id: Uuid,
        row: Uuid,
    ) -> Result<(), Problem> {
        // Also establish the owner tuple for pre-grant inventories.
        let owner: AccountId = sqlx::query_scalar(
            "SELECT owner_id FROM core.record_collections WHERE module=$1 AND id=$2",
        )
        .bind(self.module)
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let parent = TupleKey::new(
            ObjectRef::new(format!("{}/record", self.module), row),
            "parent",
            SubjectRef::new(self.object(id).type_name, id),
        );
        let add = [
            TupleWrite::permanent(tuple(self.object(id), "owner", owner)),
            TupleWrite::permanent(parent),
        ];
        self.authz.write(tx, actor, &add, &[]).await?;
        Ok(())
    }

    pub(super) async fn erase(
        &self,
        actor: &Principal,
        completion: Option<&IdempotencyCompletion>,
        id: Uuid,
        key: Uuid,
        revision: i64,
    ) -> Result<Deleted, Problem> {
        let (mut tx, table) = self.writable(actor, id).await?;
        let row = self.advance(&mut tx, &table, key, revision).await?;
        sqlx::query("DELETE FROM core.record_rows WHERE module=$1 AND collection_id=$2 AND id=$3")
            .bind(self.module)
            .bind(id)
            .bind(row.id)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        self.authz
            .remove_object(
                &mut tx,
                actor,
                &ObjectRef::new(format!("{}/record", self.module), key),
            )
            .await?;
        let changed: Vec<_> = row.cells.keys().copied().collect();
        self.publish(&mut tx, id, &row, ChangeKind::Destroyed, &changed, &[])
            .await?;
        Self::finish(
            tx,
            completion,
            Deleted {
                id: key,
                revision: row.revision,
            },
        )
        .await
    }

    async fn publish(
        &self,
        tx: &mut HouseholdTx,
        id: Uuid,
        row: &Row,
        kind: ChangeKind,
        changed: &[Uuid],
        crossings: &[(Uuid, i64)],
    ) -> Result<(), Problem> {
        let suffix = match kind {
            ChangeKind::Created => "created",
            ChangeKind::Updated => "updated",
            ChangeKind::Destroyed => "deleted",
            _ => return Err(Problem::core(CoreProblem::Internal)),
        };
        let subject = GlobalId::from_parts(self.module, "record", row.id)
            .map_err(|e| Problem::internal(&e))?;
        let collection = GlobalId::from_parts(self.module, "collection", id)
            .map_err(|e| Problem::internal(&e))?;
        let data = serde_json::json!({
            "collection_id": collection.to_string(),
            "revision": row.revision,
            "changed_field_ids": changed,
        });
        let event = NewEvent::new(
            format!("dev.stube.records.record.{suffix}"),
            subject.clone(),
            data.to_string(),
        )
        .subject_version(row.revision);
        let event = self
            .events
            .publish(tx, event)
            .await
            .map_err(|e| Problem::internal(&e))?;
        self.record_crossings(tx, row.id, row.revision, event, crossings)
            .await?;
        self.changes
            .record(
                tx,
                &format!("{}/collection:{id}", self.module),
                &[(subject, kind)],
            )
            .await
    }
}
