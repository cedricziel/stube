//! Every event as the `.ics` file that was saved. A household gets those of its shared
//! calendar and of the added ones that everyone sees, and a person those in their private
//! calendar and in the ones that they added.
use crate::{ADDED, COLLECTIONS, Calendar, database_error};
use futures_util::TryStreamExt as _;
use serde_json::json;
use stube_sdk::{
    AccountId, BoxFuture, HouseholdTx, ModuleCtx, Problem, TxScope,
    collections::added::Row,
    db::sqlx,
    exports::{ExportFormat, ExportSink, ExportTarget, Exporter},
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
};
use uuid::Uuid;

const FORMATS: &[ExportFormat] = &[ExportFormat::new("icalendar", "RFC 5545", "ics")];
/// The same in every household, so that it does not tell whether anyone has such a calendar.
const NOTE: &str = "Calendars that not everyone in the household can see are not part of a \
household export. Each member can export their own under their account.\n";

async fn write_events(
    tx: &mut HouseholdTx,
    folder: &str,
    calendar: Option<Uuid>,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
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
    Ok(())
}

/// A calendar that somebody added, with its name and colour.
async fn write_added(
    tx: &mut HouseholdTx,
    row: &Row,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    let folder = format!("calendar/added/{}", row.id);
    let colour: String =
        sqlx::query_scalar("SELECT colour FROM calendars WHERE household_id=$1 AND id=$2")
            .bind(tx.household().uuid())
            .bind(row.id)
            .fetch_one(tx.conn())
            .await
            .map_err(database_error)?;
    let refreshed_at = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
        "SELECT refreshed_at FROM subscriptions WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(tx.household().uuid())
    .bind(row.id)
    .fetch_optional(tx.conn())
    .await
    .map_err(database_error)?;
    let about = match refreshed_at {
        Some(refreshed_at) => {
            let refreshed_at = refreshed_at
                .map(|time| time.format(&Rfc3339))
                .transpose()
                .map_err(|error| Problem::internal(&error))?;
            json!({
                "name": row.name,
                "colour": colour,
                "subscribed": true,
                "refreshed_at": refreshed_at,
            })
        }
        None => json!({"name": row.name, "colour": colour}),
    }
    .to_string();
    let path = format!("{folder}/calendar.json");
    out.file(&path).await?.write_all(about.as_bytes())?;
    write_events(tx, &folder, Some(row.id), out).await
}

/// The calendars that this person added. A guest cannot open them and gets those that nobody
/// else sees. Each is asked for when it is read, because an export can wait.
async fn write_own(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    account: AccountId,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    for row in ADDED.owned_by(ctx, tx, account).await? {
        if ADDED.may_export(ctx, tx, account, row.id).await? {
            write_added(tx, &row, out).await?;
        }
    }
    Ok(())
}

/// The added calendars that everyone in the household sees, each asked for when it is read.
async fn write_shared(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    for row in ADDED.all(tx).await? {
        if ADDED.seen_by_household(ctx, tx, row.id).await? {
            write_added(tx, &row, out).await?;
        }
    }
    Ok(())
}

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
            match target {
                ExportTarget::Household => {
                    write_events(&mut tx, "calendar", None, out).await?;
                    write_shared(ctx, &mut tx, out).await?;
                    let mut note = out.file("calendar/private.txt").await?;
                    note.write_all(NOTE.as_bytes())?;
                }
                ExportTarget::Account(account) => {
                    let own = COLLECTIONS.private_of(ctx, &mut tx, account).await?;
                    if own.is_some() {
                        write_events(&mut tx, "calendar/private", own, out).await?;
                    }
                    write_own(ctx, &mut tx, account, out).await?;
                }
                _ => return Ok(()),
            }
            tx.commit().await
        })
    }
}
