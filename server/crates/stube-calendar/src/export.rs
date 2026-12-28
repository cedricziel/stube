//! Household export: every shared series as the `.ics` file that was saved.
use crate::{Calendar, database_error};
use futures_util::TryStreamExt as _;
use stube_sdk::{
    BoxFuture, ModuleCtx, Problem, TxScope,
    db::sqlx,
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
};
use uuid::Uuid;

const FORMATS: &[ExportFormat] = &[ExportFormat::new("icalendar", "RFC 5545", "ics")];

impl Exporter for Calendar {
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
            // The calendar belongs to the household, not to one of its accounts.
            if target != ExportTarget::Household {
                return Ok(());
            }
            let mut tx = ctx.begin(scope).await?;
            let household = tx.household().uuid();
            let mut series = sqlx::query_as::<_, (Uuid, String)>(
                "SELECT id,payload FROM events WHERE household_id=$1 AND calendar_id IS NULL ORDER BY id",
            )
            .bind(household)
            .fetch(tx.conn());
            while let Some((id, ical)) = series.try_next().await.map_err(database_error)? {
                let path = format!("calendar/{id}.ics");
                out.file(&path).await?.write_all(ical.as_bytes())?;
            }
            drop(series);
            tx.commit().await
        })
    }
}
