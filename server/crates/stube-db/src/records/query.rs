//! Typed keyset pagination. The gateway binds sealed cursors to actor and household.
use super::{RecordStore, rows};
use sqlx::types::Json;
use std::collections::BTreeMap;
use stube_sdk::records::{Collection, FieldKind, Page, Query, Value};
use stube_sdk::{CoreProblem, Principal, Problem, query_fingerprint};
use uuid::Uuid;

const OP: &str = "records.query";
type Entry = (
    Uuid,
    i64,
    Json<BTreeMap<Uuid, serde_json::Value>>,
    Option<String>,
);

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}

fn kind(table: &Collection, id: Uuid) -> Result<FieldKind, Problem> {
    table
        .fields
        .iter()
        .find(|f| f.id == id)
        .map(|f| f.kind)
        .ok_or_else(invalid)
}

fn filter(
    table: &Collection,
    query: &Query,
) -> Result<(Option<String>, Option<String>, bool), Problem> {
    let Some((id, value)) = &query.filter else {
        return Ok((None, None, false));
    };
    let ty = kind(table, *id)?;
    if !ty.accepts(value) {
        return Err(invalid());
    }
    let text = match value {
        Value::Text(s) | Value::Date(s) | Value::Decimal(s) => s.clone(),
        Value::Boolean(b) => b.to_string(),
    };
    Ok((Some(id.to_string()), Some(text), ty == FieldKind::Decimal))
}

// Only fixed SQL fragments are selected here. Field IDs and all data are bound.
// Preserve the original decimal string in the cursor, comparing it as numeric.
fn statement(decimal: bool, descending: bool) -> sqlx::AssertSqlSafe<String> {
    let cast = if decimal {
        "::numeric"
    } else {
        " COLLATE \"C\""
    };
    let (direction, after) = if descending {
        ("DESC", "<")
    } else {
        ("ASC", ">")
    };
    sqlx::AssertSqlSafe(format!(
        "WITH candidates AS (
           SELECT id, revision, cells,
             CASE WHEN $3::text IS NULL THEN id::text ELSE cells ->> $3 END AS sort_value
           FROM core.record_rows
           WHERE module = $1 AND collection_id = $2
             AND CASE WHEN $4::text IS NULL THEN true
                      WHEN $6 THEN (cells ->> $4)::numeric = $5::text::numeric
                      ELSE (cells ->> $4) = $5::text END
         )
         SELECT id, revision, cells, sort_value FROM candidates
         WHERE $7::uuid IS NULL
            OR (sort_value{cast} IS NOT DISTINCT FROM $8::text{cast} AND id > $7)
            OR ($8::text IS NOT NULL AND
                (sort_value IS NULL OR sort_value{cast} {after} $8::text{cast}))
         ORDER BY sort_value{cast} {direction} NULLS LAST, id ASC LIMIT $9"
    ))
}

impl RecordStore {
    pub(super) async fn page(
        &self,
        actor: &Principal,
        id: Uuid,
        query: Query,
    ) -> Result<Page, Problem> {
        let (mut tx, account) = self.begin(actor).await?;
        sqlx::query("SET LOCAL statement_timeout = '5s'")
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        let table = self.authorized(&mut tx, account, id, true).await?;
        let limit = query.limit.unwrap_or(50);
        if !(1..=100).contains(&limit) {
            return Err(invalid());
        }
        let (key, value, numeric) = filter(&table, &query)?;
        let sort = query
            .sort_field
            .map(|field| kind(&table, field))
            .transpose()?;
        let epoch = self.authz.acl_epoch(&mut tx).await?;
        let fp = query_fingerprint(&(
            self.module,
            id,
            table.revision,
            epoch,
            &query.filter,
            query.sort_field,
            query.descending,
        ))?;
        let (last_id, last_key): (Option<Uuid>, Option<String>) = match &query.cursor {
            None => (None, None),
            Some(cursor) => serde_json::from_value(self.cursors.open(actor, OP, fp, cursor)?)
                .map_err(|_| invalid())?,
        };
        let mut entries: Vec<Entry> = sqlx::query_as(statement(
            sort == Some(FieldKind::Decimal),
            query.descending,
        ))
        .bind(self.module)
        .bind(id)
        .bind(query.sort_field.map(|v| v.to_string()))
        .bind(key)
        .bind(value)
        .bind(numeric)
        .bind(last_id)
        .bind(last_key)
        .bind(i64::from(limit) + 1)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let next_cursor = if entries.len() > usize::from(limit) {
            entries.pop();
            let last = entries.last().ok_or_else(invalid)?;
            Some(
                self.cursors
                    .seal(actor, OP, fp, &serde_json::json!([last.0, last.3]))?,
            )
        } else {
            None
        };
        let items = entries
            .into_iter()
            .map(|(key, revision, Json(raw), _)| rows::decode(&table, key, revision, raw))
            .collect::<Result<_, _>>()?;
        tx.commit().await?;
        Ok(Page { items, next_cursor })
    }
}
