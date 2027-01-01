# Design

## Context

`wasm-modules` loads packages from a folder that the operator names. `stube_wasm::Package` already checks a package, compiles it, asks it for its actions and serves it as a `Module`. This change adds how a package gets to the server and who allowed it.

Facts that shape the design:

- Packages are read before logging, configuration sections and the database are ready, by the server, `stube worker` and `stube admin`. So startup needs files.
- A backup set holds the database and the blob store, not other files in the data folder. So files alone would be lost in a restore.
- `stube-egress` guards outbound requests against private addresses, but allows 5 MiB and 10 seconds. A component may have 16 MiB.
- Instance jobs are open to the core only. The server runs every queue unless the operator moves one to a worker.
- GitHub's release API reports `digest` (`sha256:…`) for each file and `immutable` for the release. Checked against a public release on 2027-01-01.

## Goals / Non-Goals

**Goals:** the sequence in the proposal, safe against a changed release, a swapped publisher and a lost internet connection.

**Non-Goals:** as in the proposal. In particular no general package manager and no abstraction over release hosts.

## Decisions

### D1. The database holds the package, a folder holds a copy for startup

`core.module_packages` stores every version with its two files. When approvals change, and once at every start, an instance job writes the approved ones to `<data_dir>/modules/<module id>/`, each folder through a temporary name and a rename, and removes the folders of stopped modules. Startup reads that folder after the operator's folder, with the code that exists.

A folder also gets `approved.json` with both SHA-256 values. Startup refuses a package whose files differ. This finds damage, not an attacker who can write to the data folder; that person already controls the server.

After a restore the folder is empty. The first start writes it, and the page says that one more restart is needed.

*Alternative: files only.* Simpler, but a restore would depend on GitHub and on the release still existing. *Alternative: the blob store.* Its content belongs to households, and startup cannot read it either.

### D2. States

`fetching` → `ready` or `failed`. `ready` → `approved`. `approved` → `retired` when another version is approved or the module is stopped. `retired` → `approved` to go back. `ready` and `failed` can be discarded.

At most one version of a module is `approved`. The last retired version stays, and the files of older ones are deleted. Their rows stay as history.

Whether a version *runs* is not a state. The list compares it with the packages that this process loaded, and gives the reason when they differ: waiting for a restart, left out, replaced by the folder, or switched off.

### D3. Fetch

The job asks for `repos/{owner}/{name}` and `repos/{owner}/{name}/releases/tags/{tag}`, where the tag is the version with or without `v`. It then loads the two files and checks size and SHA-256. The repository is pinned by GitHub's numeric ID, which survives a rename and differs for a new repository under an old name.

`stube-egress` gets a second constructor for the core with a list of allowed hosts, 20 MiB and 60 seconds. Only `api.github.com`, `github.com` and `release-assets.githubusercontent.com` are allowed, also after a redirect. The address guard stays. Modules keep the present limits.

No GitHub token is stored. Without one GitHub allows 60 requests an hour, and one installation needs about four.

### D4. Check and review

The same job calls `Package::read` and builds the OpenAPI document next to the built-in modules, as startup does. So a version that is `ready` also starts. The list of actions is stored with the row, and the review compares it with the approved version's.

Asking for the actions runs the component before anyone approved it. That happens in the sandbox, with no member, no Records, and the limits of a call. Compiling has no time limit; the size and structure limits bound it, and it runs outside the request path on the blocking pool. The job's queue joins `SERVER_ONLY_QUEUES`, because only the server knows which packages it loaded.

Today a module can reach Records and nothing else, so its actions are all there is to review. When the contract offers more, such as network access, that change must add it to the review.

### D5. Approval

Approve and stop change the row, write the audit entry and enqueue the job of D1 in one transaction. The request names the SHA-256 that was shown. A lock on the module ID keeps two approvals from both winning.

A household that turned the module on is not asked again for an update. An assistant is: an approval that a member gave earlier does not cover new tools.

A version from another repository is refused for an ID that ever had an approved version. There is no way around this in the page, because the new code would act on the old records.

### D6. Page

**Admin → Modules** is visible to instance administrators only. It follows `MountHouseholds.svelte`: reading needs the administrator's sign-in, so the list loads after a click. It uses existing components from `ui-components`.

Texts stay factual: "This module can delete records" and not a risk score. The page repeats the guide's rule to install only from authors you trust.

## Data

Schema `core`, one new table, `core.module_packages`: id, repository name and ID, version, module ID and name, state, failure code, both files and their SHA-256, actions as JSON, who asked and approved, and times. It has no `household_id` and uses `core.enable_instance_scope`. No other table changes. No CloudEvents are emitted or consumed.

On disk: the folder of D1, with the author's two files unchanged. An administrator can copy them into the operator's folder of any server. Records are not touched by any step.

The instance audit log gets `module.approved` and `module.stopped`.

## Security

| Risk | Answer |
| --- | --- |
| The author's GitHub account is taken over | A new version needs review and approval, and marks what it may do more. Not prevented; see the proposal's first decision. |
| A published version is changed | Immutable release, and the SHA-256 is pinned at approval. |
| Another person takes over a repository name | The numeric ID is pinned. |
| The request is used to reach the home network | Three fixed hosts, plus the address guard on every hop. |
| A household administrator or an assistant installs code | `instance:admin` and a recent sign-in. No MCP tool. |
| Descriptions mislead an assistant | Shown in the review. The sandbox bounds what a call can do. |

## Migration Plan

One additive migration. An existing server behaves as before until someone installs a module.

To roll back the feature, set `install = false` and restart. Installed modules then do not run, and their records stay. To keep a module running, copy its folder into the operator's folder first. An older server ignores the table and the folder. Dropping the table loses the packages but no records.

## Risks / Trade-offs

- **The database grows** by up to 16 MiB for each kept version, and so does every backup. Two versions for each module bound it.
- **Records have no versions.** If a new version adds columns, the previous one still finds its own. If it deletes columns, going back does not bring them back. The guide tells authors to only add.
- **Exports of a stopped module** do not work until it runs again. The page says so before stopping, and the package stays, so starting it again needs no download. `wasm-modules` asked the installer to close this gap before offering removal. This change therefore offers no removal.
- **Authors must turn on immutable releases.** It is one setting of the repository. The release workflow checks for it.

## Open Questions

The three decisions in the proposal. Nothing else blocks group 1.
