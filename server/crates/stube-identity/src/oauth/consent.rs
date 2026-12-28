//! The consent extensions of `/mcp` (design.md §6): the registry identity
//! asks whether a grant needs the consent step, what the page shows and what the
//! grant records, so the authorization page and the token exchange read one list.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use stube_sdk::mcp::{ConsentExtension, ConsentRequest, ConsentSection};
use stube_sdk::{AccountId, ClientId, HouseholdId, HouseholdTx, Problem};

/// The resource path the extensions of `/mcp` apply to.
pub(crate) const MCP_RESOURCE: &str = "/mcp";

/// The consent extensions the binary attached, shared by the authorization
/// page and the token endpoint. Without any attached, `/mcp` consent records
/// no approval, and the MCP host then refuses every token.
#[derive(Clone, Default)]
pub struct ConsentExtensions(Arc<RwLock<Vec<Arc<dyn ConsentExtension>>>>);

impl std::fmt::Debug for ConsentExtensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsentExtensions")
            .field("attached", &self.applicable(MCP_RESOURCE).len())
            .finish()
    }
}

impl ConsentExtensions {
    /// Replaces the attached extensions with `extensions`.
    pub fn set(&self, extensions: Vec<Arc<dyn ConsentExtension>>) {
        *self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = extensions;
    }

    /// The extensions that render consent for `resource`.
    pub(crate) fn applicable(&self, resource: &str) -> Vec<Arc<dyn ConsentExtension>> {
        self.0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|extension| extension.applies_to(resource))
            .cloned()
            .collect()
    }

    /// Whether any extension renders consent for `/mcp`.
    pub(crate) fn has_mcp(&self) -> bool {
        !self.applicable(MCP_RESOURCE).is_empty()
    }

    /// Whether any extension of `/mcp` needs the person to consent for
    /// (`account`, `client`, `household`). Every applicable extension is asked,
    /// even after one answered yes, so each sees the grant being decided; a
    /// failing extension counts as needing it.
    pub(crate) async fn mcp_needs_consent(
        &self,
        account: AccountId,
        client: &ClientId,
        household: HouseholdId,
    ) -> bool {
        let mut needed = false;
        for extension in self.applicable(MCP_RESOURCE) {
            match extension.needs_consent(account, client, household).await {
                Ok(answer) => needed |= answer,
                Err(problem) => {
                    tracing::error!(?problem, "an MCP consent check failed; asking for consent");
                    needed = true;
                }
            }
        }
        needed
    }

    /// The sections every extension of `/mcp` renders for `request`.
    pub(crate) fn mcp_sections(&self, request: &ConsentRequest<'_>) -> Vec<ConsentSection> {
        self.applicable(MCP_RESOURCE)
            .iter()
            .flat_map(|extension| extension.sections(request))
            .collect()
    }

    /// Records the grant in `tx` with every extension of `/mcp`; the first
    /// failure aborts, and the caller rolls the transaction back.
    pub(crate) async fn mcp_granted(
        &self,
        tx: &mut HouseholdTx,
        request: &ConsentRequest<'_>,
        choices: &BTreeMap<String, bool>,
    ) -> Result<(), Problem> {
        for extension in self.applicable(MCP_RESOURCE) {
            extension.on_granted(tx, request, choices).await?;
        }
        Ok(())
    }

    /// Tells every extension of `/mcp` that the transaction of `request` ended.
    pub(crate) fn mcp_after_grant(&self, request: &ConsentRequest<'_>) {
        for extension in self.applicable(MCP_RESOURCE) {
            extension.after_grant(request);
        }
    }
}
