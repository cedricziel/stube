//! Files activities for user-initiated mutations.

use stube_sdk::activity::{ActivityType, NewActivity};
use stube_sdk::{GlobalId, HouseholdTx, ModuleCtx, Principal, Problem};
use uuid::Uuid;

/// Records an action by a principal with an account. Service mutations have no actor.
pub(crate) async fn record_user(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    kind: ActivityType,
    object: GlobalId,
    origin: Option<GlobalId>,
    target: Option<GlobalId>,
) -> Result<(), Problem> {
    if let Some(account) = principal.account_id() {
        let actor = GlobalId::from_parts("core", "account", account.uuid())
            .map_err(|error| Problem::internal(&error))?;
        let mut activity = NewActivity::new(kind, actor, object);
        if let Some(origin) = origin {
            activity = activity.origin(origin);
        }
        if let Some(target) = target {
            activity = activity.target(target);
        }
        ctx.activity()
            .map_err(|error| Problem::internal(&error))?
            .record(tx, activity)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    Ok(())
}

/// Records that `principal` created the node `id`.
pub(crate) async fn record_created(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    kind: crate::tree::Kind,
    id: Uuid,
) -> Result<(), Problem> {
    record_user(
        ctx,
        tx,
        principal,
        ActivityType::Create,
        node_id(kind, id)?,
        None,
        None,
    )
    .await
}

/// `files/<type>:<id>` as a global ID.
pub(crate) fn node_id(kind: crate::tree::Kind, id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("files", kind.segment(), id).map_err(|error| Problem::internal(&error))
}

/// A Files folder global ID.
pub(crate) fn folder_id(id: Uuid) -> Result<GlobalId, Problem> {
    node_id(crate::tree::Kind::Folder, id)
}
