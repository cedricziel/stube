//! The MCP dispatcher (mcp-host design D3): a tool call reaches the module that
//! contributed the tool, by the owner in the tool's name.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use stube_mcp::pipeline::Dispatch;
use stube_sdk::mcp::{CallConfirmation, ToolCallCtx};
use stube_sdk::{BoxFuture, CoreProblem, Module, Problem};

/// The modules a tool call may reach, by id.
pub(crate) struct McpDispatch {
    source: stube_db::ModuleTxSource,
    authz: Arc<dyn stube_sdk::authz::Authz>,
    modules: BTreeMap<&'static str, Arc<dyn Module>>,
}

impl std::fmt::Debug for McpDispatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpDispatch")
            .field("modules", &self.modules.keys())
            .finish_non_exhaustive()
    }
}

impl McpDispatch {
    /// A dispatcher over `modules`.
    #[must_use]
    pub(crate) fn new(
        modules: impl IntoIterator<Item = (&'static str, Arc<dyn Module>)>,
        services: &crate::ctx::SharedServices,
    ) -> Self {
        Self {
            source: stube_db::ModuleTxSource::core(services.db.clone()),
            authz: Arc::clone(&services.authz),
            modules: modules.into_iter().collect(),
        }
    }
}

impl Dispatch for McpDispatch {
    fn read_resource<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        id: stube_sdk::GlobalId,
    ) -> BoxFuture<'a, Result<stube_sdk::mcp::ResourceContents, Problem>> {
        use stube_sdk::scope::TxSource as _;
        Box::pin(async move {
            let missing = || Problem::core(CoreProblem::NotFound);
            let module = self.modules.get(id.module()).ok_or_else(missing)?;
            let mut tx = self.source.begin(ctx.scope()).await?;
            let allowed = self
                .authz
                .check(&mut tx, ctx.principal(), "view", &(&id).into())
                .await?;
            tx.rollback().await?;
            if !allowed {
                return Err(missing());
            }
            module.read_resource(ctx, id).await
        })
    }

    fn target<'a>(
        &'a self,
        owner: &'a str,
        action: &'a str,
        ctx: &'a dyn ToolCallCtx,
        args: &'a Value,
    ) -> BoxFuture<'a, Option<String>> {
        match self.modules.get(owner) {
            Some(module) => module.call_target(ctx, action, args),
            None => Box::pin(async { None }),
        }
    }

    fn confirmation<'a>(
        &'a self,
        owner: &'a str,
        action: &'a str,
        ctx: &'a dyn ToolCallCtx,
        args: &'a Value,
    ) -> BoxFuture<'a, CallConfirmation> {
        match self.modules.get(owner) {
            Some(module) => module.call_confirmation(ctx, action, args),
            None => Box::pin(async { CallConfirmation::Always }),
        }
    }

    fn call<'a>(
        &'a self,
        owner: &'a str,
        action: &'a str,
        ctx: &'a dyn ToolCallCtx,
        args: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        match self.modules.get(owner) {
            Some(module) => module.call_tool(ctx, action, args),
            None => Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) }),
        }
    }
}
