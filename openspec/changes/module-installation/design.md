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

### D1. The database decides, a folder holds a copy for startup

`core.module_packages` stores every version with its two files and is the only place that says what is approved. `<data_dir>/modules/` holds a copy: one folder for each approved version, named after the row's ID, and `approved.json`, which lists the folders in use with both SHA-256 values. A new list replaces the old one with a rename, after all files are written. A crash at any point leaves the old list or the new one.

Startup has two steps:

1. Before the database is ready, the server loads the packages on the list, after those of the operator's folder. It leaves out a package whose files differ from the list.
2. Once the database is ready and before it listens, it compares the list with the approved rows. If they differ, it rewrites the copy and starts over by executing itself once. If they still differ after that, for example because the disk is full, it serves without the modules that are not approved or not there, and says why.

So approving and stopping only change the row. The next start applies them, however soon it comes. A restore needs no extra restart, also one that kept the old data folder. An unapproved version never answers a request.

`stube worker` and `stube admin` compare too. They do not write: on a difference they end with the message that the server has to start first.

*Alternative: a job writes the copy after an approval.* A restart before the job would run the old version, or a module that was just stopped. *Alternative: files only.* A restore would depend on GitHub and on the release still existing. *Alternative: the blob store.* Its content belongs to households, and startup cannot read it either.

A `[modules.<id>]` section stops the server today if no module has that ID. For an installed module that would block the start after a restore, a stop or `install = false`. The check for unknown sections therefore moves behind the database and accepts every ID that `core.module_packages` knows.

### D2. States

| State | Becomes |
| --- | --- |
| `fetching` | `checking`, `failed` |
| `checking` | `ready`, `failed` |
| `ready` | `approved` |
| `approved` | `retired`, when another version is approved or the module is stopped |
| `retired` | `approved`, to go back |

Every version that was never approved can be discarded, in any state. At most five of them exist at once; a sixth request is refused. At most one version of a module is `approved` and one is `retired`. An older retired row is deleted with its files, and the audit log keeps the history. So every row that can be approved has its files, and each module that was ever approved keeps one row that names its repository.

A job that starts and finds `checking` marks the version `failed`: the server ended while it checked that version, and trying again could end it again. A row whose job is dead counts as `failed` too.

Whether a version *runs* is not a state. The list compares it with the packages that this process loaded and gives the reason when they differ: waiting for a restart, left out, replaced by the folder, or switched off.

### D3. Fetch

The job asks for `repos/{owner}/{name}` and `repos/{owner}/{name}/releases/tags/{tag}`, where the tag is the version with or without `v`. It then loads the two files and checks size and SHA-256. The repository is pinned by GitHub's numeric ID, which survives a rename and differs for a new repository under an old name.

`stube-egress` gets a second constructor for the core with a list of allowed hosts, 20 MiB and 60 seconds. Only `api.github.com`, `github.com` and `release-assets.githubusercontent.com` are allowed, also after a redirect. The address guard stays. Modules keep the present limits.

No GitHub token is stored. Without one GitHub allows 60 requests an hour, and one installation needs about four.

### D4. Check and review

The same job builds the package from the downloaded bytes, never from a path that the download names. The ID is checked against the rule for module IDs before anything uses it. The job then builds the OpenAPI document next to the built-in modules, as startup does. So a version that is `ready` also starts on this server version. The list of actions is stored with the row, and the review compares it with the approved version's.

Asking for the actions runs the component before anyone approved it. That happens in the sandbox, with no member, no Records, and the limits of a call. Compiling has no time limit; the size and structure limits bound it, and it runs outside the request path on the blocking pool. The job's queue joins `SERVER_ONLY_QUEUES`, because only the server knows which packages it loaded.

Today a module can reach Records and nothing else, so its actions are all there is to review. When the contract offers more, such as network access, that change must add it to the review.

### D5. Approval

Approve and stop change the row and write the audit entry in one transaction. Only `ready` and `retired` versions can be approved. The request names the SHA-256 that was shown, over both files. A lock on the module ID keeps two approvals from both winning. Every check that depends on other versions or modules runs again under that lock, because two versions can be fetched before either is approved.

A household that turned the module on is not asked again for an update. An assistant is: an approval that a member gave earlier does not cover new tools.

A version from another repository is refused for an ID that ever had an approved version. There is no way around this in the page, because the new code would act on the old records.

The ID may also have been used from the operator's folder, where no publisher is known. The first approval for an ID therefore turns the module off in every household that had made a choice for it, in the same transaction. A household manager turns it on again.

### D6. Page

**Admin → Modules** is visible to instance administrators only. It follows `MountHouseholds.svelte`: reading needs the administrator's sign-in, so the list loads after a click. It uses existing components from `ui-components`.

Texts stay factual: "This module can delete records" and not a risk score. The page repeats the guide's rule to install only from authors you trust.

## Data

Schema `core`, one new table, `core.module_packages`: id, repository name and ID, version, module ID and name, state, failure code, both files and their SHA-256, actions as JSON, who asked and approved, and times. It has no `household_id` and uses `core.enable_instance_scope`. No other table changes. No CloudEvents are emitted or consumed.

On disk: the copy of D1, with the author's two files unchanged. An operator can copy them into the modules folder of any server. Records are not touched by any step.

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

To roll back the feature, set `install = false` and restart. Installed modules then do not run, and their records stay. To keep a module running, copy its two files into the operator's folder first. An older server ignores the table and the folder. It does stop at a `[modules.<id>]` section of an installed module, so remove that section first. Dropping the table loses the packages but no records.

## Risks / Trade-offs

- **The database grows** by up to 16 MiB for each kept version, and so does every backup. D2 bounds it to two versions for each module and five that were not approved.
- **Starting over** compiles the modules twice. It happens only at the first start after an approval, a stop or a restore.
- **Records have no versions.** If a new version adds columns, the previous one still finds its own. If it deletes columns, going back does not bring them back. The guide tells authors to only add.
- **Exports of a stopped module** do not work until it runs again. The page says so before stopping, and the package stays, so starting it again needs no download. `wasm-modules` asked the installer to close this gap before offering removal. This change therefore offers no removal.
- **Authors must turn on immutable releases.** It is one setting of the repository. The release workflow checks for it.

## Open Questions

The three decisions in the proposal. Nothing else blocks group 1.
