//! Household export: the shared book as one `.vcf` file, which address books import.
use crate::Contacts;
use futures_util::TryStreamExt as _;
use stube_sdk::{
    BoxFuture, CoreProblem, ModuleCtx, Problem, TxScope,
    db::sqlx,
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
};

const FORMATS: &[ExportFormat] = &[ExportFormat::new("vcard", "RFC 2426", "vcf")];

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
            // The book belongs to the household, not to one of its accounts.
            if target != ExportTarget::Household {
                return Ok(());
            }
            let mut tx = ctx.begin(scope).await?;
            let household = tx.household().uuid();
            let mut file = out.file("contacts/household.vcf").await?;
            let mut cards = sqlx::query_scalar::<_, String>(
                "SELECT payload FROM cards WHERE household_id=$1 AND book_id IS NULL ORDER BY href",
            )
            .bind(household)
            .fetch(tx.conn());
            while let Some(card) = cards
                .try_next()
                .await
                .map_err(|_| Problem::core(CoreProblem::Internal))?
            {
                file.write_all(card.as_bytes())?;
                if !card.ends_with('\n') {
                    file.write_all(b"\r\n")?;
                }
            }
            drop(cards);
            tx.commit().await
        })
    }
}
