use serde::Serialize;

use crate::BoxFuture;
use crate::contributions::Contributions;
use crate::ctx::ModuleCtx;
use crate::ids::GlobalId;
use crate::migration::Migration;
use crate::problem::Problem;

/// The module contract version this core implements. Additive changes bump the minor
/// version, removals and signature changes the major (R49). 1.0.0 is the contract as of
/// the first release; changes before that release do not bump it.
pub const MODULE_CONTRACT_VERSION: semver::Version = semver::Version::new(1, 68, 0);

/// A core service a module may use. Declared in the [`Manifest`]; using an undeclared
/// capability fails, and declaring one the server does not provide aborts startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Capability {
    /// The module's own database schema.
    Db,
    /// Module-bound structured collections.
    Records,
    /// Host-owned comparison bindings on Records (no raw access).
    RecordComparisons,
    /// Host-dispatched module actions (`ctx`/host invoke through contributions).
    Actions,
    /// Blob storage.
    Blobs,
    /// The search index.
    Search,
    /// The activity feed.
    Activity,
    /// Background jobs.
    Jobs,
    /// Events.
    Events,
    /// MCP tools, resources and prompts.
    Mcp,
    /// Authorization checks and relation tuples.
    Authz,
    /// Outbound HTTP to the given hosts (reserved; no provider yet).
    HttpOutbound(Hosts),
    /// User notifications (`ctx.notify()`).
    Notify,
    /// Outgoing mail (reserved; no provider yet).
    Mail,
    /// A per-module scratch directory (music design D16).
    Scratch,
    /// Previews of the module's files (change `shared-thumbnails`).
    Thumbnails,
    /// The dates that other modules offer (change `calendar-birthdays`).
    Dates,
    /// A capability given by name, as declared by components that cannot name the enum
    /// (WIT). A name that is not one of the above aborts startup.
    Named(&'static str),
}

impl Capability {
    /// One of each known capability, for hosts that register providers.
    pub const KNOWN: &'static [Self] = &[
        Self::Db,
        Self::Records,
        Self::RecordComparisons,
        Self::Actions,
        Self::Blobs,
        Self::Search,
        Self::Activity,
        Self::Jobs,
        Self::Events,
        Self::Mcp,
        Self::Authz,
        Self::HttpOutbound(Hosts::Any),
        Self::Notify,
        Self::Mail,
        Self::Scratch,
        Self::Thumbnails,
        Self::Dates,
    ];

    /// The capability's name, e.g. `db` or `http_outbound`. [`Capability::Named`] values
    /// return their name, so `Named("db")` and `Db` name the same capability.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Db => "db",
            Self::Records => "records",
            Self::RecordComparisons => "record-comparisons",
            Self::Actions => "actions",
            Self::Blobs => "blobs",
            Self::Search => "search",
            Self::Activity => "activity",
            Self::Jobs => "jobs",
            Self::Events => "events",
            Self::Mcp => "mcp",
            Self::Authz => "authz",
            Self::HttpOutbound(_) => "http_outbound",
            Self::Notify => "notify",
            Self::Mail => "mail",
            Self::Scratch => "scratch",
            Self::Thumbnails => "thumbnails",
            Self::Dates => "dates",
            Self::Named(name) => name,
        }
    }

    /// Whether this names one of the [`Capability::KNOWN`] capabilities.
    #[must_use]
    pub fn is_known(&self) -> bool {
        match self {
            Self::Named(name) => Self::KNOWN.iter().any(|known| known.name() == *name),
            _ => true,
        }
    }
}

/// Hosts a module may reach with [`Capability::HttpOutbound`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Hosts {
    /// Any host.
    Any,
    /// Only these hosts.
    Allow(&'static [&'static str]),
}

/// Static description of a module. Build it with [`Manifest::new`] and the const builders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Manifest {
    /// Stable identifier, also the `<module>` segment of global IDs.
    pub id: &'static str,
    /// Module version, reported verbatim to clients.
    pub version: &'static str,
    /// The module contract range this module was built for, e.g. `^1`.
    #[serde(skip)]
    pub contract: &'static str,
    /// Modules that must be migrated and started before this one (ordering only).
    #[serde(skip)]
    pub requires: &'static [&'static str],
    /// Core services this module uses.
    #[serde(skip)]
    pub capabilities: &'static [Capability],
    /// Client protocols this module serves, e.g. `caldav`.
    #[serde(skip)]
    pub protocols: &'static [&'static str],
    /// Whether the module is on for a household that has not chosen.
    #[serde(skip)]
    pub default_enabled: bool,
    /// Keys of `[modules.<id>]` that hold secrets.
    #[serde(skip)]
    pub secret_keys: &'static [&'static str],
    /// Object types whose content this module reads through its content service, e.g.
    /// `["files/file"]` (files design D15). Reading the module's own types needs no
    /// declaration; household admins see the list.
    #[serde(skip)]
    pub content_reads: &'static [&'static str],
    /// The module's name for people, for one without a navigation entry. The entry's own name
    /// goes first.
    #[serde(skip)]
    pub name: Option<&'static str>,
}

impl Manifest {
    /// A manifest with no contract range (which the registry refuses), requirements,
    /// capabilities, protocols or secret keys, on by default for households.
    #[must_use]
    pub const fn new(id: &'static str, version: &'static str) -> Self {
        Self {
            id,
            version,
            contract: "",
            requires: &[],
            capabilities: &[],
            protocols: &[],
            default_enabled: true,
            secret_keys: &[],
            content_reads: &[],
            name: None,
        }
    }

    /// Sets the module contract range, e.g. `^1`.
    #[must_use]
    pub const fn contract(mut self, range: &'static str) -> Self {
        self.contract = range;
        self
    }

    /// Sets the modules this one requires.
    #[must_use]
    pub const fn requires(mut self, ids: &'static [&'static str]) -> Self {
        self.requires = ids;
        self
    }

    /// Sets the capabilities this module uses.
    #[must_use]
    pub const fn capabilities(mut self, capabilities: &'static [Capability]) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// Sets the client protocols this module serves.
    #[must_use]
    pub const fn protocols(mut self, protocols: &'static [&'static str]) -> Self {
        self.protocols = protocols;
        self
    }

    /// Sets whether the module is on for households that have not chosen.
    #[must_use]
    pub const fn default_enabled(mut self, enabled: bool) -> Self {
        self.default_enabled = enabled;
        self
    }

    /// Sets the keys of `[modules.<id>]` that hold secrets.
    #[must_use]
    pub const fn secret_keys(mut self, keys: &'static [&'static str]) -> Self {
        self.secret_keys = keys;
        self
    }

    /// Sets the object types whose content this module reads, e.g. `["files/file"]`.
    #[must_use]
    pub const fn content_reads(mut self, types: &'static [&'static str]) -> Self {
        self.content_reads = types;
        self
    }

    /// Sets the name for people of a module without a navigation entry. Household managers
    /// find the module's switch under it.
    #[must_use]
    pub const fn name(mut self, name: &'static str) -> Self {
        self.name = Some(name);
        self
    }
}

/// A module hook failed. The message is logged and aborts startup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ModuleError(pub String);

/// The contract every module implements. It grows through `OpenSpec` changes and must
/// stay expressible as a WIT interface.
pub trait Module: Send + Sync {
    /// Describes this module.
    fn manifest(&self) -> Manifest;

    /// Adds this module's contributions; called once at startup for enabled modules.
    ///
    /// # Errors
    ///
    /// Any error aborts startup naming the module.
    fn contribute(&self, _contributions: &mut Contributions) -> Result<(), ModuleError> {
        Ok(())
    }

    /// The module's forward-only migrations, applied to schema `m_<id>` in startup order.
    fn migrations(&self) -> &'static [Migration] {
        &[]
    }

    /// Checks the module's `[modules.<id>]` section (without `enabled`, secrets resolved)
    /// before any listener binds. Name the offending key in the error.
    ///
    /// # Errors
    ///
    /// Any error aborts startup naming the module.
    fn validate_config(&self, _section: &serde_json::Value) -> Result<(), ModuleError> {
        Ok(())
    }

    /// Starts the module once the core is migrated; modules start in startup order.
    ///
    /// # Errors
    ///
    /// An error stops the modules started before it, in reverse, and aborts startup.
    fn start(&self, _ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async { Ok(()) })
    }

    /// Receives the module's capability-bound context in a worker process before jobs
    /// from its selected queues are dispatched. This does not start the module lifecycle.
    ///
    /// # Errors
    ///
    /// An error aborts worker startup naming the module.
    fn worker_context_ready(&self, _ctx: ModuleCtx) -> Result<(), ModuleError> {
        Ok(())
    }

    /// Stops the module; modules stop in reverse startup order.
    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    /// Serves one MCP tool call for `action`; the host routes by the tool's owner.
    ///
    /// # Errors
    ///
    /// `not-found` for an action this module does not serve; the tool's own problem
    /// otherwise.
    fn call_tool<'a>(
        &'a self,
        _ctx: &'a dyn crate::mcp::ToolCallCtx,
        _action: &'a str,
        _args: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async { Err(Problem::core(crate::problem::CoreProblem::NotFound)) })
    }

    /// What to call the one object that a call of `action` changes, for the question that
    /// the host asks a person before a destructive tool runs. Only needed when `args` do
    /// not name the object by a global ID with an [`crate::ObjectResolver`].
    ///
    /// Read it as the caller and change nothing. A caller who may not read the object gets
    /// the same answer whether it exists or not, such as the place that they named. The host
    /// shows the text first, in quotes, on one line and shortened, so start with what the
    /// person must not miss, such as which part changes. A global ID in the argument `id`
    /// is taken for the same object and stands beside the text. Global IDs elsewhere in
    /// `args` never replace it.
    ///
    /// The host also asks the module of a shared object, with the action `core_share` or
    /// `core_update_share` and the arguments of that tool, what someone can see or change
    /// after the call: "All 212 events can be seen". The answer opens the question, without
    /// quotes, so put no text in it that a person wrote. `None` asks with IDs and roles only.
    fn call_target<'a>(
        &'a self,
        _ctx: &'a dyn crate::mcp::ToolCallCtx,
        _action: &'a str,
        _args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// Whether this call of `action` needs the person's approval whatever they allowed the app
    /// to do without asking. Return [`Always`](crate::mcp::CallConfirmation::Always) when the
    /// call reaches other people in a way that the person must know of first.
    ///
    /// The host asks only about tools with
    /// [`may_always_confirm`](crate::mcp::ToolSpecBuilder::may_always_confirm). Read as the
    /// caller and change nothing. A module that cannot tell answers `Always`, also for an object
    /// that is unknown or that the caller may not read, so that the answer says nothing about it.
    fn call_confirmation<'a>(
        &'a self,
        _ctx: &'a dyn crate::mcp::ToolCallCtx,
        _action: &'a str,
        _args: &'a serde_json::Value,
    ) -> BoxFuture<'a, crate::mcp::CallConfirmation> {
        Box::pin(async { crate::mcp::CallConfirmation::AsTool })
    }

    /// Reads one MCP resource this module owns.
    ///
    /// # Errors
    ///
    /// `not-found` for a resource this module does not own.
    fn read_resource<'a>(
        &'a self,
        _ctx: &'a dyn crate::mcp::ToolCallCtx,
        _id: GlobalId,
    ) -> BoxFuture<'a, Result<crate::mcp::ResourceContents, Problem>> {
        Box::pin(async { Err(Problem::core(crate::problem::CoreProblem::NotFound)) })
    }

    /// Renders one MCP prompt this module contributes.
    ///
    /// # Errors
    ///
    /// `not-found` for a prompt this module does not contribute.
    fn get_prompt<'a>(
        &'a self,
        _ctx: &'a dyn crate::mcp::ToolCallCtx,
        _action: &'a str,
        _args: std::collections::BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<Vec<crate::mcp::PromptMessage>, Problem>> {
        Box::pin(async { Err(Problem::core(crate::problem::CoreProblem::NotFound)) })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::mcp::ToolCallCtx;
    use crate::principal::{Jti, PrincipalKind, Scopes};
    use crate::scope::TxScope;
    use crate::{HouseholdId, Principal};

    struct Empty;

    impl Module for Empty {
        fn manifest(&self) -> Manifest {
            Manifest::new("empty", "0.1.0").contract("^1")
        }
    }

    struct Ctx {
        principal: Principal,
        scope: TxScope,
        cancelled: AtomicBool,
    }

    impl ToolCallCtx for Ctx {
        fn principal(&self) -> &Principal {
            &self.principal
        }

        fn scope(&self) -> &TxScope {
            &self.scope
        }

        fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}

        fn is_cancelled(&self) -> bool {
            self.cancelled.load(Ordering::SeqCst)
        }
    }

    fn context() -> Ctx {
        let household = HouseholdId::new();
        let principal = Principal::mint(PrincipalKind::User, Jti::new("t"), Scopes::default())
            .with_household_id(household);
        Ctx {
            principal,
            scope: TxScope::for_job(household, "test"),
            cancelled: AtomicBool::new(false),
        }
    }

    #[tokio::test]
    async fn a_module_without_an_answer_asks_as_its_tool_does() {
        let answer = Empty
            .call_confirmation(&context(), "anything", &serde_json::json!({}))
            .await;
        assert_eq!(answer, crate::mcp::CallConfirmation::AsTool);
    }

    #[tokio::test]
    async fn module_without_contributions_reports_not_found_for_any_tool() {
        let module = Empty;
        let ctx = context();
        let owner = GlobalId::from_parts("empty", "thing", uuid::Uuid::now_v7()).unwrap();

        for problem in [
            module
                .call_tool(&ctx, "anything", serde_json::json!({}))
                .await
                .unwrap_err(),
            module.read_resource(&ctx, owner).await.unwrap_err(),
            module
                .get_prompt(&ctx, "anything", BTreeMap::new())
                .await
                .unwrap_err(),
        ] {
            assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
        }
    }
}
