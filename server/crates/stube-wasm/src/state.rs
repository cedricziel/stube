//! What the host keeps for one call, and the functions that the component can call.

use wasmtime::component::{HasData, Resource, ResourceTable};

use crate::bindings::stube::core::{call_context, mcp_types, records, types};
use crate::limits::Budget;

type Answer<T> = wasmtime::Result<Result<T, records::Problem>>;

/// The handle of the running call.
#[derive(Debug)]
#[expect(unreachable_pub, reason = "the generated bindings re-export it")]
pub struct Call;

/// An opened collection. Uninhabited until Records is bound (task 3.1).
#[derive(Debug)]
#[expect(unreachable_pub, reason = "the generated bindings re-export it")]
pub enum Collection {}

/// A running export. Uninhabited until Records is bound (task 3.1).
#[derive(Debug)]
#[expect(unreachable_pub, reason = "the generated bindings re-export it")]
pub enum Snapshot {}

/// One call. It is dropped with the instance, so no member's data reaches the next call.
#[derive(Debug)]
pub(crate) struct State {
    table: ResourceTable,
    budget: Budget,
}

/// Lends [`State`] to the generated functions.
#[derive(Debug)]
pub(crate) struct Access;

impl HasData for Access {
    type Data<'a> = &'a mut State;
}

impl State {
    pub(crate) fn new(memory: usize) -> Self {
        Self {
            table: ResourceTable::new(),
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

/// Records is not bound yet, so every way to a collection answers this.
fn unavailable() -> records::Problem {
    records::Problem {
        status: 503,
        type_uri: "urn:stube:problem:service-unavailable".to_owned(),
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

impl records::Host for State {
    fn create(&mut self, _title: String) -> Answer<Resource<Collection>> {
        Ok(Err(unavailable()))
    }

    fn open(&mut self, _id: String) -> Answer<Resource<Collection>> {
        Ok(Err(unavailable()))
    }

    fn discover(&mut self) -> Answer<Vec<records::Metadata>> {
        Ok(Err(unavailable()))
    }
}

impl records::HostSnapshot for State {
    fn schema(&mut self, snapshot: Resource<Snapshot>) -> wasmtime::Result<Vec<u8>> {
        match *self.table.get(&snapshot)? {}
    }

    fn next(&mut self, snapshot: Resource<Snapshot>) -> Answer<Option<Vec<u8>>> {
        match *self.table.get(&snapshot)? {}
    }

    fn drop(&mut self, snapshot: Resource<Snapshot>) -> wasmtime::Result<()> {
        match self.table.delete(snapshot)? {}
    }
}

impl records::HostCollection for State {
    fn export(&mut self, id: Resource<Collection>) -> Answer<Resource<Snapshot>> {
        match *self.table.get(&id)? {}
    }

    fn query(
        &mut self,
        id: Resource<Collection>,
        _options: records::QueryOptions,
    ) -> Answer<records::Page> {
        match *self.table.get(&id)? {}
    }

    fn insert(
        &mut self,
        id: Resource<Collection>,
        _cells: Vec<(String, records::CellValue)>,
    ) -> Answer<records::Row> {
        match *self.table.get(&id)? {}
    }

    fn get(&mut self, id: Resource<Collection>, _row: String) -> Answer<records::Row> {
        match *self.table.get(&id)? {}
    }

    fn patch(
        &mut self,
        id: Resource<Collection>,
        _row: String,
        _revision: i64,
        _cells: Vec<(String, Option<records::CellValue>)>,
    ) -> Answer<records::Row> {
        match *self.table.get(&id)? {}
    }

    fn delete(
        &mut self,
        id: Resource<Collection>,
        _row: String,
        _revision: i64,
    ) -> Answer<records::Deleted> {
        match *self.table.get(&id)? {}
    }

    fn alter(
        &mut self,
        id: Resource<Collection>,
        _revision: i64,
        _change: records::SchemaChange,
    ) -> Answer<records::Metadata> {
        match *self.table.get(&id)? {}
    }

    fn grants(&mut self, id: Resource<Collection>) -> Answer<Vec<records::Grant>> {
        match *self.table.get(&id)? {}
    }

    fn set_grant(
        &mut self,
        id: Resource<Collection>,
        _revision: i64,
        _account: String,
        _access: Option<records::Role>,
    ) -> Answer<records::Metadata> {
        match *self.table.get(&id)? {}
    }

    fn describe(&mut self, id: Resource<Collection>) -> Answer<records::Metadata> {
        match *self.table.get(&id)? {}
    }

    fn drop(&mut self, id: Resource<Collection>) -> wasmtime::Result<()> {
        match self.table.delete(id)? {}
    }
}
