use crate::shopping::Shopping;
use serde::{Deserialize, Serialize};
use serde_json::json;
use stube_sdk::{
    CoreProblem, FieldError, HouseholdTx, ModuleCtx, Page, PageRequest, Principal, Problem,
    db::sqlx, query_fingerprint,
};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
pub(super) struct Selection {
    #[serde(flatten)]
    pub page: PageRequest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_id: Option<Uuid>,
}

// Only the native default uses NULL. A weekly task in Shopping still needs a foreign key.
pub(super) async fn membership(
    tx: &mut HouseholdTx,
    id: Option<Uuid>,
    native: &str,
) -> Result<Option<Uuid>, Problem> {
    let Some(id) = id else { return Ok(None) };
    sqlx::query_scalar("SELECT CASE WHEN legacy=$2 THEN NULL ELSE id END FROM lists WHERE id=$1")
        .bind(id)
        .bind(native)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

#[derive(Serialize)]
pub(super) struct List {
    id: Uuid,
    name: String,
    revision: i64,
    legacy: Option<String>,
}

type Row = (Uuid, String, i64, Option<String>);
impl From<Row> for List {
    fn from((id, name, revision, legacy): Row) -> Self {
        Self {
            id,
            name,
            revision,
            legacy,
        }
    }
}

pub(super) async fn page(
    ctx: &ModuleCtx,
    p: &Principal,
    request: &PageRequest,
) -> Result<Page<List>, Problem> {
    const OP: &str = "tasks_list_lists";
    let mut tx = Shopping::open(ctx, p).await?.into_transaction();
    let fp = query_fingerprint(request)?;
    let after = match &request.cursor {
        None => Uuid::nil(),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    if request.cursor.is_none() {
        sqlx::query(
            "INSERT INTO lists(household_id,id,name,legacy)
            VALUES ($1,$2,'Shopping','shopping'),($1,$3,'Chores','chores')
            ON CONFLICT (household_id,legacy) DO NOTHING",
        )
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    }
    let limit = request.limit();
    let mut rows: Vec<Row> = sqlx::query_as(
        "SELECT id,name,revision,legacy FROM lists WHERE id>$1 ORDER BY id LIMIT $2",
    )
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|r| ctx.cursors().seal(p, OP, fp, &json!(r.0)))
            .transpose()?
    } else {
        None
    };
    Ok(Page {
        items: rows.into_iter().map(List::from).collect(),
        next_cursor,
    })
}

pub(super) async fn save(
    tx: &mut HouseholdTx,
    name: &str,
    existing: Option<(Uuid, i64)>,
) -> Result<List, Problem> {
    let name = name.trim();
    if name.is_empty() || name.contains('\0') || name.chars().count() > 80 {
        return Err(Problem::validation([FieldError::new(
            "/name",
            "Enter 1 to 80 characters without NUL.",
        )]));
    }
    let row: Row = if let Some((id, revision)) = existing {
        let current: i64 = sqlx::query_scalar("SELECT revision FROM lists WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        if current != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        sqlx::query_as(
            "UPDATE lists SET name=$2, revision=core.next_version(revision)
             WHERE id=$1 RETURNING id,name,revision,legacy",
        )
        .bind(id)
        .bind(name)
        .fetch_one(tx.conn())
        .await
    } else {
        sqlx::query_as(
            "INSERT INTO lists(household_id,id,name) VALUES($1,$2,$3)
             RETURNING id,name,revision,legacy",
        )
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(name)
        .fetch_one(tx.conn())
        .await
    }
    .map_err(|e| Problem::internal(&e))?;
    Ok(row.into())
}
