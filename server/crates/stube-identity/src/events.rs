//! The membership and account `CloudEvents` of identity (design "Events"), written to the outbox in the
//! transaction that changes the membership, so an event exists exactly when its change does.

use stube_db::InstanceTx;
use stube_sdk::events::{EventError, NewEvent};
use stube_sdk::{AccountId, CORE_ID, GlobalId, HouseholdId, Role};

use crate::accounts::AccountError;

/// An account joined the household, or joined it again.
pub const MEMBERSHIP_CREATED: &str = "dev.stube.core.membership.created";
/// A member's role changed.
pub const MEMBERSHIP_UPDATED: &str = "dev.stube.core.membership.updated";
/// A membership ended.
pub const MEMBERSHIP_REMOVED: &str = "dev.stube.core.membership.removed";
/// An account is gone for good. Told to every household it is or was a member of, which
/// may still keep things of it.
pub const ACCOUNT_DELETED: &str = "dev.stube.core.account.deleted";

/// Publishes `type_` for `account`'s membership of `household`, with its `role`: the one it
/// has now, or had when it ended.
pub(crate) async fn publish(
    tx: &mut InstanceTx,
    household: HouseholdId,
    type_: &str,
    account: AccountId,
    role: Role,
) -> Result<(), AccountError> {
    let role = crate::accounts::role_str(role);
    send(tx, household, type_, account, Some(role)).await
}

/// Publishes [`ACCOUNT_DELETED`] about `account` in `household`.
pub(crate) async fn publish_deleted(
    tx: &mut InstanceTx,
    household: HouseholdId,
    account: AccountId,
) -> Result<(), AccountError> {
    send(tx, household, ACCOUNT_DELETED, account, None).await
}

async fn send(
    tx: &mut InstanceTx,
    household: HouseholdId,
    type_: &str,
    account: AccountId,
    role: Option<&str>,
) -> Result<(), AccountError> {
    let subject = GlobalId::from_parts(CORE_ID, "account", account.uuid())
        .map_err(|error| AccountError::Event(EventError::Invalid(error.to_string())))?;
    let mut data = serde_json::json!({ "account": subject.to_string() });
    if let Some(role) = role {
        data["role"] = role.into();
    }
    let event = NewEvent::new(type_, subject, data.to_string());
    stube_jobs::events::publish_instance(tx, household, event)
        .await
        .map_err(AccountError::Event)?;
    Ok(())
}
