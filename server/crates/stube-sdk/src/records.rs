//! Typed household collections. The host binds the module and owns transactions.
use crate::{BoxFuture, IdempotencyCompletion, Principal, Problem};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The caller's current collection rights.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// May manage access and the schema.
    Owner,
    /// May read and write rows.
    Editor,
    /// May read rows.
    Reader,
}

/// Metadata visible to one member.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    /// Module-local collection ID.
    pub id: Uuid,
    /// Display name.
    pub title: String,
    /// Conditional revision, starting at one.
    pub revision: i64,
    /// Effective rights of the requesting member.
    pub role: Role,
}

/// A direct grant to a current member. Ownership cannot be transferred.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    /// Recipient in the current household.
    pub account_id: crate::AccountId,
    /// Reader or editor.
    pub role: Role,
}

/// The host reserves the collection type in every Records module's namespace.
#[cfg(feature = "core-mint")]
#[must_use]
pub fn collection_type() -> crate::authz::AuthzTypeDef {
    use crate::authz::{AuthzTypeDef, SubjectType};
    AuthzTypeDef::new("collection")
        .relation("owner", [SubjectType::ACCOUNT])
        .relation("reader", [SubjectType::ACCOUNT])
        .relation("editor", [SubjectType::ACCOUNT])
        .permission("view", ["owner", "editor", "reader"])
        .permission("edit", ["owner", "editor"])
        .visibility("view")
}

/// Module-bound storage. Pass the gateway completion on keyed mutations.
/// Before replaying stored JSON, open the collection and recheck current rights.
pub trait Records: Send + Sync {
    /// Inspect direct grants as the owner.
    fn grants<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<Grant>, Problem>>;
    /// Set a member's grant or revoke it with `None`. Requires the current revision.
    fn grant<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        revision: i64,
        account: crate::AccountId,
        role: Option<Role>,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Create a private collection owned by the caller.
    fn create<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        title: &'a str,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Hidden and unknown IDs both return not-found.
    fn open<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Discover only collections this caller can read.
    fn list<'a>(&'a self, actor: &'a Principal) -> BoxFuture<'a, Result<Vec<Collection>, Problem>>;
}
