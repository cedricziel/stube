# Design

## Context

`wasm-modules` loads packages from a folder that the operator names. `stube_wasm::Package` already checks a package, compiles it, asks it for its actions and serves it as a `Module`. This change adds how a package gets to the server and who allowed it.

Facts that shape the design:

- Modules are fixed before the server builds its routes, binds its port and connects to the database. `/healthz` has to answer while the database is unreachable.
- A backup set holds the database and the blob store, not other files in the data folder.
- `stube-egress` guards outbound requests against private addresses, but allows 5 MiB and 10 seconds. A component may have 16 MiB.
- Instance jobs are open to the core only. The server runs every queue unless the operator moves one to a worker.
- GitHub's release API reports `digest` (`sha256:…`) for each file and `immutable` for the release. Checked against a public release on 2027-01-01.

## Goals / Non-Goals

**Goals:** the sequence in the proposal, safe against a changed release, a swapped publisher and a lost internet connection.

**Non-Goals:** as in the proposal. In particular no general package manager and no abstraction over release hosts.

## Decisions

### D1. The database is the only place

`core.module_packages` stores every version with its two files. There is no copy on disk that could be out of date.

Before it builds its modules, the server reads the approved versions and the known module IDs with one short-lived connection. It checks the SHA-256 over both files and loads the packages after those of the operator's folder. Approving and stopping only change the row, so the next start applies them, however soon it comes. A restore brings the packages back with everything else. An unapproved version never answers a request.

- **No table yet:** nothing is installed. The migration runs later in the same start.
- **Database not reachable:** the server starts without installed modules, so `/healthz` answers as today. Once the database is there and has approved versions, the server ends with an error before it is ready, and the service manager starts it again. Compose starts the database first, so this is rare.
- **`install = false`:** the server reads only the known IDs. A late database then ends no start, because the next one would load nothing either.
- **The operator's folder cannot be read:** no approved version is loaded, because the folder may have a module with the same ID and the folder wins.

A `[modules.<id>]` section stops the server today if no module has that ID. The known IDs are accepted too, so a stopped module or `install = false` does not block a start. The check stays where it is, before anything listens, and a typing mistake is still refused. If the database is not reachable, the section of an installed module counts as unknown and the start is refused until it is. The message names both reasons.

`stube worker` reads the same way. `stube admin` loads no installed module and needs only the known IDs, so nothing here stands in the way of a recovery link.

*Alternative: files in the data folder.* Startup could read them without the database. But they are not in a backup, and a copy beside the database has to be compared, repaired and replaced. Two drafts of that left cases where a stopped module ran again. *Alternative: the blob store.* Its content belongs to households.

### D2. States

| State | Becomes |
| --- | --- |
| `fetching` | `checking`, `failed` |
| `checking` | `ready`, `failed` |
| `ready` | `approved` |
| `approved` | `retired`, when another version is approved or the module is stopped |
| `retired` | `approved`, to go back |

Every version that was never approved can be discarded, in any state. At most five of them exist at once; a sixth request is refused. At most one version of a module is `approved`. The two that were approved last stay, also when the module is stopped or the clock went back; older ones are deleted with their files, and the audit log keeps the history. So every row that can be approved has its files, and each module that was ever approved keeps one row that names its repository.

A job that starts and finds `checking` marks the version `failed`: the server ended while it checked that version, and trying again could end it again. A row whose job is dead counts as `failed` too.

Whether a version *runs* is not a state. The list compares it with the packages that this process loaded and gives the reason when they differ: waiting for a restart, left out, replaced by the folder, or switched off in the configuration.

### D3. Fetch

The job asks for `repos/{owner}/{name}`, which gives the numeric ID, and `repositories/{id}/releases/tags/{tag}`, where the tag is the version with or without `v`. It then loads the two files and checks size and SHA-256. The repository is pinned by GitHub's numeric ID, which survives a rename and differs for a new repository under an old name.

`stube-egress` gets a second constructor for the core with a list of allowed hosts, 20 MiB and 60 seconds. Only `api.github.com`, `github.com` and `release-assets.githubusercontent.com` are allowed, also after a redirect. The address guard stays. Modules keep the present limits.

No GitHub token is stored. Without one GitHub allows 60 requests an hour, and one installation needs about three. If GitHub does not answer or refuses, the job asks up to five times and waits 2, 8, 32 and 128 minutes between. The job queue shortens each wait by up to half, and the job still outlasts that hour.

### D4. Check and review

The same job builds the package from the downloaded bytes, never from a path that the download names. The ID is checked against the rule for module IDs before anything uses it. The job then builds the OpenAPI document next to the built-in modules, as startup does. So a version that is `ready` also starts on this server version. The list of actions is stored with the row, and the review compares it with the approved version's. An action may do more if it moves from reading to changing or to deleting, or if it no longer asks every time.

Asking for the actions runs the component before anyone approved it. That happens in the sandbox, with no member, no Records, and the limits of a call. Compiling has no time limit; the size and structure limits bound it, and it runs outside the request path on the blocking pool. The job's queue joins `SERVER_ONLY_QUEUES`, because only the server knows which packages it loaded. It checks one version at a time, so a version that ends the server fails alone. Nothing can interrupt a compile, so a server that is told to stop meanwhile ends when the compile does, or when the service manager ends it.

Today a module can reach Records and nothing else, so its actions are all there is to review. When the contract offers more, such as network access, that change must add it to the review.

### D5. Approval

Approve and stop change the row and write the audit entry in one transaction. Only `ready` and `retired` versions can be approved. The request names the SHA-256 that was shown, over both files. A lock on the module ID keeps two approvals from both winning. Every check that depends on other versions or modules runs again under that lock, because two versions can be fetched before either is approved.

A household that turned the module on is not asked again for an update.

An assistant needs a stricter rule. A member's approval of an assistant lists tools by name and can allow changes without a question, deletions included. An action that only changed things, and deletes in the new version, would then run unasked. So the host sets `always_confirm` on every deleting action of a module from outside, from a release or from the folder. No standing approval covers such a tool, whatever an update or a consent page says. Members lose the choice to let an assistant delete unasked in these modules, and an app that cannot ask can no longer call these actions. Tools with a new name need a new approval already.

*Alternative: remove changed tools from the approvals.* A consent given between the approval and the restart would put them back.

A version from another repository is refused for an ID that ever had an approved version. There is no way around this in the page, because the new code would act on the old records.

The ID may also have been used from the operator's folder, where no publisher is known. The first approval for an ID therefore turns the module off in every household that had made a choice for it, in the same transaction. A household manager turns it on again. Instance scope may read those choices but not write them, so the transaction binds each household in turn, as `publish_instance` does.

### D6. Page

**Admin → Modules** is visible to instance administrators only. It follows `MountHouseholds.svelte`: reading needs the administrator's sign-in, so the list loads after a click. It uses existing components from `ui-components`.

Texts stay factual: "This module can delete records" and not a risk score. The page repeats the guide's rule to install only from authors you trust.

### D7. The actions for authors

`actions/module` in this repository is a composite action. It installs the pinned tools, runs the author's build command, and then runs `stube module check` from the server image on the two files. That command is the check of D4 without a database, so an author learns before publishing what a server would answer. For a tag `v<version>` it also keeps both files for `actions/module-publish`, which publishes them as a release. That one deletes the release again if GitHub says that it is not locked. Without a clear answer it keeps the release, because a locked tag can never be used again.

They are two, so that they run in two jobs. The author's build and its dependencies run with a token that only reads; only the second job can change the repository, and it runs nothing of the author's.

Authors refer to them by `@main`. A fix then reaches everybody, and a change that would break their workflows needs a folder of its own. The price is trust: who can push to `main` can change what authors publish. An author who does not want that pins a commit. Servers do not trust the actions: they check every version themselves.

The module's own code runs during the check, in a container without network, without capabilities and with nothing to write to.

## Data

Schema `core`, one new table, `core.module_packages`: id, repository name and ID, version, module ID and name, state, failure code, both files and the SHA-256 over them, actions as JSON, who asked and approved, and times. It has no `household_id` and uses `core.enable_instance_scope`. No other table changes. No CloudEvents are emitted or consumed.

Nothing new lands on disk. The two files are stored as the author published them, and the release has them too. Records are not touched by any step.

The first approval for an ID also changes existing rows of `core.household_modules`, not the shape of the table.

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

To roll back the feature, set `install = false` and restart. Installed modules then do not run, and their records stay. To keep a module running, put the two files of its release into the operator's folder first. An older server ignores the table. It does stop at a `[modules.<id>]` section of an installed module, so remove that section first. Dropping the table loses the packages but no records.

## Evidence

On 2027-01-01, with the releases 0.1.0 and 0.2.0 of [`cedricziel/stube-inventory`](https://github.com/cedricziel/stube-inventory), which the actions of D7 built, checked and published on GitHub's runners. The server was a debug build on Linux with PostgreSQL 19, used through the web in Chromium with a virtual passkey. "Without internet" means that every connection and name lookup of the server beyond the loopback address failed and was logged.

| Step | Result |
| --- | --- |
| Add 0.1.0 | Ready after a few seconds. The SHA-256 in the review is the one that the check printed on GitHub. |
| Approve it | The server asked for a recent sign-in. The page then asked for a restart. |
| Restart without internet | 0.1.0 runs. The start made no attempt to reach anything outside. |
| Use it | The owner created an inventory and added an item through REST. The action that only 0.2.0 has answers 404. |
| Add 0.2.0 and decline | The review marks "Remove an item" as new and as able to delete. 0.1.0 went on running. |
| Denied access | A member without admin rights gets 403 for the page's requests and sees no private inventory of the owner. Without a sign-in, the answer is 401. |
| Restore without internet | `pg_dump`, `pg_restore` into an empty database and a copy of the data folder: same version, records and permissions. |
| Export | The owner's archive has the inventory. It was missing at first, see task 4.5. |

## Risks / Trade-offs

- **The database grows** by up to 16 MiB for each kept version, and so does every backup. D2 bounds it to two versions for each module and five that were not approved.
- **Startup reads the database earlier.** One connection and up to 16 MiB for each module, before the port opens.
- **Records have no versions.** If a new version adds columns, the previous one still finds its own. If it deletes columns, going back does not bring them back. The guide tells authors to only add.
- **Exports of a stopped module** do not work until it runs again. The page says so before stopping, and the package stays, so starting it again needs no download. `wasm-modules` asked the installer to close this gap before offering removal. This change therefore offers no removal.
- **Authors must turn on immutable releases.** It is one setting of the repository. The release workflow checks for it.

## Open Questions

None.
