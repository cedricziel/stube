//! What one component may use.

use std::time::Duration;

use wasmtime::{Config, PoolingAllocationConfig, ResourceLimiter};

/// Elements of all tables of one instance, as many as the pool gives one table. A table only
/// holds references to functions.
const TABLE_ELEMENTS: usize = 20_000;

/// What a component may be made of. A usual one has three core instances, one memory and two
/// tables. Without these, a small file could ask for thousands of each, and their bookkeeping
/// is memory of the server that [`Budget`] does not see.
const CORE_INSTANCES: u32 = 16;
const MEMORIES: u32 = 2;
const TABLES: u32 = 16;
/// Bytes of that bookkeeping, for all core instances of a component together.
const BOOKKEEPING: usize = 1 << 20;

/// Calls that run at once in the whole server. More fail; 64 modules can use all of theirs.
const CALLS: u32 = 256;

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
    /// Exports at once in the whole server. Each keeps one of its database connections.
    pub exports: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            component: 16 << 20,
            memory: 64 << 20,
            message: 1 << 20,
            time: Duration::from_secs(10),
            calls: 4,
            exports: 2,
        }
    }
}

impl Limits {
    /// Makes the engine refuse a component that is made of too much, when it is loaded.
    pub(crate) fn bound(&self, config: &mut Config) {
        let mut pool = PoolingAllocationConfig::new();
        pool.max_core_instances_per_component(CORE_INSTANCES)
            .max_memories_per_component(MEMORIES)
            .max_tables_per_component(TABLES)
            .max_core_instance_size(BOOKKEEPING)
            .max_component_instance_size(BOOKKEEPING)
            .max_memory_size(self.memory)
            .total_component_instances(CALLS)
            .total_stacks(CALLS)
            .total_core_instances(CALLS * CORE_INSTANCES)
            .total_memories(CALLS * MEMORIES)
            .total_tables(CALLS * TABLES);
        config.allocation_strategy(pool);
        // The default reserves 4 GiB of addresses for each memory. Some small computers have
        // only 512 GiB in all.
        config.memory_reservation(self.memory as u64);
        config.memory_guard_size(1 << 16);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memories_share_one_budget() {
        let mut budget = Budget::new(100);
        assert!(budget.memory_growing(0, 60, None).unwrap());
        assert!(!budget.memory_growing(0, 60, None).unwrap(), "a second one");
        assert!(budget.memory_growing(60, 100, None).unwrap());
        assert!(!budget.memory_growing(100, 101, None).unwrap());
    }
}
