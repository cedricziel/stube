//! What one component may use.

use std::time::Duration;

use wasmtime::ResourceLimiter;

/// Elements of all tables of one instance. A table only holds references to functions.
const TABLE_ELEMENTS: usize = 100_000;

/// The limits of every component (design D8). They are not settings; tests use smaller ones.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Bytes of the component file.
    pub component: usize,
    /// Bytes of all memories of one instance together.
    pub memory: usize,
    /// Bytes that one message between the component and the host may take.
    pub message: usize,
    /// Time for one call, waiting for its turn included.
    pub time: Duration,
    /// Calls of one module at once.
    pub calls: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            component: 16 << 20,
            memory: 64 << 20,
            message: 1 << 20,
            time: Duration::from_secs(10),
            calls: 4,
        }
    }
}

/// Counts what one instance holds. The limits of Wasmtime apply to each memory by itself, and
/// a component can have many.
#[derive(Debug)]
pub(crate) struct Budget {
    memory: usize,
    table: usize,
}

impl Budget {
    pub(crate) const fn new(memory: usize) -> Self {
        Self {
            memory,
            table: TABLE_ELEMENTS,
        }
    }
}

fn take(left: &mut usize, current: usize, desired: usize) -> bool {
    let Some(rest) = left.checked_sub(desired.saturating_sub(current)) else {
        return false;
    };
    *left = rest;
    true
}

impl ResourceLimiter for Budget {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(take(&mut self.memory, current, desired))
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(take(&mut self.table, current, desired))
    }
}
