# Run a module that Stube did not ship

## Why

Someone who wants Stube to track their seed collection or loaned tools has to fork the server, add a crate and rebuild the image for every update. They should be able to build that module in their own repository and run it on the Stube image they already have.

The contract is not ready for this. The WIT files were only ever parsed one at a time. Together they do not resolve: `mcp.wit` uses one name for a type and a function, and it uses a `types` interface that no file defines.

## What Changes

- Make the published WIT files resolve as one package, with a `wasm-module` world that an author can build against.
- Run a WebAssembly component from a folder that the server's operator names. The folder is unset by default, and then nothing changes.
- Let the component keep data in Records and answer calls. Each call acts as the signed-in member, in their household, with their grants.
- Offer every action of the component through REST and MCP from one declaration, with one authorization check.
- Limit memory, time and concurrent calls. Give the component no network, files, environment, SQL or secrets.
- Leave the module off until a household manager turns it on, as for other optional modules.

**Smallest usable outcome.** A developer builds an inventory module outside this repository, puts it in the folder and restarts Stube. A household manager turns it on. One member adds a drill through REST, and the same member finds it through MCP.

**Proof.** The example builds without any crate from this repository and runs on an unmodified server. Another household cannot see the drill. A module that loops, traps or fills its memory ends its own call, and other requests still succeed.

**Bounded stop.** The change ends there. It does not add an installer.

## Capabilities

### New Capabilities

- `wasm-modules` covers loading a component from the operator's folder, its limits, its access to Records, and its actions over REST and MCP.

### Modified Capabilities

None.

## Impact

This belongs in the core. It serves a cross-cutting concern, the isolation of untrusted code, which a module cannot provide for itself. A new `core` crate, `stube-wasm`, implements the existing `Module` trait, so the registry, gateway, MCP host and Records treat the component like any other module.

| Route | Method | MCP tool |
| --- | --- | --- |
| `/api/<module>/v1/actions/<action>` | POST | `<module>_<action>` |

The routes exist only for installed components, so the committed OpenAPI document and the generated clients do not change. The running server's document lists them.

Standards: WebAssembly Component Model and WIT, JSON Schema 2020-12 for inputs, OpenAPI 3.1, MCP and RFC 9457.

The WIT corrections are additive for Rust modules and take the next free module contract minor version. No component can have been built against the broken files.

## Non-goals

Each of these needs its own change, in the order given in [Stube Apps](../../../../docs/apps.md#from-independent-repositories-to-stube-contrib):

- Installing from GitHub Releases, signatures, permission approval, upgrades and rollback.
- Screens on web or in Hub. Until then, a component is reachable only through REST and MCP.
- Jobs, events, search, blobs, notifications and outbound HTTP for components.
- The `stube-contrib` catalogue.

Existing trial and P0/P1 priorities stand.
