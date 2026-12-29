# Proposal

## Why

The person who looks after a home server wants an existing folder, such as a media disk, to show up in Files. The server can do it (`files`, `external-mounts`), but no screen offers it: attaching, detaching and choosing households need API calls, and a new folder needs an edit of the settings file and a restart (#2478, part of #1823).

## What Changes

- **A household owner or admin manages mounted folders on one page.** Files → Mounts shows the attached folders with their place, state, item count and last scan, says what is wrong and what to do, and offers what can be attached. Attach asks for a name and a place and says who will see the files. Detach says that the files on the disk stay.
- **"Check again" works at once.** Asking for a scan of an unavailable mount looks at the folder. If it is back, the mount works again without the wait of up to five minutes.
- **A server admin chooses households in Admin** (group 2), with the existing step-up.
- **The assistant can do what a household admin can** (group 3), through the same services and the same checks.
- **Adding and removing a folder from the app** (group 4): the settings file names top folders once, and a server admin adds folders inside them. It needs three small additions to the core: whether a folder overlaps the server's own, an audit log for server admins, and a conditional change of instance settings (design D6, D7).

REST: one new route, `GET /api/v1/admin/households` (group 2). `GET /api/files/v1/mounts`, `GET /api/files/v1/mounts/{id}` and `POST /api/files/v1/mounts` answer `problem`, `entries` and `last_scan` as well, and `POST /api/files/v1/mounts/{id}/scan` answers 202 for an unavailable mount whose folder is back. MCP (group 3): `files_mounts`, `files_mount_attach`, `files_mount_scan` and `files_mount_detach`. Entry points: Files → Mounts and Admin → Storage, on the web and in Hub, which shows the same windows.

Standard: none covers this. Errors use RFC 9457 and retries `Idempotency-Key`, as today.

## Capabilities

### New Capabilities

- `manage-mounts`: managing mounted folders from the web, Hub and the assistant.

## Impact

- **Who benefits:** the person who runs a home server, and the household that wants to see its media disk.
- **Smallest outcome (group 1):** an admin attaches an offered folder, finds its files listed and detaches it, on the web and in Hub on a phone, without a terminal. Every file on the disk is unchanged.
- **Owner:** the `files` module, `web/system` for the Admin part and `identity` for the list of households. No SDK change.

## Known limits

- Files in a mounted folder can be listed and found, not opened or downloaded, until the safe opener exists (`files` group 24). The page and the guide say so.
- The server, or its container, must already see the folder.
- A folder can be attached once per household.
- The page looks for news every three seconds while a scan or a detach runs. Nothing is pushed.

## Non-goals

Writable mounts, network shares set up by Stube, changing a mount's scan interval from the app, and showing a server path to anyone but the server admin.
