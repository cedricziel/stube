//! An address book as one `.vcf` file, which address books import: the shared one for a
//! household, and the private one for the person whose it is.
use crate::{COLLECTIONS, Contacts};
use futures_util::TryStreamExt as _;
use stube_sdk::{
    BoxFuture, CoreProblem, ModuleCtx, Problem, TxScope,
    db::sqlx,
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
};

const FORMATS: &[ExportFormat] = &[ExportFormat::new("vcard", "RFC 2426", "vcf")];
/// The same in every household, so that it does not tell whether anyone has a private contact.
const NOTE: &str = "Private address books are not part of a household export. \
Each member can export their own under their account.\n";

/// What has to stand between this card and the next one in a file.
pub(crate) fn gap(card: &str) -> &'static str {
    if card.ends_with('\n') { "" } else { "\r\n" }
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
            let household = tx.household().uuid();
            let (path, book) = match target {
                ExportTarget::Household => ("contacts/household.vcf", None),
                ExportTarget::Account(account) => {
                    let own = COLLECTIONS.private_of(ctx, &mut tx, account).await?;
                    let Some(own) = own else { return Ok(()) };
                    ("contacts/private.vcf", Some(own))
                }
                _ => return Ok(()),
            };
            if book.is_none() {
                let mut note = out.file("contacts/private.txt").await?;
                note.write_all(NOTE.as_bytes())?;
            }
            let mut file = out.file(path).await?;
            let mut cards = sqlx::query_scalar::<_, String>(
                "SELECT payload FROM cards
                 WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2 ORDER BY href",
            )
            .bind(household)
            .bind(book)
            .fetch(tx.conn());
            while let Some(card) = cards
                .try_next()
                .await
                .map_err(|_| Problem::core(CoreProblem::Internal))?
            {
                file.write_all(card.as_bytes())?;
                file.write_all(gap(&card).as_bytes())?;
            }
            drop(cards);
            tx.commit().await
        })
    }
}
