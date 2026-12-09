## Why

Worker processes can claim queues contributed by modules, but the worker starts no modules and builds no module contexts. A module job handler that needs the module's authorized services therefore cannot run when its queue is assigned to a worker.

## What Changes

- Build the normal capability-bound `ModuleCtx` for modules whose job kinds run on the selected worker queues.
- Notify those modules that job contexts are ready without calling their full `Module::start` lifecycle or starting public services.
- Keep `stube worker` limited to its selected queues and admin listener; preserve the job scope and the existing module authorization bindings.

This adds no REST endpoints, MCP tools or database schema.

## Capabilities

### New Capabilities
- `jobs/worker-module-context`: capability-bound module contexts for job handlers running in separate workers.

### Modified Capabilities

None. The new capability supplements the existing queue and worker contract.

## Impact

Core startup and `stube-sdk`'s `Module` contract change. Modules that retain `ModuleCtx` for their jobs can opt into the worker callback; Files will do so in its existing copy change. The additive module-contract and WIT versions increase by one minor release. No network API, persistence or user-data format changes.

This is a core capability because module-contributed jobs in Files, Photos, Music and future modules need the same job execution model. No external runtime standard defines the host-to-module startup callback, so it remains an internal SDK/WIT contract.

Non-goals: invoking full module startup in workers, starting the event router, sequencer, public HTTP or MCP server in workers, and changing job authorization or queue placement.
