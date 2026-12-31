//! What the host keeps for one call, and the functions that the component can call.

use std::sync::Arc;

use tokio::sync::Semaphore;
use wasmtime::component::{HasData, Resource, ResourceTable};

use crate::bindings::stube::core::{call_context, mcp_types, types};
use crate::limits::Budget;
use crate::records::{Caller, Seen};

/// Handles that one call may hold at once. They take memory of the server, not of the component.
const HANDLES: usize = 1000;

/// The handle of the running call.
#[derive(Debug)]
#[expect(unreachable_pub, reason = "the generated bindings re-export it")]
pub struct Call;

/// One call. It is dropped with the instance, so no member's data reaches the next call.
#[derive(Debug)]
pub(crate) struct State {
    pub(crate) table: ResourceTable,
    /// `None` while the host asks for the tools, at startup.
    pub(crate) caller: Option<Caller>,
    pub(crate) seen: Seen,
    /// Whether Records may have saved a change for this call.
    pub(crate) changed: bool,
    pub(crate) exporting: bool,
    /// The turns for exports, of the whole server.
    pub(crate) exports: Arc<Semaphore>,
    budget: Budget,
}

/// Lends [`State`] to the generated functions.
#[derive(Debug)]
pub(crate) struct Access;

impl HasData for Access {
    type Data<'a> = &'a mut State;
}

impl State {
    pub(crate) fn new(caller: Option<Caller>, exports: Arc<Semaphore>, memory: usize) -> Self {
        let mut table = ResourceTable::new();
        table.set_max_capacity(HANDLES);
        Self {
            table,
            caller,
            seen: Seen::default(),
            changed: false,
            exporting: false,
            exports,
            budget: Budget::new(memory),
        }
    }

    pub(crate) fn budget(&mut self) -> &mut dyn wasmtime::ResourceLimiter {
        &mut self.budget
    }

    pub(crate) fn begin(&mut self) -> wasmtime::Result<Resource<Call>> {
        Ok(self.table.push(Call)?)
    }
}

impl types::Host for State {}
impl mcp_types::Host for State {}
impl call_context::Host for State {}

impl call_context::HostCallCtx for State {
    /// The host replays changes itself (design D9), so a component never sees one.
    fn replayed_result(&mut self, _call: Resource<Call>) -> wasmtime::Result<Option<String>> {
        Ok(None)
    }

    fn complete_replay(
        &mut self,
        _call: Resource<Call>,
        _value: String,
    ) -> wasmtime::Result<Result<(), types::Problem>> {
        Ok(Ok(()))
    }

    fn progress(
        &mut self,
        _call: Resource<Call>,
        _done: f64,
        _total: Option<f64>,
        _message: Option<String>,
    ) -> wasmtime::Result<()> {
        Ok(())
    }

    fn is_cancelled(&mut self, _call: Resource<Call>) -> wasmtime::Result<bool> {
        Ok(false)
    }

    fn drop(&mut self, call: Resource<Call>) -> wasmtime::Result<()> {
        self.table.delete(call)?;
        Ok(())
    }
}
