//! Shopping operations shared by the REST and MCP adapters.

use serde::Serialize;
use serde_json::json;
use stube_ical::TaskChange;
use stube_sdk::{
    CoreProblem, FieldError, ModuleCtx, Page, PageRequest, Principal, Problem, db::sqlx,
    query_fingerprint,
};
use uuid::Uuid;

use crate::{
    deletions::Kind,
    phone::{OnPhone, on_one_line},
    store::{Store, failed},
};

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
    /// What its phone text needs people to know.
    #[serde(flatten)]
    pub phone: OnPhone,
}

impl Store {
    /// Adds an unchecked item. The caller commits the reply with the write.
    ///
    /// # Errors
    /// Returns validation for invalid labels or internal on database failure.
    pub async fn add_item(&mut self, label: &str) -> Result<Item, Problem> {
        self.add_item_to(label, None).await
    }
    pub(super) async fn add_item_to(
        &mut self,
        label: &str,
        list_id: Option<Uuid>,
    ) -> Result<Item, Problem> {
        let label = valid_label(label)?;
        let list_id = self.list_to_change(list_id, Kind::Item).await?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO shopping_items (household_id, id, label,list_id) VALUES ($1, $2, $3,$4)",
        )
        .bind(self.tx.household())
        .bind(id)
        .bind(label)
        .bind(list_id)
        .execute(self.tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Item {
            id,
            label: label.to_owned(),
            checked: false,
            revision: 0,
            phone: OnPhone::default(),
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
        let version = self.task(Kind::Item, id).await?.revision;
        if version != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let (label, current): (String, bool) =
            sqlx::query_as("SELECT label, checked FROM shopping_items WHERE id = $1")
                .bind(id)
                .fetch_one(self.tx.conn())
                .await
                .map_err(failed)?;
        let change = TaskChange {
            done: (current != checked).then_some(checked),
            ..TaskChange::default()
        };
        let phone = self.follow(id, &change).await?;
        let revision = if current == checked {
            version
        } else {
            sqlx::query_scalar(
                "UPDATE shopping_items SET checked = $2, revision = core.next_version(revision),
                updated_at = now() WHERE id = $1 RETURNING revision",
            )
            .bind(id)
            .bind(checked)
            .fetch_one(self.tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?
        };
        Ok(Item {
            id,
            label,
            checked,
            revision,
            phone,
        })
    }

    /// Renames the item for the revision the member saw.
    ///
    /// # Errors
    /// Invalid labels fail validation. A newer revision conflicts.
    pub(super) async fn rename_item(
        &mut self,
        id: Uuid,
        label: &str,
        revision: i64,
    ) -> Result<Item, Problem> {
        let label = valid_label(label)?;
        if self.task(Kind::Item, id).await?.revision != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let before: String = sqlx::query_scalar("SELECT label FROM shopping_items WHERE id=$1")
            .bind(id)
            .fetch_one(self.tx.conn())
            .await
            .map_err(failed)?;
        let change = TaskChange {
            title: (before != label).then(|| on_one_line(label)),
            ..TaskChange::default()
        };
        let phone = self.follow(id, &change).await?;
        let (checked, revision) = sqlx::query_as(
            "UPDATE shopping_items SET label = $2, revision = core.next_version(revision),
            updated_at = now() WHERE id = $1 RETURNING checked, revision",
        )
        .bind(id)
        .bind(label)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Item {
            id,
            label: label.to_owned(),
            checked,
            revision,
            phone,
        })
    }
}

fn valid_label(label: &str) -> Result<&str, Problem> {
    valid_text(label).map_err(|why| Problem::validation([FieldError::new("/label", why)]))
}

pub(super) fn valid_text(label: &str) -> Result<&str, &'static str> {
    let label = label.trim();
    if label.is_empty() || label.contains('\0') || label.chars().count() > 200 {
        return Err("Enter 1 to 200 characters without NUL.");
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
    let mut store = Store::open(ctx, principal).await?;
    let request = &selection.page;
    let list_id = store.list(selection.list_id, Kind::Item).await?;
    let mut tx = store.into_transaction();
    let fp = query_fingerprint(selection)?;
    let after = match &request.cursor {
        None => Uuid::nil(),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(principal, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let limit = request.limit();
    let mut rows: Vec<(Uuid, String, bool, i64, bool, bool)> = sqlx::query_as(
        "SELECT id, label, checked, revision, coalesce(p.has_more, false), coalesce(p.repeats, false)
         FROM shopping_items AS t LEFT JOIN phone_tasks AS p ON p.item_id = t.id
         WHERE id > $1 AND t.list_id IS NOT DISTINCT FROM $3 AND deleted_at IS NULL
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
        .map(|(id, label, checked, revision, more, repeats)| Item {
            id,
            label,
            checked,
            revision,
            phone: OnPhone::new(more, repeats),
        })
        .collect();
    Ok(Page { items, next_cursor })
}
