//! Shopping operations shared by the REST and MCP adapters.

use serde::Serialize;
use serde_json::json;
use stube_sdk::{
    CoreProblem, FieldError, HouseholdTx, ModuleCtx, Page, PageRequest, Principal, Problem,
    TxScope, authz::ObjectRef, db::sqlx, query_fingerprint,
};
use uuid::Uuid;

/// A household shopping entry.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    /// Local item ID.
    pub id: Uuid,
    /// Trimmed user text.
    pub label: String,
    /// Whether a member bought the item.
    pub checked: bool,
    /// Expected revision for a correction.
    pub revision: i64,
}

/// A transaction authorized for the shared list.
#[derive(Debug)]
pub struct Shopping(HouseholdTx, pub(super) stube_sdk::AccountId);

impl Shopping {
    /// Checks live access before any read, mutation or replay.
    ///
    /// # Errors
    /// Requires an account with household edit permission and a working database.
    pub async fn open(ctx: &ModuleCtx, principal: &Principal) -> Result<Self, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let household = ObjectRef::new("core/household", scope.household().uuid());
        let mut tx = ctx.begin(&scope).await?;
        let caller = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        if !ctx
            .authz()?
            .check(&mut tx, principal, "edit", &household)
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        Ok(Self(tx, caller))
    }

    /// Adds an unchecked item. The caller commits the reply with the write.
    ///
    /// # Errors
    /// Returns validation for invalid labels or internal on database failure.
    pub async fn add(&mut self, label: &str) -> Result<Item, Problem> {
        let label = label.trim();
        if label.is_empty() || label.contains('\0') || label.chars().count() > 200 {
            return Err(Problem::validation([FieldError::new(
                "/label",
                "Enter 1 to 200 characters without NUL.",
            )]));
        }
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO shopping_items (household_id, id, label) VALUES ($1, $2, $3)")
            .bind(self.0.household())
            .bind(id)
            .bind(label)
            .execute(self.0.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        Ok(Item {
            id,
            label: label.to_owned(),
            checked: false,
            revision: 0,
        })
    }

    /// Sets the requested state only for the revision the shopper saw.
    ///
    /// # Errors
    /// An invisible item is missing. A newer revision conflicts.
    pub async fn set_checked(
        &mut self,
        id: Uuid,
        checked: bool,
        revision: i64,
    ) -> Result<Item, Problem> {
        let (label, current, version): (String, bool, i64) = sqlx::query_as(
            "SELECT label, checked, revision FROM shopping_items WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(self.0.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        if version != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let revision = if current == checked {
            version
        } else {
            sqlx::query_scalar(
                "UPDATE shopping_items SET checked = $2, revision = core.next_version(revision),
                updated_at = now() WHERE id = $1 RETURNING revision",
            )
            .bind(id)
            .bind(checked)
            .fetch_one(self.0.conn())
            .await
            .map_err(|e| Problem::internal(&e))?
        };
        Ok(Item {
            id,
            label,
            checked,
            revision,
        })
    }

    /// Returns the transaction for atomic reply storage and commit.
    #[must_use]
    pub fn into_transaction(self) -> HouseholdTx {
        self.0
    }
}

/// Returns shopping entries in UUID order.
///
/// # Errors
/// Returns forbidden without household edit, validation for a bad cursor, or
/// internal on storage failure.
pub async fn list(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: &PageRequest,
) -> Result<Page<Item>, Problem> {
    const OP: &str = "tasks_list_shopping";
    let mut tx = Shopping::open(ctx, principal).await?.into_transaction();
    let fp = query_fingerprint(request)?;
    let after = match &request.cursor {
        None => Uuid::nil(),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(principal, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let limit = request.limit();
    let mut rows: Vec<(Uuid, String, bool, i64)> = sqlx::query_as(
        "SELECT id, label, checked, revision FROM shopping_items
         WHERE id > $1 ORDER BY id LIMIT $2",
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
            .map(|row| ctx.cursors().seal(principal, OP, fp, &json!(row.0)))
            .transpose()?
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|(id, label, checked, revision)| Item {
            id,
            label,
            checked,
            revision,
        })
        .collect();
    Ok(Page { items, next_cursor })
}
