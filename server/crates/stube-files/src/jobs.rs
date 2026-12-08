//! The module context the module's job handlers work in.
//!
//! The host's job loops hand a handler only a `JobCtx`, never a `ModuleCtx`, so the
//! module remembers the context [`crate::Files::start`] receives. A process runs one host,
//! so the first context is the one every handler uses.

use std::sync::OnceLock;

use stube_sdk::ModuleCtx;

/// The context, filled once by `Files::start`.
static CONTEXT: OnceLock<ModuleCtx> = OnceLock::new();

/// Remembers `ctx` for the job handlers this module contributes.
pub(crate) fn remember_context(ctx: &ModuleCtx) {
    let _ = CONTEXT.set(ctx.clone());
}

/// The remembered context, `None` before the module started.
pub(crate) fn module_context() -> Option<&'static ModuleCtx> {
    CONTEXT.get()
}
