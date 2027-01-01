---
description: Build your own Stube module in Rust, install it on your server and call it.
slug: build-a-module
---

# Build a module

You can add a module to a Stube server without changing Stube. The module is a WebAssembly component. You build it, and the person who runs the server installs it.

The first part of this guide is for the developer. From [Install it](#install-it), it is for the person who runs the server.

## What you get

- Actions that people call through REST and assistants call through MCP.
- Data in Records, the server's store for typed rows. Stube checks on every call what the member may see.
- No screens. The module has no page in the web app or in Hub.

A module reaches Records and nothing else: no network, files or environment.

## Build it

The [inventory example](../examples/modules/inventory) keeps track of things and where they are. Copy that folder into your own repository. The example and its interface files are under the MIT license, so you can choose another license for your module. Keep the MIT notice with the parts you copy.

Its `wit/` folder holds four files that describe what the server offers: `mcp.wit`, `records.wit`, `types.wit` and `wasm-module.wit`. Take them from `server/crates/stube-sdk/wit` at the release tag of your server. If your server runs a build without a release tag, take them from the commit it was built from. The MIT license applies to copies that have the line `SPDX-License-Identifier: MIT`.

You need Rust and [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools).

```bash
rustup target add wasm32-unknown-unknown
./build.sh
```

The result is the folder `package/inventory` with `module.toml` and `module.wasm`. Do not build for a WASI target. Such a component imports files and environment, and the server refuses it.

`module.toml` has four lines:

```toml
id = "inventory"
name = "Inventory"
version = "0.1.0"
contract = "^1.63"
```

`name` is what people see, in at most 40 characters. `contract` says which versions of the module interface your component works with. The folder must have the same name as `id`. If you rename the module, change `build.sh` too.

## Write actions

An action is one thing the module can do, such as `add_item`. Its name may hold `a-z`, `0-9` and `_`.

The server asks for the list of actions once, at startup. No member is calling then, so every Records function refuses. Each later call runs in a new instance. Keep data in Records, because statics are empty again on the next call. Each change to Records is saved at once, even if the call fails later. The example shows how to finish a half-made inventory.

Each action declares what it does. The server holds it to that:

| Declaration | The action may |
| --- | --- |
| `read-only` | read |
| neither | also create and change |
| `destructive` | also delete records and remove grants |

An action cannot be both. Clearing a cell and lowering an editor to a reader are changes, not deletions. An assistant asks the member before every call of a destructive action, also if the member lets it make changes without asking. An assistant that cannot ask cannot call these actions.

Input and output schemas describe an object. The server checks the input against your schema before your code runs, and the result after it. A schema can have 16 KiB, at most 100 entries in `required` or `enum`, and these keywords:

- `type`, `properties`, `required`, `additionalProperties`, `items`, `enum`, `const`
- `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`
- `minLength`, `maxLength`, `minItems`, `maxItems`
- `title`, `description`, `default`, `examples`

References such as `$ref`, combinations such as `anyOf`, and `pattern` are refused. An action cannot ask for scopes of its own.

To refuse a call, answer with one of Stube's own 4xx problem types, such as `urn:stube:problem:not-found`. The caller gets that type without your detail text. Any other problem becomes a 500, and the server writes it to its log.

`title_in` holds the title in other languages, such as `("de", "Artikel hinzufügen")`. Members see it when they allow an assistant to use the module.

If an action sets `may_always_confirm`, the server asks the member every time. It does not call `call_confirmation` yet.

The server calls only `tools` and `call_tool`. Your component must still export the other functions of `mcp-handler`, as the example does.

## Install it

Install a module only if you trust its author. The sandbox limits what a call can reach, but the author writes the descriptions that assistants read and act on.

Put each package in its own folder below one folder. For the example, that is `modules/inventory/module.toml` and `modules/inventory/module.wasm`.

Tell the server where that folder is, with the variable `STUBE_WASM_MODULES__FOLDER` or in `stube.toml`:

```toml
[wasm_modules]
folder = "/modules"
```

With Docker Compose, put the `modules` folder next to `compose.yaml` and add `compose.override.yaml`:

```yaml
services:
  stube:
    environment:
      STUBE_WASM_MODULES__FOLDER: /modules
    volumes:
      - ./modules:/modules:ro
```

Run `docker compose up -d`. If you start Compose with `-f` options, add this file to them. The server's user must be able to read the files.

The server loads modules only at startup. For each one it logs `loaded a module from the folder` with its `module`, `version` and `sha256`. Compare the hash with the author's, or with the output of `sha256sum module.wasm`.

A package that cannot run is logged as `left a module out`, with the reason. The server still starts, with every other module.

## Turn it on

The module is off until a household owner or admin turns it on. On the web, open **Admin → Apps** and use the switch with the module's name.

If assistants should use the module, connect them again afterwards. An approval that a member gave earlier does not cover new tools.

## Call it

For REST, create a token under **Settings → App passwords and tokens**. Choose the module, which is listed there by its ID, and allow changes. Read-only actions need the scope `inventory:read`, all others `inventory:write`.

Every action is a `POST`, also one that only reads:

```bash
curl -fsS https://home.example.org/api/inventory/v1/actions/create_inventory \
  -H "Authorization: Bearer $STUBE_TOKEN" \
  -H "Content-Type: application/json" \
  -H 'Idempotency-Key: "garage-1"' \
  -d '{"title": "Garage"}'
```

The answer holds the new inventory's `id` and `title`.

Assistants connect through MCP, which must be on (`STUBE_MCP__ENABLED=true` with Compose). The tool name is the module ID and the action, such as `inventory_add_item`. The same scopes apply.

## Limits

These limits are fixed. There is no setting for them.

| What | Limit |
| --- | --- |
| Component file | 16 MiB |
| Memory of one call | 64 MiB |
| Time of one call, waiting included | 10 seconds |
| Calls at once per module | 4, more wait |
| Input and output | 1 MiB each |
| Records handles held by one call | 1,000 |
| Exports running | 1 per call, 2 on the whole server |
| Parts of one component | 16 core instances, 2 memories, 16 tables with 20,000 entries together, 1 MiB of bookkeeping |

A call that crashes, runs out of time or asks for too much memory ends with an error. The next call starts fresh.

Check everything before you change anything. If your action answers with a problem after it has changed Records, the caller gets a 500 instead of your problem. To the server, a refusal means that nothing happened: an assistant may then use the member's confirmation again.

## Repeat a call safely

Send an `Idempotency-Key` header with a change. It is a quoted string of 1 to 255 characters. Over MCP, pass `idempotency_key`; destructive tools require it.

For 24 hours, a repeat with the same key returns the first answer without running your code again. After that, it counts as a new call. If the member has since lost access to a collection the call used, or has a lower role, the repeat answers 404. Read-only actions run again each time.

Within those 24 hours, a repeat can make a change twice in one case: your action changed something, and then the call failed, ran out of time or the server crashed. Make the last step of an action the one that must not happen twice.

## Update or remove it

To update a module, replace both files and restart the server.

To remove it, delete its folder and restart. Its records stay, but nobody can reach or export them until the package returns. Keep a copy of the package.

To delete the records instead, turn the module off while its package is still there. Then a household owner chooses **Delete data** beside its switch in **Admin → Apps**.

## Not offered yet

Stube does not yet install modules from GitHub Releases or check signatures. A module has no screens, background jobs, events, search, files or network access.

<!-- contributors -->

## Check the example

`make example-module` builds the inventory example and runs it against the server. It needs `wasm-tools`, the `wasm32-unknown-unknown` target and a database for tests.

<!-- /contributors -->
