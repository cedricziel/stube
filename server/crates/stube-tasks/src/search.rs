//! Household search over list names, item labels and chore titles.
//!
//! Core search checks `view` when a query runs, which only household editors hold, so a
//! member losing access needs no reindex. Every write that changes a name, or deletes or
//! restores a row, documents it in the same transaction.
//!
//! The text of a first list that nobody renamed is its German name: the search finds the list
//! by it, and a client with German words knows from it to show that name. Any other document
//! has no text.

use std::sync::{Arc, OnceLock};

use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx, Problem,
    TxScope,
    db::sqlx,
    search::{DocumentPage, DocumentSource, IndexDocument, SearchSource},
    time::OffsetDateTime,
};
use uuid::Uuid;

use crate::store::{HOUSEHOLD, failed};

/// `2` from the start, so households that already have tasks are indexed after the upgrade.
const DOCUMENT_VERSION: u32 = 2;

/// `3` gave the first lists their German names, so their documents are built again.
const LIST_VERSION: u32 = 3;

const PAGE: usize = 200;

/// The three things a member can find.
#[derive(Debug, Clone, Copy)]
pub(super) enum Indexed {
    List,
    Item,
    Chore,
}

impl Indexed {
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Item => "item",
            Self::Chore => "chore",
        }
    }

    const fn version(self) -> u32 {
        match self {
            Self::List => LIST_VERSION,
            Self::Item | Self::Chore => DOCUMENT_VERSION,
        }
    }

    const fn select(self) -> &'static str {
        match self {
            Self::List => {
                "SELECT id,revision,name AS title,
                 CASE WHEN legacy='shopping' AND name='Shopping' THEN 'Einkaufen'
                 WHEN legacy='chores' AND name='Chores' THEN 'Hausarbeit' ELSE '' END AS body,
                 now() AS changed,deleted_at IS NOT NULL AS gone FROM household_lists"
            }
            Self::Item => {
                "SELECT id,revision,label AS title,'' AS body,updated_at AS changed,
                 deleted_at IS NOT NULL AS gone FROM shopping_items"
            }
            Self::Chore => {
                "SELECT id,revision,title,'' AS body,updated_at AS changed,
                 deleted_at IS NOT NULL AS gone FROM chores"
            }
        }
    }

    /// What only some people can see is in no search document.
    const fn shared(self) -> &'static str {
        match self {
            Self::List => "true",
            Self::Item | Self::Chore => HOUSEHOLD,
        }
    }

    /// The rows one deletion touched: its tasks, and the lists that hold them.
    const fn of_deletion(self) -> &'static str {
        match self {
            Self::List => {
                "id IN (SELECT list_id FROM shopping_items WHERE deletion_id=$1
                 UNION SELECT list_id FROM chores WHERE deletion_id=$1)"
            }
            Self::Item | Self::Chore => "deletion_id=$1",
        }
    }
}

/// ID, revision, title, text, when it changed, and whether it is deleted.
type Row = (Uuid, i64, String, String, OffsetDateTime, bool);

fn global(kind: Indexed, id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("tasks", kind.name(), id).map_err(|e| Problem::internal(&e))
}

fn document(
    kind: Indexed,
    (id, revision, title, body, changed, _): Row,
) -> Result<IndexDocument, Problem> {
    let id = global(kind, id)?;
    Ok(IndexDocument::new(
        id, revision, title, body, changed, changed,
    ))
}

/// Indexes each row matching `filter`, or removes it when it is deleted.
async fn submit(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    kind: Indexed,
    filter: &str,
    id: Uuid,
) -> Result<(), Problem> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE {filter} AND {}",
        kind.select(),
        kind.shared()
    )))
    .bind(id)
    .fetch_all(tx.conn())
    .await
    .map_err(failed)?;
    let search = ctx.search().map_err(|e| Problem::internal(&e))?;
    for row in rows {
        let (id, revision, .., gone) = row;
        if gone {
            search.remove(tx, &global(kind, id)?, revision).await
        } else {
            search.index(tx, document(kind, row)?).await
        }
        .map_err(|e| Problem::internal(&e))?;
    }
    Ok(())
}

/// Documents one row after it was written.
pub(super) async fn sync(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    kind: Indexed,
    id: Uuid,
) -> Result<(), Problem> {
    submit(ctx, tx, kind, "id=$1", id).await
}

/// Removes a task that got another ID, whatever its new list is.
pub(super) async fn remove(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    kind: Indexed,
    id: Uuid,
    revision: i64,
) -> Result<(), Problem> {
    ctx.search()
        .map_err(|e| Problem::internal(&e))?
        .remove(tx, &global(kind, id)?, revision)
        .await
        .map_err(|e| Problem::internal(&e))
}

/// Documents what a deletion removed, or what its undo brought back.
pub(super) async fn sync_deletion(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    deletion_id: Uuid,
) -> Result<(), Problem> {
    for kind in [Indexed::List, Indexed::Item, Indexed::Chore] {
        submit(ctx, tx, kind, kind.of_deletion(), deletion_id).await?;
    }
    Ok(())
}

pub(super) fn contribute(contributions: &mut Contributions, context: &Arc<OnceLock<ModuleCtx>>) {
    for kind in [Indexed::List, Indexed::Item, Indexed::Chore] {
        let documents = Documents(context.clone(), kind);
        contributions.add(
            SearchSource::new(format!("tasks/{}", kind.name()), Arc::new(documents))
                .version(kind.version()),
        );
    }
}

/// Pages one kind's live rows for a reindex.
struct Documents(Arc<OnceLock<ModuleCtx>>, Indexed);

impl DocumentSource for Documents {
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async move {
            let after = cursor
                .map(|cursor| {
                    Uuid::parse_str(&cursor).map_err(|_| {
                        Problem::validation([FieldError::new("/cursor", "must be a cursor")])
                    })
                })
                .transpose()?
                .unwrap_or_else(Uuid::nil);
            let ctx = self
                .0
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "{} WHERE deleted_at IS NULL AND id>$1 AND {} ORDER BY id LIMIT {PAGE}",
                self.1.select(),
                self.1.shared()
            )))
            .bind(after)
            .fetch_all(tx.conn())
            .await
            .map_err(failed)?;
            tx.commit().await?;
            let next = (rows.len() == PAGE)
                .then(|| rows.last().map(|row| row.0.to_string()))
                .flatten();
            let documents = rows
                .into_iter()
                .map(|row| document(self.1, row))
                .collect::<Result<_, _>>()?;
            Ok(DocumentPage::new(documents, next))
        })
    }
}

/// The titles that a new index would hold.
#[cfg(test)]
pub(super) async fn titles(ctx: &ModuleCtx, scope: &TxScope) -> Vec<String> {
    let context = Arc::new(OnceLock::from(ctx.clone()));
    let mut titles = Vec::new();
    for kind in [Indexed::List, Indexed::Item, Indexed::Chore] {
        let page = Documents(context.clone(), kind).page(scope, None).await;
        titles.extend(page.unwrap().documents.into_iter().map(|found| found.title));
    }
    titles
}
