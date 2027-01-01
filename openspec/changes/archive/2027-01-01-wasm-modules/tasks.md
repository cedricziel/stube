# Tasks

One group per PR, in order. Write each named failing test first. Group 1 took module contract 1.62. Contract 1.63 then added two fields to `tool-spec`, before any server could load a component, so 1.63 is the first version that a component can be built for.

## 1. Publish a contract that authors can build against

Unblocks the author, who cannot generate bindings from the files today.

- [x] 1.1 Fail `every_wit_document_resolves_as_one_package` before adding `types.wit` and correcting `mcp.wit`.
- [x] 1.2 Fail `wasm_module_world_offers_records_and_nothing_else` before adding `wasm-module.wit`. Update the `stube-core-extension` skill: a new WIT file must join the package test, and a published function keeps its type.

## 2. Contain an untrusted component

Removes the risk that one module takes the server down with it.

- [x] 2.1 Fail `endless_loop_ends_at_the_deadline_while_others_run`, `memory_limit_ends_only_the_call` and `trap_hides_its_text_and_next_call_works` before adding `stube-wasm` with the limits of D8.
- [x] 2.2 Fail `component_with_a_wasi_import_is_refused` and `component_from_the_first_contract_still_loads` before adding the loader. Commit the component of contract 1.63 with its source beside it: every later version loads that same file. Extend `deny.toml` for the licence of the Wasmtime crates only.

## 3. Keep data as the calling member

- [x] 3.1 Fail `component_acts_as_the_caller`, `ungranted_and_foreign_collections_are_not_found` and `another_modules_collection_is_not_found` before binding Records.
- [x] 3.2 Fail `read_only_action_cannot_write` and `undeclared_deletion_is_refused` before enforcing D6.

## 4. Call an installed module over REST and MCP

Ends with a member adding an item through REST and finding it through MCP.

- [x] 4.1 Fail `action_parity_over_rest_and_mcp`, `missing_scope_hides_the_tool_and_forbids_the_route`, `module_that_is_off_is_unreachable`, `invalid_input_never_reaches_the_component`, `retried_change_runs_once` and `replay_after_revocation_reveals_nothing` on both transports before adding the `Module` adapter and its routes.
- [x] 4.2 Fail `folder_unset_changes_nothing`, `faulty_package_is_left_out_and_the_rest_starts` and `removed_package_keeps_its_records` before reading `[wasm_modules]` in the server and the worker. This first links `stube-wasm` into the server: record binary size and build time before and after.

## 5. Build one yourself

Ends with the outcome in the proposal.

- [x] 5.1 Add `examples/modules/inventory` as its own Cargo workspace without a path to any Stube crate. Fail a CI step that builds it, loads it into an unmodified server and repeats the inventory scenario.
- [x] 5.2 Write the author and operator guide: build, install, turn on, limits, retries, and what is not offered yet. Move the first step of `docs/apps.md` from plan to fact.
- [x] 5.3 Run the focused checks and `verify`, and record the evidence, including another household and a failing component.

### Evidence

`verify` passes on the merged change with contract 1.64: it starts a server with a working and a broken package, serves the first and leaves out the second. These tests pass for the cases that 5.3 names:

| Case | Test |
| --- | --- |
| Another household, and no grant | `ungranted_and_foreign_collections_are_not_found` |
| A component that loops, uses too much memory or crashes | `endless_loop_ends_at_the_deadline_while_others_run`, `memory_limit_ends_only_the_call`, `trap_hides_its_text_and_next_call_works` |
| A package that cannot be used | `faulty_package_is_left_out_and_the_rest_starts` |
| A removal, declined and then accepted over MCP | `removal_waits_for_the_members_yes` |
| The example module from build to use | `item_added_over_rest_is_found_over_mcp`, which CI builds with `wasm-tools` |

### Size and build time

Measured on the published images of `53d1a32d4`, the last one before the host, and `ada2a867f`, the first one with it. The second also holds other work that was merged in between, mostly for Workflows and Photos, so the difference is not the host alone.

| | Before | After | Difference |
| --- | --- | --- | --- |
| Server binary, amd64 | 131.1 MB | 145.0 MB | 13.8 MB (11%) |
| Server binary, arm64 | 116.9 MB | 127.1 MB | 10.2 MB (9%) |
| Compressed image, amd64 | 337.9 MB | 342.9 MB | 5.0 MB (1.5%) |
| Compressed image, arm64 | 330.6 MB | 334.8 MB | 4.2 MB (1.3%) |
| Release compile, amd64 | 10 to 13 min | 15 min | 2 to 5.5 min |
| Release compile, arm64 | 9.5 min | 12 min | 2.5 min |

Shared runners vary: amd64 took between 10 and 13 minutes without the host.
