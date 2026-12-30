//! An address book as one `.vcf` file, which address books import. A household gets the shared one
//! and the added ones that everyone sees, and a person their private one and those they added.
use crate::{ADDED, COLLECTIONS, Contacts, storage::database_error};
use futures_util::TryStreamExt as _;
use serde_json::json;
use stube_sdk::{
    BoxFuture, HouseholdTx, ModuleCtx, Problem, TxScope,
    collections::added::Row,
    db::sqlx,
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
};
use uuid::Uuid;

const FORMATS: &[ExportFormat] = &[ExportFormat::new("vcard", "RFC 2426", "vcf")];
/// The same in every household, so that it does not tell whether anyone has such a book.
const NOTE: &str = "Address books that not everyone in the household can see are not part of a \
household export. Each member can export their own under their account.\n";

/// What has to stand between this card and the next one in a file.
pub(crate) fn gap(card: &str) -> &'static str {
    if card.ends_with('\n') { "" } else { "\r\n" }
}

async fn write_cards(
    tx: &mut HouseholdTx,
    path: &str,
    book: Option<Uuid>,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    let mut file = out.file(path).await?;
    let mut cards = sqlx::query_scalar::<_, String>(
        "SELECT payload FROM cards
         WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2 ORDER BY href",
    )
    .bind(household)
    .bind(book)
    .fetch(tx.conn());
    while let Some(card) = cards.try_next().await.map_err(database_error)? {
        file.write_all(card.as_bytes())?;
        file.write_all(gap(&card).as_bytes())?;
    }
    Ok(())
}

/// A book that somebody added, with its name.
async fn write_added(
    tx: &mut HouseholdTx,
    row: &Row,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    let folder = format!("contacts/added/{}", row.id);
    let about = json!({"name": row.name}).to_string();
    let path = format!("{folder}/book.json");
    out.file(&path).await?.write_all(about.as_bytes())?;
    write_cards(tx, &format!("{folder}/contacts.vcf"), Some(row.id), out).await
}

impl Exporter for Contacts {
    fn formats(&self) -> &'static [ExportFormat] {
        FORMATS
    }

    fn export<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        target: ExportTarget,
        out: &'a mut dyn ExportSink,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let mut tx = ctx.begin(scope).await?;
            // Each added book is asked for when it is read, because an export can wait.
            match target {
                ExportTarget::Household => {
                    write_cards(&mut tx, "contacts/household.vcf", None, out).await?;
                    for row in ADDED.all(&mut tx).await? {
                        if ADDED.seen_by_household(ctx, &mut tx, row.id).await? {
                            write_added(&mut tx, &row, out).await?;
                        }
                    }
                    let mut note = out.file("contacts/private.txt").await?;
                    note.write_all(NOTE.as_bytes())?;
                }
                ExportTarget::Account(account) => {
                    let own = COLLECTIONS.private_of(ctx, &mut tx, account).await?;
                    if own.is_some() {
                        write_cards(&mut tx, "contacts/private.vcf", own, out).await?;
                    }
                    for row in ADDED.owned_by(ctx, &mut tx, account).await? {
                        if ADDED.may_export(ctx, &mut tx, account, row.id).await? {
                            write_added(&mut tx, &row, out).await?;
                        }
                    }
                }
                _ => return Ok(()),
            }
            tx.commit().await
        })
    }
}
