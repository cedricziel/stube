//! The module context the module's job handlers work in.
//!
//! The host's job loops hand a handler only a `JobCtx`, never a `ModuleCtx`, so the
//! module remembers the context from normal startup or the worker-ready hook. A process
//! runs one host, so the one context it installs is the one every handler uses; a test
//! process that starts hosts in turn gets the newest. The copy and scan jobs keep their own
//! first-install contexts.

use std::sync::{Mutex, PoisonError};

use stube_sdk::ModuleCtx;

/// The context of the latest installed host.
static CONTEXT: Mutex<Option<&'static ModuleCtx>> = Mutex::new(None);

/// Remembers `ctx` for the job handlers this module contributes. The context lives for the
/// rest of the process: a host installs one, so the leak is bounded.
pub(crate) fn remember_context(ctx: &ModuleCtx) {
    let installed: &'static ModuleCtx = Box::leak(Box::new(ctx.clone()));
    *CONTEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(installed);
}

/// The remembered context, `None` before the module started.
pub(crate) fn module_context() -> Option<&'static ModuleCtx> {
    *CONTEXT.lock().unwrap_or_else(PoisonError::into_inner)
}
