//! The module context the module's job handlers work in.
//!
//! The host's job loops hand a handler only a `JobCtx`, never a `ModuleCtx`, so the
//! module remembers the context from normal startup or the worker-ready hook. Handlers
//! that need their own host's context hold a [`Slot`]; the process-wide context below is
//! the first host's, which is right only for a process that runs one host.

use std::sync::{Arc, OnceLock};

use stube_sdk::ModuleCtx;

/// One host's context, filled when that host starts the module. Handlers that hold it
/// never see another host's context, unlike the process-wide one below.
pub(crate) type Slot = Arc<OnceLock<ModuleCtx>>;

/// The context, filled once during module or worker startup.
static CONTEXT: OnceLock<ModuleCtx> = OnceLock::new();

/// Remembers `ctx` for the job handlers this module contributes.
pub(crate) fn remember_context(ctx: &ModuleCtx) {
    let _ = CONTEXT.set(ctx.clone());
}

/// The remembered context, `None` before the module started.
pub(crate) fn module_context() -> Option<&'static ModuleCtx> {
    CONTEXT.get()
}
