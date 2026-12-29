//! `core.module_instance_settings` and the [`InstanceSettingsStore`] service (files
//! design D25): one validated JSON document per module, in instance scope.

use std::collections::BTreeMap;

use serde_json::Value;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::settings::CompiledInstanceSettings;
use stube_sdk::{AccountId, IfMatch, InstanceAuditEntry, InstanceDocument};

use crate::{Db, DbError, InstanceTx};

/// Stored instance settings for the modules that declare an `InstanceSettingsSchema`.
///
/// The schemas are compiled at startup ([`CompiledInstanceSettings`]); a module without
/// one is `not-found` here. Rows live in instance scope, which no module transaction
/// reaches: the host calls this store behind `ctx.instance_settings()`.
#[derive(Debug)]
pub struct InstanceSettingsStore {
    modules: BTreeMap<String, CompiledInstanceSettings>,
}

impl InstanceSettingsStore {
    /// The store over compiled `modules` schemas, by module id.
    #[must_use]
    pub fn new(modules: impl IntoIterator<Item = (String, CompiledInstanceSettings)>) -> Self {
        Self {
            modules: modules.into_iter().collect(),
        }
    }

    /// The document of `module`: every missing member from the schema defaults, and a
    /// stored document that no longer validates replaced by its defaults.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema, `not_ready` when the pool is
    /// exhausted, `internal` when the database fails.
    pub async fn effective(&self, db: &Db, module: &str) -> Result<Value, Problem> {
        let compiled = self.module(module)?;
        let mut tx = db.instance_tx().await.map_err(|e| problem(&e))?;
        let stored: Option<Value> = sqlx::query_scalar(
            "SELECT value FROM core.module_instance_settings WHERE module_id = $1",
        )
        .bind(module)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| problem(&e.into()))?;
        tx.rollback().await.map_err(|e| problem(&e))?;
        Ok(compiled.effective(stored.as_ref()))
    }

    /// Replaces the document of `module` with `document`, validated against its schema,
    /// and returns the document readers see: defaults filled in, and a `null` member
    /// replaced by its default (RFC 7396), so a later `effective` returns the same value.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema, `validation` pointing at each invalid
    /// member, `not_ready` when the pool is exhausted, `internal` when the database
    /// fails.
    pub async fn put(
        &self,
        db: &Db,
        module: &str,
        document: &Value,
        updated_by: AccountId,
    ) -> Result<Value, Problem> {
        let compiled = self.module(module)?;
        // The input is checked as given, so an invalid member (a `null` where an object
        // must go, say) is reported rather than dropped by the merge.
        compiled.validate(document).map_err(Problem::validation)?;
        let stored = compiled.merged(document);
        compiled.validate(&stored).map_err(Problem::validation)?;
        let mut tx = db.instance_tx().await.map_err(|e| problem(&e))?;
        lock(&mut tx, module).await?;
        sqlx::query(
            "INSERT INTO core.module_instance_settings (module_id, value, updated_by) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (module_id) DO UPDATE \
             SET value = EXCLUDED.value, updated_at = now(), updated_by = EXCLUDED.updated_by",
        )
        .bind(module)
        .bind(&stored)
        .bind(updated_by)
        .execute(tx.conn())
        .await
        .map_err(|e| problem(&e.into()))?;
        tx.commit().await.map_err(|e| problem(&e))?;
        Ok(stored)
    }

    /// The id of the newest restore of the database, `None` when there was none.
    ///
    /// # Errors
    ///
    /// `not_ready` when the pool is exhausted, `internal` when the database fails.
    pub async fn last_restore(&self, db: &Db) -> Result<Option<String>, Problem> {
        let mut tx = db.instance_tx().await.map_err(|e| problem(&e))?;
        let restores = crate::restores::list(tx.conn())
            .await
            .map_err(|e| problem(&e.into()))?;
        tx.rollback().await.map_err(|e| problem(&e))?;
        let Some(restores) = restores else {
            return Ok(None);
        };
        restores
            .as_array()
            .and_then(|restores| restores.last()?.get("id")?.as_str())
            .map(|id| Some(id.to_owned()))
            .ok_or_else(|| {
                Problem::internal(&std::io::Error::other("the list of restores has no id"))
            })
    }

    fn module(&self, module: &str) -> Result<&CompiledInstanceSettings, Problem> {
        self.modules
            .get(module)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// Applies the JSON Merge Patch `patch` (RFC 7396) to the document of `module` in one
    /// transaction and returns the stored document. Writers of one module's document
    /// serialize on a transaction-scoped advisory lock, so a patch never loses another
    /// writer's member.
    ///
    /// # Errors
    ///
    /// `not-found` for a module without a schema, `validation` pointing at each invalid
    /// member of the merged document, `not_ready` when the pool is exhausted, `internal`
    /// when the database fails.
    pub async fn patch(
        &self,
        db: &Db,
        module: &str,
        patch: &Value,
        updated_by: AccountId,
    ) -> Result<Value, Problem> {
        self.merge(db, module, patch, updated_by, None).await
    }

    /// Like [`Self::patch`], but only while the document is at the version `if_match`
    /// names, and with `entry` in the audit log. Both are written or neither.
    ///
    /// # Errors
    ///
    /// Those of [`Self::patch`], and `precondition-failed` when the document changed.
    pub async fn change(
        &self,
        db: &Db,
        module: &str,
        patch: &Value,
        updated_by: AccountId,
        if_match: &IfMatch,
        entry: &InstanceAuditEntry,
    ) -> Result<InstanceDocument, Problem> {
        let stored = self
            .merge(db, module, patch, updated_by, Some((if_match, entry)))
            .await?;
        // A member the patch removed has its default again, for the next reader and in
        // the version the next change is checked against.
        let document = self.module(module)?.effective(Some(&stored));
        Ok(InstanceDocument::new(document))
    }

    async fn merge(
        &self,
        db: &Db,
        module: &str,
        patch: &Value,
        updated_by: AccountId,
        audited: Option<(&IfMatch, &InstanceAuditEntry)>,
    ) -> Result<Value, Problem> {
        let compiled = self.module(module)?;
        let mut tx = db.instance_tx().await.map_err(|e| problem(&e))?;
        lock(&mut tx, module).await?;
        let stored: Option<Value> = sqlx::query_scalar(
            "SELECT value FROM core.module_instance_settings WHERE module_id = $1",
        )
        .bind(module)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| problem(&e.into()))?;
        let mut document = compiled.effective(stored.as_ref());
        if let Some((if_match, _)) = audited {
            if_match.check(&InstanceDocument::version_of(&document))?;
        }
        crate::settings::merge_patch(&mut document, patch);
        compiled.validate(&document).map_err(Problem::validation)?;
        sqlx::query(
            "INSERT INTO core.module_instance_settings (module_id, value, updated_by) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (module_id) DO UPDATE \
             SET value = EXCLUDED.value, updated_at = now(), updated_by = EXCLUDED.updated_by",
        )
        .bind(module)
        .bind(&document)
        .bind(updated_by)
        .execute(tx.conn())
        .await
        .map_err(|e| problem(&e.into()))?;
        if let Some((_, entry)) = audited {
            crate::instance_audit::record(tx.conn(), module, updated_by, entry)
                .await
                .map_err(|e| problem(&e.into()))?;
        }
        tx.commit().await.map_err(|e| problem(&e))?;
        Ok(document)
    }
}

/// Makes the writers of the document of `module` wait for each other until `tx` ends.
async fn lock(tx: &mut InstanceTx, module: &str) -> Result<(), Problem> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("core.module_instance_settings:{module}"))
        .execute(tx.conn())
        .await
        .map_err(|e| problem(&e.into()))?;
    Ok(())
}

/// Pool exhaustion is overload (`not-ready`, retryable); anything else is logged and
/// `internal`.
fn problem(error: &DbError) -> Problem {
    if matches!(
        error,
        DbError::Sqlx(sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed)
    ) {
        return Problem::core(CoreProblem::NotReady);
    }
    tracing::error!(%error, "instance settings operation failed");
    Problem::core(CoreProblem::Internal)
}
