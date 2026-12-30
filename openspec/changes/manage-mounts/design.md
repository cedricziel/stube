# Design

## D1. One page, in the Files window

`Mounts.svelte` is loaded when the place `/mounts` opens, so the window's start is not slower. It runs in the web shell and in Hub alike. The sidebar entry stays for owners and admins; a member who opens the address gets the server's refusal and no control.

Each attached folder shows its name (which opens it), its place, one line about its state and, only when something is wrong, one sentence with the way out. A folder in a place the admin cannot open keeps the server's name for it and can still be detached. The banner inside a mounted folder uses the same sentences (`mounts.ts`).

Who sees the files follows from the place. The attach dialog therefore starts without a place when there are several, and names the audience once one is chosen.

## D2. What the server says about a mount

`MountItem` gains three read-only members, computed on request, without a migration:

| Member | Meaning |
| --- | --- |
| `problem` | `not_allowed`, `server_folder` (the folder overlaps one of the server's own), `missing`, `unreadable`, `empty`, `replaced`, `scan_failed` or null |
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

Files D25 left mount administration out of MCP. This change amends that for what a household admin does: each tool calls the service function of its REST route, which holds the only check. The server admin's household list stays REST only, with a documented `ParityExemption`, because a tool call cannot carry a step-up. `files_mounts` also answers what can be attached, so attaching needs no fifth tool. `files_mount_scan` only starts a plain scan: confirming held removals or another disk stays on the Mounts page, because a person must look at the disk first. The tools take a mount's ID in its canonical spelling only: the question before detaching names the mount by it.

## D6. Folders added in the app (group 4)

The settings file names the top folders the app may offer, once: `[modules.files.mount_roots.<id>]` with `path`. Without one, the app offers nothing. A server admin then picks a folder **inside** a top folder, never the top folder itself, so a whole disk is not offered by mistake. In a container the folder must be given to the container first; the screen says so.

**Paths.** The app sends the top folder's ID and a relative path. Refused are an absolute path, `.` and `..`, a hidden folder (a name that starts with a dot), a link anywhere in the path, and another filesystem below the top folder. Paths are shown to server admins only; a household admin sees the label, everybody else neither.

**Routes**, all `instance:admin`, the unsafe ones with step-up:

| Route | Meaning |
| --- | --- |
| `GET /admin/files/mount-roots` | the top folders |
| `GET /admin/files/mount-roots/{root}/folders?path=` | one level of folders, at most 1,000, without hidden ones, links and folders that overlap the server's own (D7); `Cache-Control: no-store`, because it names folders of the disk |
| `POST /admin/files/mounts` | adds a folder (`root`, `path`, `label`), with `Idempotency-Key`; the server makes the ID |
| `PUT /admin/files/mounts/{id}` | changes the label, with `If-Match` |
| `PUT /admin/files/mounts/{id}/households` | the existing route; it serves added folders too and stays the only way to set the list |
| `POST /admin/files/mounts/{id}/confirm` | vouches for an added folder after a restore, with `If-Match` |
| `DELETE /admin/files/mounts/{id}` | removes an added folder; one from the settings file answers 409 |

Adding a folder that overlaps the server's own is refused. The answer says only that the folder overlaps the server's own data, never which folder or file of the server it is.

The path of an added folder never changes, because shares, links and rights in the households hang on its files. Another path is another folder. Removing a folder makes it unavailable in the households that attached it; the question says first which households may use it, and that adding the same path again makes a new folder, whose old attachments, shares and links do not come back. Files on the disk stay. Files cannot count the attachments of all households, because each transaction acts in one, so the question names the households the folder is offered to.

A listing waits two seconds at most and two run at once, so a disk that hangs holds few threads.

**Storage.** Added folders live in the instance settings of Files, beside the household lists: no migration. Their ID is random. Household admins see it, so it must not be derived from the path. At most 50 folders can be added; a label has at most 80 characters and a path at most 1,024 bytes. One function returns configured and added folders; attach, scan, watch and the opener use only that. A top folder that leaves the settings file makes its added folders unavailable and deletes no row.

**Two admins at once.** Instance settings gain a conditional patch. `If-Match` with an old version answers 412. Callers without it work as before. Module contract 1.38 has this and the audit entries below.

**Check and use.** The checks while adding inform the person; they protect nothing by themselves. Each use opens the top folder without following links and resolves the rest below it with the limits of the opener (files D14). `one_filesystem` is always on for added folders. The allowed households are read again for each open and each batch of a scan. The scan walks with the opener before any folder can be added.

**Restore.** An added folder records the ID of the newest restore (`core/restores`) at the time it was added. After a newer restore it is unavailable until a server admin confirms it: the database may now run on another computer, where the same path holds something else, and device and inode numbers can be equal there. Until then nothing in it is opened or listed, and nothing recorded for the households is deleted.

**Audit.** Household owners and admins read both `GET /authz/audit` and `GET /household/audit/recoveries`, so paths must not go there. The core gains `core.instance_audit` for changes that only server admins may see: who, when, action, the object's ID and details, written in the transaction of the change.

- Append only: the server's role may insert and read; only the hourly clean-up `core.prune` deletes, after 365 days. The table refuses anything else.
- No foreign key to accounts, so an entry outlives its account.
- Details come from a typed struct in the code, never from the request, and hold no secret.
- One route for `instance:admin`, with a cursor. No screen yet. No MCP tool, with a documented `ParityExemption`, because MCP tokens never carry `instance:admin`.
- First entries: added, changed and removed folders, and the households of any folder. Other admin actions move there later.

## D7. The server's own folders

A mount must not equal, contain or lie in a folder the server keeps its own data in: the data, blob, staging and scratch folders, and every folder that holds the master key, the record of the last update, the settings file or another file that holds a secret of the server. Modules cannot know these paths and must not learn them. The core therefore answers one question, `ctx.overlaps_server_folders(&File) -> bool`.

- **It takes the opened folder**, not a path, so the answer is about what is used. It is asked again for each use.
- **It compares positions, not names.** One folder can have a second name through a bind mount or a disk mounted twice. The kernel's mount table gives the device and the folder inside it for both sides, and what is mounted below them counts as well.
- **It names no folder**, and whatever cannot be told is an overlap.
- **Files that hold a secret of the server** are the ones a `STUBE_<KEY>_FILE` variable names, such as the database address. The list comes from the code that reads them at start, so a new secret is covered without a change here.
- For a file, only a folder that contains it overlaps. Refusing everything beside `/srv/stube.toml` would take away folders that hold nothing of the server.
- Known limit: a network share mounted twice over two connections looks like two filesystems.
- Known limit: a file that the database address itself names, such as `sslkey=`, is read by the database driver and is not on the list.

The cross-cutting concern is privacy: a module that offers folders of the server's disks must not offer the server's own, whoever wrote the module. Files uses it first. The addition is a minor version of the module contract (1.33). In WIT it takes a `wasi:filesystem` descriptor.

The overlaps found at start today go on stopping the server. An overlap that only this check finds makes that one folder unavailable, with a warning in the log and in Admin → Storage that says what to change: an update must not take away a household's calendar and photos because of one folder. The folder is never opened while it overlaps.

## Data, events and portability

Groups 1 to 3: no schema change, no new event. Group 4 adds the core table `instance_audit`; its way back is `DROP TABLE`. Tables and events stay those of `external-mounts` (`m_files.mounts`, `dev.stube.files.mount.*`). Nothing is written to a mounted folder. Rollback: start the previous binary; only responses grew.
