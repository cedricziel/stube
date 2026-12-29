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

/// Module-bound storage. Pass the gateway completion on keyed mutations.
/// Before replaying stored JSON, open the collection and recheck current rights.
pub trait Records: Send + Sync {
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
