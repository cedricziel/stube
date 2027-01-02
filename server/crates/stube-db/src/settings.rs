//! `core.settings` and the [`SettingsStore`] service (design D16).

use std::collections::BTreeMap;

use serde_json::Value;
use stube_sdk::AccountId;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::settings::{CompiledSettings, EffectiveSettings};

/// Stored settings for the modules that declare a schema.
///
/// The schemas are compiled at startup ([`CompiledSettings`]); a module without one is
/// `not-found` here, and routes additionally refuse modules that are off for the
/// household.
#[derive(Debug)]
pub struct SettingsStore {
    modules: BTreeMap<String, CompiledSettings>,
}

impl SettingsStore {
    /// The store over compiled `modules` schemas, by module id.
    #[must_use]
    pub fn new(modules: impl IntoIterator<Item = (String, CompiledSettings)>) -> Self {
        Self {
            modules: modules.into_iter().collect(),
        }
    }

    /// Whether `module` declared a settings schema.
    #[must_use]
    pub fn contains(&self, module: &str) -> bool {
        self.modules.contains_key(module)
    }

    /// The keys of `patch` that no setting of `module` has: of the account's with `account`,
    /// otherwise of the household's.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema.
    pub fn undeclared<'a>(
        &self,
        module: &str,
        account: bool,
        patch: &'a Value,
    ) -> Result<Vec<&'a str>, Problem> {
        let compiled = self.module(module)?;
        let section = if account {
            compiled.account()
        } else {
            compiled.household()
        };
        let keys = patch.as_object().into_iter().flatten().map(|(key, _)| key);
        Ok(keys
            .map(String::as_str)
            .filter(|key| !section.declares(key))
            .collect())
    }

    /// The effective settings of `module`: every missing key from the schema defaults,
    /// and a stored value that no longer validates replaced by its default.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema, `internal` when the database fails.
    pub async fn effective(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
        account: Option<AccountId>,
    ) -> Result<EffectiveSettings, Problem> {
        let compiled = self.module(module)?;
        let household = self.load(tx, module, None).await?;
        let account_value = match account {
            Some(account) => self.load(tx, module, Some(account)).await?,
            None => None,
        };
        Ok(EffectiveSettings {
            household: compiled.household().effective(household.as_ref()),
            account: compiled.account().effective(account_value.as_ref()),
        })
    }

    /// Applies a JSON Merge Patch (RFC 7396) to the household settings of `module` and
    /// stores the validated result.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema, `validation` pointing at each invalid
    /// key, `internal` when the database fails.
    pub async fn patch_household(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
        patch: &Value,
        updated_by: Option<AccountId>,
    ) -> Result<EffectiveSettings, Problem> {
        self.write(tx, module, None, patch, updated_by).await?;
        self.effective(tx, module, updated_by).await
    }

    /// Applies a JSON Merge Patch (RFC 7396) to `account`'s settings of `module` and
    /// stores the validated result.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema, `validation` pointing at each invalid
    /// key, `internal` when the database fails.
    pub async fn patch_account(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
        account: AccountId,
        patch: &Value,
        updated_by: Option<AccountId>,
    ) -> Result<EffectiveSettings, Problem> {
        self.write(tx, module, Some(account), patch, updated_by)
            .await?;
        self.effective(tx, module, Some(account)).await
    }

    fn module(&self, module: &str) -> Result<&CompiledSettings, Problem> {
        self.modules
            .get(module)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    async fn write(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
        account: Option<AccountId>,
        patch: &Value,
        updated_by: Option<AccountId>,
    ) -> Result<(), Problem> {
        let compiled = self.module(module)?;
        let section = if account.is_some() {
            compiled.account()
        } else {
            compiled.household()
        };
        let stored = self.load(tx, module, account).await?;
        let mut value = section.effective(stored.as_ref());
        merge_patch(&mut value, patch);
        section.validate(&value).map_err(Problem::validation)?;
        sqlx::query(
            "INSERT INTO core.settings (household_id, module_id, account_id, value, updated_by) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (household_id, module_id, account_id) DO UPDATE \
             SET value = EXCLUDED.value, updated_at = now(), updated_by = EXCLUDED.updated_by",
        )
        .bind(tx.household())
        .bind(module)
        .bind(account)
        .bind(value)
        .bind(updated_by)
        .execute(tx.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn load(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
        account: Option<AccountId>,
    ) -> Result<Option<Value>, Problem> {
        sqlx::query_scalar(
            "SELECT value FROM core.settings \
             WHERE household_id = $1 AND module_id = $2 AND account_id IS NOT DISTINCT FROM $3",
        )
        .bind(tx.household())
        .bind(module)
        .bind(account)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)
    }
}

/// Deletes the settings of `module` in `tx`'s household, household and account scoped,
/// for a module data purge.
///
/// # Errors
///
/// `internal` when the database fails.
pub async fn delete_module(tx: &mut HouseholdTx, module: &str) -> Result<(), Problem> {
    sqlx::query("DELETE FROM core.settings WHERE household_id = $1 AND module_id = $2")
        .bind(tx.household())
        .bind(module)
        .execute(tx.conn())
        .await
        .map_err(internal)?;
    Ok(())
}

/// Applies RFC 7396: object members merge recursively, a null member removes the key, and
/// anything else replaces the target.
pub(crate) fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(members) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(serde_json::Map::new());
    }
    // The cast cannot fail: the value is an object.
    let Value::Object(target) = target else {
        unreachable!("the target was made an object")
    };
    for (key, value) in members {
        if value.is_null() {
            target.remove(key);
        } else {
            merge_patch(target.entry(key.clone()).or_insert(Value::Null), value);
        }
    }
}

/// A database failure in a settings operation is `internal`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "settings operation failed");
    Problem::core(CoreProblem::Internal)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::merge_patch;

    #[test]
    fn merge_patch_nests_replaces_and_removes() {
        let mut target = json!({
            "view": {"mode": "month", "density": "comfortable"},
            "week_start": "monday"
        });

        merge_patch(
            &mut target,
            &json!({"view": {"mode": "week"}, "week_start": null, "language": "de"}),
        );

        assert_eq!(
            target,
            json!({
                "view": {"mode": "week", "density": "comfortable"},
                "language": "de"
            })
        );
    }
}
