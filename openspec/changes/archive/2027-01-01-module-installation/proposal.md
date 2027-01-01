# Install a module from a GitHub Release

## Why

Someone who runs Stube for their family can use a module that another person wrote, but only by hand. They need access to the server's files: download two files, check a hash, copy both into a folder, edit the settings and restart. They repeat that for every update, and an old version is gone once it is overwritten. People who installed Stube from an app store or a NAS screen often cannot do it at all.

Authors have the same gap from the other side. They can build a module, but have no agreed way to hand out version 1.1.

## What Changes

- An instance administrator names a repository and an exact version in **Admin → Modules**. Stube downloads that release in the background.
- Stube checks the package and shows what it would be able to do: every action, and whether it reads, changes or deletes. Nothing of it runs for a member yet.
- The administrator approves it after confirming their sign-in. It runs from the next restart on. It is off in every household until a manager turns it on.
- Every later version needs its own approval. The review marks actions that are new or may do more than before. Nothing updates by itself.
- Stube keeps the previous version. The administrator can go back to it, or stop the module, without GitHub.
- Stube hosts GitHub actions for authors. They build a module, run the check of the current server on it, and publish it for a version tag. The inventory example uses them.

**Smallest usable outcome.** An author publishes two versions of the inventory module. An administrator installs the first from the browser, restarts, and a household uses it. The second version wants to delete things, so the administrator keeps the first. The household goes on using and exporting its data.

**Proof.** That sequence, shown on a server that cannot reach GitHub after the download, including a restart and a restore from a backup.

**Bounded stop.** One public repository, one module, one exact version at a time. No catalogue, no search and no update notices.

## Decisions

The owner left these to the implementer on 2027-01-01.

1. **No author signatures yet.** [Stube Apps](../../../../docs/apps.md) asks for a signed digest. This change uses GitHub's immutable releases instead: GitHub then refuses to change the files or the tag of a published version, and reports their SHA-256. Stube requires that, checks the hash, and ties the module to that one repository. It does not protect against someone who takes over the author's GitHub account and publishes a *new* version. The approval of every version is the protection there. A signature of the author's own would cover that case only if authors keep a separate key safe, and it needs rules for lost keys. It can be added later without breaking installed modules.
2. **Available by default.** The administrator needs no settings file. An operator who does not want this sets `[wasm_modules] install = false`.
3. **A restart finishes the installation.** Stube has no button for it. The page says what is waiting.
4. **Stube hosts the actions.** The owner asked for this on 2027-01-01, so that Stube can improve the build of every author later. Authors use them from `main` and copy no build script of Stube's.

## Capabilities

### New Capabilities

- `module-installation` covers downloading, checking, reviewing, approving, going back to and stopping a module from a GitHub Release.

### Modified Capabilities

- `wasm-modules`: the server also loads approved packages, not only those in the operator's folder. An assistant asks before every deletion by a module from outside, also if the member allowed it to make changes without asking.

## Impact

This belongs in the core. It serves a cross-cutting concern: deciding which code the server runs. A module cannot decide that about itself. It builds on `stube-wasm`, `stube-egress`, instance jobs and the instance audit log.

| Route | Method | Does |
| --- | --- | --- |
| `/api/v1/admin/module-packages` | GET | Lists versions with their state and review |
| `/api/v1/admin/module-packages` | POST | Asks for one version of one repository |
| `/api/v1/admin/module-packages/{id}/approval` | POST | Lets it run from the next restart |
| `/api/v1/admin/module-packages/{id}/approval` | DELETE | Ends it at the next restart, keeps its data |
| `/api/v1/admin/module-packages/{id}` | DELETE | Discards a version that was not approved |

The entry point is the web page **Admin → Modules**. There is no MCP tool and no page in Hub. Neither may hold `instance:admin`: an assistant that could install code would get around every other limit. The other instance settings have the same exception.

Standards: RFC 9457 problems, RFC 9110 over HTTPS, SHA-256, Semantic Versioning, WebAssembly Component Model. There is no standard for release hosting, so this change uses the GitHub REST API, in one file.

The module contract does not change. Components that run from the folder today also run from a release.

## Non-goals

- Author signatures, private repositories and other hosts than GitHub.
- Uploading a package in the browser. Offline servers use the folder.
- Update notices, automatic updates, and the `stube-contrib` catalogue.
- Templates without code.
- Deleting a module's records. A household does that today with **Delete data** while the module runs.
- Screens, jobs, events, search or network access for modules.
