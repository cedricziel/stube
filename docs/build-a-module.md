---
description: Build your own Stube module in Rust, install it on your server and call it.
slug: build-a-module
---

# Build a module

You can add a module to a Stube server without changing Stube. The module is a WebAssembly component. You build it, and the person who runs the server installs it from a release on GitHub or from a folder.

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

`name` is what people see, in at most 40 characters. `contract` says which versions of the module interface your component works with. The folder must have the same name as `id`. If you rename the module, change `build.sh` and `package` in `.github/workflows/module.yml` too.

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

## Publish it

Stube has two GitHub actions. The first builds your module and checks whether a server can run it. The second publishes both files as a release. It runs in a job of its own, because only that job may change your repository. The example uses both in `.github/workflows/module.yml`. Put that file into the same folder of your repository, which must be public:

```yaml
name: Module
on:
  push:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - uses: cedricziel/stube/actions/module@main
        with:
          package: package/inventory
  publish:
    if: startsWith(github.ref, 'refs/tags/v')
    needs: check
    permissions:
      contents: write
    runs-on: ubuntu-latest
    steps:
      - uses: cedricziel/stube/actions/module-publish@main
```

`package` is the folder that has `module.toml` and `module.wasm` after the build. If you do not build with `./build.sh`, name your command in `build`.

The check runs for every change and shows what an administrator would see: the actions, what each can do, and the SHA-256 of the files. It asks the newest development build of Stube. If that would refuse the module, the run fails with the reason. An older server can still refuse a module that needs a newer `contract`.

`@main` gives you every improvement of the actions. It also means that you trust Stube's repository with your releases. To decide about updates yourself, write a commit's full SHA instead of `main`.

`actions/checkout` is not from Stube. The long number fixes it to one commit, so nobody can later change what it does to your build. Keep it that way when you update it.

To publish a version:

1. In the repository's settings on GitHub, turn on immutable releases. GitHub then refuses to change the files or the tag of a published version. Stube accepts no other releases.
2. Set `version` in `module.toml` and commit.
3. Tag that commit with a `v` and the same version, and push the tag. The second action then publishes it:

   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```

If immutable releases are off, the second action deletes the release again and fails. Turn them on and run it again.

Nobody can correct a published version. If it has a mistake, publish the next one. Keep the same repository for all versions, because a server that installed your module accepts updates only from there. Renaming the repository is fine.

If a new version adds columns to a collection, the version before still works. If it deletes columns, going back does not bring their values back. So only add.

## Install it

Install a module only if you trust its author. The sandbox limits what a call can reach, but the author writes the descriptions that assistants read and act on.

There are two ways: from a release on GitHub, or from a folder on the server.

### From a release on GitHub

You need an account that runs the server, not only one that manages a household. The server must reach GitHub to fetch a version. To run it later, it needs no internet.

1. On the web, open **Admin → Modules**. Select **Show modules** and confirm that it is you.
2. Select **Add a module…**. Enter the repository and the exact version, such as `1.0.0`, and select **Fetch**.
3. Wait until the version is ready. The server has then checked that it can run here. If it cannot, the list says why.
4. Select **Review**. The page shows the repository and what each action can do. For a later version it marks what is new, what can do more than before and what is gone.
5. If you agree, select **Approve**.
6. Restart Stube. With Docker Compose, run `docker compose restart stube`.

![Reviewing version 1.1.0 of Inventory, which can also delete records](images/admin/module-review.png)

The repository must be public. Its release must be immutable, so that nobody can change the files later, and must have the tag `1.0.0` or `v1.0.0` and the files `module.toml` and `module.wasm`.

Stube keeps its own copy of both files in its database. Your backup has them too.

An update works the same way: add the newer version, review it and restart. Once a version was approved, later ones must come from the same repository.

If you do not want anybody to install modules this way, switch it off in `stube.toml` and restart. Modules that were installed then no longer run:

```toml
[wasm_modules]
install = false
```

With Docker Compose, add this to `compose.override.yaml` and run `docker compose up -d`. A line in `.env` has no effect:

```yaml
services:
  stube:
    environment:
      STUBE_WASM_MODULES__INSTALL: "false"
```

### From a folder

Use a folder if the server has no internet, or to try a module while you build it. If the folder has a module with the same ID as an installed one, the installed one does not run, even if the package in the folder is broken.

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

The server loads modules only at startup. For each one it logs `loaded a module from the folder` with its `module`, `version` and `sha256`. Compare the hash with the output of `sha256sum module.wasm`. It differs from the hash that the action and **Admin → Modules** show, which covers both files.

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

**A module from a release.** Under **Admin → Modules**, Stube keeps the last two versions that you approved.

- To go back, select **Go back…** beside the older version and restart. This needs no download. Records stay as they are, so columns that the newer version deleted do not return.
- To stop the module, select **Stop** and restart. You can start it again in the same place.

If you approve two updates without a restart between them, the version that still runs is not kept. The page warns you before.

**A module from the folder.** To update it, replace both files and restart. To stop it, delete its folder and restart. Keep a copy of the package.

To change to releases, delete its folder and restart before you add the version from GitHub. Its records stay. Your first approval turns the module off in every household, so turn it on again after the restart.

Each member can take their own records out: on the web, open **Settings → My data** and select **Export my data**. The archive has a folder with the module's ID, and in it a `schema.json` and a `rows.jsonl` for each collection that the member owns. You write no code for that.

The records of a stopped module stay, but nobody can read or export them until it runs again.

To delete the records instead, turn the module off while it still runs. Then a household owner chooses **Delete data** beside its switch in **Admin → Apps**.

## Not offered yet

Stube does not check signatures of authors. A module has no screens, background jobs, events, search, files or network access.

<!-- contributors -->

## Check the example

Redraw the picture of the review, from the repository root after `make web`:

```sh
VITE_GUIDE_SHOTS="$PWD/docs/images/admin" pnpm exec vitest run --project system-browser guide-pictures -t build-a-module
```

`make example-module` builds the inventory example and runs it against the server. It needs `wasm-tools`, the `wasm32-unknown-unknown` target and a database for tests.

<!-- /contributors -->
