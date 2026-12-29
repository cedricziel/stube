# Design

## D1. One page, in the Files window

`Mounts.svelte` is loaded when the place `/mounts` opens, so the window's start is not slower. It runs in the web shell and in Hub alike. The sidebar entry stays for owners and admins; a member who opens the address gets the server's refusal and no control.

Each attached folder shows its name (which opens it), its place, one line about its state and, only when something is wrong, one sentence with the way out. A folder in a place the admin cannot open keeps the server's name for it and can still be detached. The banner inside a mounted folder uses the same sentences (`mounts.ts`).

Who sees the files follows from the place. The attach dialog therefore starts without a place when there are several, and names the audience once one is chosen.

## D2. What the server says about a mount

`MountItem` gains three read-only members, computed on request, without a migration:

| Member | Meaning |
| --- | --- |
| `problem` | `not_allowed`, `missing`, `unreadable`, `empty`, `replaced`, `scan_failed` or null |
| `entries` | the indexed files and folders, so a running scan shows progress |
| `last_scan` | the counts of the last finished full scan, with what it left out |

An unmounted disk leaves an empty directory with another identity. `empty` therefore wins over `replaced`: "connect the disk" is the likely way out, and accepting the empty directory removes the rows. The page asks before it does that, and the guard that holds mass removals still applies. `root_changed` keeps its meaning for older clients.

The server looks at a directory for at most two seconds, off the async threads. A network disk that hangs reads as `unreadable` instead of hanging the page that has to say so. Its thread stays in the call until the disk answers, so each path has at most one look under way: callers share it, and once it is overdue they get `unreadable` at once. A dead disk therefore holds one thread, however often it is asked for.

No member names a host path. `not_allowed` is only ever shown to a household that has the folder attached.

## D3. Check again

`POST /mounts/{id}/scan` with an empty body on an `unavailable` mount runs the same check as `files.mount-recover` for that one mount: the household is allowed, the directory is readable, its identity matches and it is not empty where rows exist. Then the mount is `ready` and a full scan is queued. Otherwise it answers 409 `files:mount-not-ready` as before. Another identity still needs `accept_new_root`.

## D4. Server admin (group 2)

The section belongs to Admin → Storage and reads `GET /api/v1/admin/files/mounts` (files D25). That is the arrangement D25 names, so no new way for a module to contribute to Admin is needed. The step-up is the shell's, as for the other server settings.

The routes know households by UUID only, and a server admin cannot choose from UUIDs. Identity therefore serves `GET /api/v1/admin/households`, which its `accounts` spec already gives to a server admin ("listing … households"). It returns ID and name, nothing else. The section asks for the lists only after "Show folders", because reading them needs an admin sign-in. Who runs the server without managing this household sees the section on Admin's page for them.

## D5. MCP (group 3)

Files D25 left mount administration out of MCP. This change amends that for what a household admin does: each tool calls the service function of its REST route, which holds the only check. The server admin's household list stays REST only, with a documented `ParityExemption`, because a tool call cannot carry a step-up.

## Data, events and portability

No schema change, no new event. Tables and events stay those of `external-mounts` (`m_files.mounts`, `dev.stube.files.mount.*`). Nothing is written to a mounted folder. Rollback: start the previous binary; only responses grew.
