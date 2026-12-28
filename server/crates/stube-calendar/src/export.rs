//! Every event as the `.ics` file that was saved: the shared ones for a household, and the
//! private ones for the person whose they are.
use crate::{COLLECTIONS, Calendar, database_error};
use futures_util::TryStreamExt as _;
use stube_sdk::{
    BoxFuture, ModuleCtx, Problem, TxScope,
    db::sqlx,
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
};
use uuid::Uuid;

const FORMATS: &[ExportFormat] = &[ExportFormat::new("icalendar", "RFC 5545", "ics")];
/// The same in every household, so that it does not tell whether anyone has a private event.
const NOTE: &str = "Private calendars are not part of a household export. \
Each member can export their own under their account.\n";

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
            let mut tx = ctx.begin(scope).await?;
            let household = tx.household().uuid();
            let (folder, calendar) = match target {
                ExportTarget::Household => ("calendar", None),
                ExportTarget::Account(account) => {
                    let own = COLLECTIONS.private_of(ctx, &mut tx, account).await?;
                    let Some(own) = own else { return Ok(()) };
                    ("calendar/private", Some(own))
                }
                _ => return Ok(()),
            };
            let mut series = sqlx::query_as::<_, (Uuid, String)>(
                "SELECT id,payload FROM events
                 WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 ORDER BY id",
            )
            .bind(household)
            .bind(calendar)
            .fetch(tx.conn());
            while let Some((id, ical)) = series.try_next().await.map_err(database_error)? {
                let path = format!("{folder}/{id}.ics");
                out.file(&path).await?.write_all(ical.as_bytes())?;
            }
            if calendar.is_none() {
                let mut note = out.file("calendar/private.txt").await?;
                note.write_all(NOTE.as_bytes())?;
            }
            drop(series);
            tx.commit().await
        })
    }
}
