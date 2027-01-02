//! Sending and reading: both happen in the caller's transaction, or not at all.

use std::sync::Arc;

use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::notify::{
    NewNotification, NotificationId, Notify, NotifyError, SendOutcome, SubjectRead,
};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BoxFuture, CORE_ID};
use uuid::Uuid;

use crate::Catalog;
use crate::prefs::Overrides;

/// The notification service behind `ctx.notify()`.
pub struct NotifyService {
    catalog: Catalog,
    modules: Arc<dyn HouseholdModules>,
}

impl std::fmt::Debug for NotifyService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyService").finish_non_exhaustive()
    }
}

impl NotifyService {
    /// A service for the kinds in `catalog`; `modules` says which a household has on.
    #[must_use]
    pub fn new(catalog: Catalog, modules: Arc<dyn HouseholdModules>) -> Self {
        Self { catalog, modules }
    }

    async fn deliver(
        &self,
        tx: &mut HouseholdTx,
        notification: NewNotification,
    ) -> Result<SendOutcome, NotifyError> {
        let kind = self
            .catalog
            .get(&notification.kind)
            .ok_or(NotifyError::UnknownKind)?;
        notification.validate()?;
        let household = tx.household();
        if let Some((module, _)) = notification.kind.split_once('.')
            && module != CORE_ID
            && !self
                .modules
                .is_enabled(household, module)
                .await
                .map_err(|problem| NotifyError::Storage(format!("{problem:?}")))?
        {
            return Err(NotifyError::ModuleDisabled);
        }
        let recipient = notification.recipient.uuid();
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.memberships \
             WHERE household_id = $1 AND account_id = $2)",
        )
        .bind(household.uuid())
        .bind(recipient)
        .fetch_one(tx.conn())
        .await
        .map_err(storage)?;
        if !member {
            return Err(NotifyError::RecipientNotMember);
        }
        let overrides: Option<sqlx::types::Json<Overrides>> = sqlx::query_scalar(
            "SELECT prefs FROM core.notification_preferences \
             WHERE household_id = $1 AND account_id = $2",
        )
        .bind(household.uuid())
        .bind(recipient)
        .fetch_optional(tx.conn())
        .await
        .map_err(storage)?;
        if !overrides.unwrap_or_default().0.effective(kind).in_app {
            return Ok(SendOutcome::Suppressed);
        }
        let stored: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO core.notifications (household_id, id, account_id, kind, category, \
             title, body, subject, actor, dedup_key) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (household_id, account_id, kind, dedup_key) \
             WHERE dedup_key IS NOT NULL DO NOTHING RETURNING id",
        )
        .bind(household.uuid())
        .bind(Uuid::now_v7())
        .bind(recipient)
        .bind(&notification.kind)
        .bind(&kind.category)
        .bind(&notification.title)
        .bind(&notification.body)
        .bind(notification.subject.as_ref().map(ToString::to_string))
        .bind(notification.actor.map(|actor| actor.uuid()))
        .bind(&notification.dedup_key)
        .fetch_optional(tx.conn())
        .await
        .map_err(storage)?;
        if let Some(id) = stored {
            return identified(id).map(SendOutcome::Stored);
        }
        let existing: Uuid = sqlx::query_scalar(
            "SELECT id FROM core.notifications WHERE household_id = $1 AND account_id = $2 \
             AND kind = $3 AND dedup_key = $4",
        )
        .bind(household.uuid())
        .bind(recipient)
        .bind(&notification.kind)
        .bind(&notification.dedup_key)
        .fetch_one(tx.conn())
        .await
        .map_err(storage)?;
        identified(existing).map(SendOutcome::Deduplicated)
    }
}

/// Marks what `read.recipient` has not read about `read.subject`, of the module's kinds.
async fn mark_read(tx: &mut HouseholdTx, read: SubjectRead) -> Result<u64, NotifyError> {
    // An empty module would match the kinds that start with a dot, and say nothing useful.
    if read.module.is_empty() {
        return Err(NotifyError::Invalid("module".to_owned()));
    }
    let household = tx.household();
    let marked = sqlx::query(
        "UPDATE core.notifications SET read_at = now() \
         WHERE household_id = $1 AND account_id = $2 AND subject = $3 \
         AND read_at IS NULL AND dismissed_at IS NULL AND starts_with(kind, $4)",
    )
    .bind(household.uuid())
    .bind(read.recipient.uuid())
    .bind(read.subject.to_string())
    .bind(format!("{}.", read.module))
    .execute(tx.conn())
    .await
    .map_err(storage)?;
    Ok(marked.rows_affected())
}

#[expect(clippy::needless_pass_by_value, reason = "used with `map_err`")]
fn storage(error: sqlx::Error) -> NotifyError {
    stube_sdk::database::note(&error);
    NotifyError::Storage(error.to_string())
}

fn identified(id: Uuid) -> Result<NotificationId, NotifyError> {
    NotificationId::from_uuid(id).map_err(|error| NotifyError::Storage(error.to_string()))
}

impl Notify for NotifyService {
    fn send<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        notification: NewNotification,
    ) -> BoxFuture<'a, Result<SendOutcome, NotifyError>> {
        Box::pin(self.deliver(tx, notification))
    }

    fn mark_subject_read<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        read: SubjectRead,
    ) -> BoxFuture<'a, Result<u64, NotifyError>> {
        Box::pin(mark_read(tx, read))
    }
}
