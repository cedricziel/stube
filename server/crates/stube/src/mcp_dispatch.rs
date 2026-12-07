//! The MCP dispatcher (mcp-host design D3): a tool call reaches the module that
//! contributed the tool, by the owner in the tool's name.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use stube_mcp::pipeline::Dispatch;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::{BoxFuture, CoreProblem, Module, Problem};

/// The modules a tool call may reach, by id.
pub(crate) struct McpDispatch {
    modules: BTreeMap<&'static str, Arc<dyn Module>>,
}

impl std::fmt::Debug for McpDispatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpDispatch")
            .field("modules", &self.modules.keys())
            .finish()
    }
}

impl McpDispatch {
    /// A dispatcher over `modules`.
    #[must_use]
    pub(crate) fn new(modules: impl IntoIterator<Item = (&'static str, Arc<dyn Module>)>) -> Self {
        Self {
            modules: modules.into_iter().collect(),
        }
    }
}

impl Dispatch for McpDispatch {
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
