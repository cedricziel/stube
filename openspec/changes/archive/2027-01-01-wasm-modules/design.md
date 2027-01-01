# A WebAssembly host behind the module contract

## Context

`stube_sdk::Module` was written to stay expressible as WIT, and core-foundation D18 records the mapping. `server::prepare` takes a `Vec<Box<dyn Module>>`, and Records binds each store to the module ID in the manifest. A host that implements `Module` for a component therefore needs no second registry, gateway or storage path.

A native module is trusted code. A component is not: its author may be careless or hostile. The operator who puts it in the folder decides that it may run, and that decision must not also give it access beyond the calling member.

A throwaway prototype on 2026-12-31 tested the two assumptions that could have sunk this design, with Wasmtime 52.0.1, wit-bindgen 0.64.1 and the WIT files of contract 1.59, corrected as in D2. Records was a stub, so the prototype says nothing about access checks.

- A 25 KiB component built for contract 1.58 ran on a host built for 1.59 without a rebuild. It compiled in 50 ms.
- A call with two host functions took 3 ms, 2 ms of which was a simulated wait. A call that only returned an error took 0.1 ms.
- A trap and a 32 MiB memory limit each ended their own call. An endless loop ended at its 500 ms deadline. The next call succeeded.

## Goals / Non-Goals

Goals: one component from a local folder, Records, REST and MCP actions, limits, and a contract that an author outside this repository can build against.

Non-goals: the installer, screens, background work and the other capabilities. The proposal lists them.

## Decisions

### D1. One core crate

`stube-wasm` has kind `core` and depends on `stube-sdk` and Wasmtime. It turns each package into a `Box<dyn Module>`. The server and `stube worker` add the result to the compiled-in modules before `prepare`. Wasmtime comes without its default features: the component model, async and Cranelift are needed, WASI is not.

`stube openapi` reads no configuration, so it keeps describing only the compiled-in modules, and the generated clients do not change.

### D2. The contract is the existing WIT package

Add `types.wit` with the shared `problem` record, rename the imported type in `mcp.wit`, and put the header comment of each file below its `package` line, because only one file may document the package. Then add `wasm-module.wit`:

```wit
interface guest {
  use mcp-types.{tool-spec};
  tools: func() -> list<tool-spec>;
}

world wasm-module {
  import records;
  export guest;
  export mcp-handler;
}
```

A test resolves every file as one package. The version stays `MODULE_CONTRACT_VERSION`, so an author sees one number. Wasmtime links an import to a host version that is semver-compatible, which lets an older component run on a newer minor version.

This rule has a cost. After release, a WIT interface in the world cannot change the type of an existing function, even where the Rust side adds a defaulted method. A field added to a record in the world counts as such a change: contract 1.63 added two to `tool-spec`, and a component built for 1.62 stopped working. No server could load a component then, so 1.63 is the first supported version. A test keeps its component and loads it on every later one.

### D3. A package is a folder with two files

`<folder>/<id>/module.toml` holds `id`, `name`, `version` and `contract`. The name goes into a new optional field of `Manifest`. **Admin → Apps** leaves out a module that is off and has no name, so without it a household manager would find no switch. `<folder>/<id>/module.wasm` holds the component. The folder comes from `[wasm_modules] folder`; unset is the default. The manifest never turns the module on by default. Capabilities are `records` and `mcp`, fixed by the host.

The server logs the SHA-256 of each component it loads, so an operator can compare it with a release. Verifying signatures belongs to the installer.

A package that cannot load is logged and left out. The server reads only regular files and never more than their limit, so a device or a pipe in a package cannot stop it. The server tries each package beside the built-in modules before it starts, with the checks that would otherwise stop it. A configuration section for a package that was left out is accepted. The registry stops the server for a faulty native module, because a build should not ship one. A faulty third-party file must not keep a household from its photos.

### D4. Each call gets a fresh instance

The component is compiled once at startup. Each call instantiates it, runs one export and drops the store. No memory survives from one member's call to the next, so a component cannot carry data between households except through Records, which checks grants.

`tools` runs once at startup, without a member and with every Records function refused.

### D5. The host names the actor

The Records functions take no actor, household or module. The host binds them from `ToolCallCtx`, and `RecordStore` checks grants as it does for Tables. One call can hold 1,000 handles and run one export. Two exports can run in the whole server, because each keeps a database connection. A component can pass any collection ID and gets not-found for one that the member cannot read or that belongs to another module.

### D6. The host enforces what an action declares

A tool description is a claim from untrusted code, and an assistant acts on it. So the host refuses record changes from an action declared `read-only`, and refuses deletions and grant removals from one not declared `destructive`. Clearing cells and lowering an editor to a reader are changes, not removals; the author guide says so. The confirmation that MCP asks for destructive tools then covers every deletion. `output-trust` is always `user-controlled`. The host refuses a package whose action asks for extra scopes. It does not call `call-confirmation` yet, so an action with `may-always-confirm` always asks, and `call-target` is not shown. The consent page shows `title-in`, and `may-always-confirm-in` has no effect. The server evaluates the schemas of a component itself, outside its limits. So a schema may have 16 KiB, lists of 100 entries, and only keywords that look at each value once: no references, combinations or patterns. An escaped `$ref` could otherwise double the work at each level. An invalid input names only the first violation, because a list of all can be thousands of times larger than the input. A result that does not match its schema is a 500 on both transports. A component can answer with the 4xx problem types of the core, as long as it has changed nothing before. After a change the answer is a 500, because MCP takes a 4xx as "nothing happened" and lets the confirmation of the member be used again. Any other answer becomes 500, and its text is logged.

### D7. REST comes from the same declaration

Each tool also gets `POST /api/<module>/v1/actions/<action>` with the tool's input and output schemas. Read-only actions need the read scope, others the write scope. Both adapters call `Module::call_tool`, so they cannot differ. This replaces the `wasi:http` export of D18 for now: a component that parses HTTP itself would need a second authorization path.

All actions use POST, also the reads, because their input is a JSON document. A later change can add `wasi:http` for modules that need their own paths.

### D8. Limits

| Limit | Value |
| --- | --- |
| Component file | 16 MiB |
| Memory of one instance | 64 MiB |
| Time of one call, waiting included | 10 s |
| Calls at once per module | 4 |
| Input and output | 1 MiB each |
| Parts of one component | 16 core instances, 2 memories, 16 tables with 20,000 entries together, 1 MiB of bookkeeping |

These are constants. A setting can follow when a module needs one. The parts are counted when the component is loaded, because their bookkeeping is memory of the server outside the 64 MiB. Wasmtime's pooling allocator does this. Each memory reserves 64 MiB of addresses instead of 4 GiB, which costs bounds checks and lets small ARM computers run modules. Epoch interruption makes a busy component yield to the async runtime, so a loop does not hold a worker thread. It yields through `tokio::task::yield_now`: with the yield of Wasmtime, a loop kept the timers and connections of its thread waiting for about half a second. The 64 MiB leave out what the server itself holds for a call. That is mostly one page of a query, at most 100 rows of 256 KiB, so 26 MiB for each running call. Text from a trap goes to the server log, never to the caller.

### D9. Retries

A stored response must not outlive the access it was made with. If the gateway replayed it by itself, a member whose grant was removed could repeat an old request for 24 hours and still read the record.

- Read-only actions store nothing. A repeated request runs again, against current grants.
- Other actions use `ReplayAuthorized` on REST and `transactional_replay` on MCP. The host, not the component, wraps their result as `{"result": …, "collections": [{"id": …, "role": …}]}`. The list names every collection the call created, opened or listed, with the highest role the caller had during it: the result may hold data of each.
- On a replay the host opens each collection again as the caller. If one is gone, or the role is now lower, the answer is the problem for an unknown ID, without the stored response. The component does not run.
- A refusal is never stored. A component could put data into it, and it has no list of collections. The host passes on the problem type only and logs the rest.

The host stores the response in its own transaction after the component returns. A crash between the component's changes and that transaction can repeat a change. So can a repeat after a call that changed something and then failed or ran out of time. Tables avoids this by storing the response together with its one change. A component can make several changes in one call, each in its own transaction, so that path does not fit yet. The author guide says so.

## Data

The change adds no schema, table, migration or CloudEvent. Records stores the data in the module's namespace and emits its existing events. When the package is removed, its records and grants stay. Records exports them as `schema.json` and `rows.jsonl`, but only through a module that offers the export. Until a household can export the records of a removed module without it, the guide tells the operator to keep the package. The installer change must close this gap before it offers removal.

## Risks / Trade-offs

- **An escape from the sandbox** would run as the server. Wasmtime is the mitigation, and its advisories are covered by `cargo deny`. The feature is off until an operator names a folder.
- **Compiling has no time limit.** It happens at startup, before the server listens, and a large component delays the start. The operator chose the file and can remove it.
- **Tool descriptions can mislead an assistant.** D6 bounds what a call can do. It does not judge the text. The operator must trust the author.
- **Larger image and longer builds.** Cranelift adds code to every server. The compressed image grew by about 5 MB (1.5%) and a release compile by 2 to 5.5 minutes; `tasks.md` has the numbers. That is in proportion, so the host stays in the server. If it grows out of proportion, it becomes a separate process, as `stube-ml` is.
- **The contract moves quickly.** It went through about twenty minor versions in the last days of 2026. D2's test keeps published components working.

## Migration and rollback

Nothing to migrate. To roll back, unset the folder and restart. Records stay in place.

## Open Questions

None that block group 1.
