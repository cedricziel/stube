//! Files' household settings (files task 11.4, design D9 and D16): the trash retention.

use serde_json::json;
use stube_sdk::scope::TxScope;
use stube_sdk::{ModuleCtx, Problem, SettingsSchema};

/// The household's trash retention until it changes the setting.
pub const DEFAULT_RETENTION_DAYS: i64 = 30;

/// The shortest retention the setting accepts.
pub const MIN_RETENTION_DAYS: i64 = 1;

/// The longest retention the setting accepts.
pub const MAX_RETENTION_DAYS: i64 = 365;

/// The settings schema Files contributes: `trash_retention_days` in whole days, and
/// `read_scans`, whether scanned PDFs are read for their printed words.
#[must_use]
pub fn schema() -> SettingsSchema {
    SettingsSchema::new(
        json!({
            "type": "object",
            "properties": {
                "trash_retention_days": {
                    "type": "integer",
                    "minimum": MIN_RETENTION_DAYS,
                    "maximum": MAX_RETENTION_DAYS,
                    "default": DEFAULT_RETENTION_DAYS
                },
                "read_scans": {"type": "boolean", "default": true}
            }
        }),
        json!({"type": "object"}),
    )
}

/// The household's retention in days.
///
/// # Errors
///
/// The settings service's failure: a job that deletes must not fall back to a default
/// it cannot justify.
pub async fn retention_days(ctx: &ModuleCtx, scope: &TxScope) -> Result<i64, Problem> {
    let effective = ctx.settings(scope).await?;
    Ok(effective
        .household
        .get("trash_retention_days")
        .and_then(serde_json::Value::as_i64)
        .filter(|days| (MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(days))
        .unwrap_or(DEFAULT_RETENTION_DAYS))
}

/// Whether the household lets its scans be read; on until an admin turns it off.
///
/// # Errors
///
/// The settings service's failure: without the setting nothing is read.
pub async fn read_scans(ctx: &ModuleCtx, scope: &TxScope) -> Result<bool, Problem> {
    let effective = ctx.settings(scope).await?;
    Ok(effective
        .household
        .get("read_scans")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true))
}

/// [`retention_days`] for the listing's cosmetic `purge_at`, defaulting on failure.
pub async fn retention_days_or_default(ctx: &ModuleCtx, scope: &TxScope) -> i64 {
    match retention_days(ctx, scope).await {
        Ok(days) => days,
        Err(error) => {
            tracing::warn!(?error, "trash retention unavailable; using the default");
            DEFAULT_RETENTION_DAYS
        }
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::CompiledSettings;

    use super::{MAX_RETENTION_DAYS, MIN_RETENTION_DAYS};

    #[test]
    fn retention_schema_accepts_one_to_365_days() {
        let compiled = CompiledSettings::compile("files", &super::schema()).unwrap();

        assert_eq!(
            compiled.household().defaults(),
            &serde_json::json!({"trash_retention_days": 30, "read_scans": true})
        );
        for value in [MIN_RETENTION_DAYS, MAX_RETENTION_DAYS] {
            assert!(
                compiled
                    .household()
                    .validate(&serde_json::json!({"trash_retention_days": value}))
                    .is_ok(),
                "{value} is in range"
            );
        }
        for value in [0, MAX_RETENTION_DAYS + 1] {
            assert!(
                compiled
                    .household()
                    .validate(&serde_json::json!({"trash_retention_days": value}))
                    .is_err(),
                "{value} is out of range"
            );
        }
    }
}
