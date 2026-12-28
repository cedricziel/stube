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
        self.add_to(label, None).await
    }
    pub(super) async fn add_to(
        &mut self,
        label: &str,
        list_id: Option<Uuid>,
    ) -> Result<Item, Problem> {
        let label = valid_label(label)?;
        let list_id = crate::lists::membership(&mut self.0, list_id, "shopping").await?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO shopping_items (household_id, id, label,list_id) VALUES ($1, $2, $3,$4)",
        )
        .bind(self.0.household())
        .bind(id)
        .bind(label)
        .bind(list_id)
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
            "SELECT label, checked, revision FROM shopping_items
             WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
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

    /// Renames the item for the revision the member saw.
    ///
    /// # Errors
    /// Invalid labels fail validation. A newer revision conflicts.
    pub(super) async fn rename(
        &mut self,
        id: Uuid,
        label: &str,
        revision: i64,
    ) -> Result<Item, Problem> {
        let label = valid_label(label)?;
        let (checked, version): (bool, i64) = sqlx::query_as(
            "SELECT checked, revision FROM shopping_items
                 WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(self.0.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        if version != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let revision = sqlx::query_scalar(
            "UPDATE shopping_items SET label = $2, revision = core.next_version(revision),
            updated_at = now() WHERE id = $1 RETURNING revision",
        )
        .bind(id)
        .bind(label)
        .fetch_one(self.0.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Item {
            id,
            label: label.to_owned(),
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

fn valid_label(label: &str) -> Result<&str, Problem> {
    let label = label.trim();
    if label.is_empty() || label.contains('\0') || label.chars().count() > 200 {
        return Err(Problem::validation([FieldError::new(
            "/label",
            "Enter 1 to 200 characters without NUL.",
        )]));
    }
    Ok(label)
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
    selected(
        ctx,
        principal,
        &crate::lists::Selection {
            page: request.clone(),
            list_id: None,
        },
    )
    .await
}
pub(super) async fn selected(
    ctx: &ModuleCtx,
    principal: &Principal,
    selection: &crate::lists::Selection,
) -> Result<Page<Item>, Problem> {
    const OP: &str = "tasks_list_shopping";
    let mut tx = Shopping::open(ctx, principal).await?.into_transaction();
    let request = &selection.page;
    let list_id = crate::lists::membership(&mut tx, selection.list_id, "shopping").await?;
    let fp = query_fingerprint(selection)?;
    let after = match &request.cursor {
        None => Uuid::nil(),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(principal, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let limit = request.limit();
    let mut rows: Vec<(Uuid, String, bool, i64)> = sqlx::query_as(
        "SELECT id, label, checked, revision FROM shopping_items
         WHERE id > $1 AND list_id IS NOT DISTINCT FROM $3 AND deleted_at IS NULL
         ORDER BY id LIMIT $2",
    )
    .bind(after)
    .bind(i64::from(limit) + 1)
    .bind(list_id)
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
