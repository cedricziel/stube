//! The household export's `core/notification-preferences.json`: who switched what, and
//! none of anybody's notifications.

use serde_json::{Value, json};
use stube_sdk::exports::{ExportFormat, ExportSink, ExportTarget, Exporter};
use stube_sdk::{BoxFuture, ModuleCtx, Problem, TxScope};
use uuid::Uuid;

use crate::prefs::Overrides;

const FORMATS: &[ExportFormat] = &[ExportFormat::new("json", "RFC 8259", "json")];

pub(crate) struct PreferencesExport;

impl Exporter for PreferencesExport {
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
            let account = match target {
                ExportTarget::Account(account) => Some(account.uuid()),
                _ => None,
            };
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, sqlx::types::Json<Overrides>)> = sqlx::query_as(
                "SELECT p.account_id, p.prefs FROM core.notification_preferences p \
                 JOIN core.memberships m USING (household_id, account_id) \
                 WHERE p.household_id = $1 AND ($2::uuid IS NULL OR p.account_id = $2) \
                 ORDER BY p.account_id",
            )
            .bind(tx.household().uuid())
            .bind(account)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            tx.commit().await?;
            let entries: Vec<Value> = rows
                .into_iter()
                .filter(|(_, overrides)| !overrides.0.categories.is_empty())
                .map(|(account, overrides)| {
                    json!({
                        "account": format!("stube:core:account:{account}"),
                        "categories": overrides.0.categories,
                    })
                })
                .collect();
            let text =
                serde_json::to_vec_pretty(&entries).map_err(|error| Problem::internal(&error))?;
            let mut file = out.file("core/notification-preferences.json").await?;
            file.write_all(&text)
        })
    }
}
