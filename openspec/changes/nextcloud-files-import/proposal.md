# Try Stube with one Nextcloud folder

## Why

A family considering a switch wants to try its own files without risking the working copy. A second download of a large library is expensive, and a count of successful uploads says little about what went missing.

## What Changes

- Let a member choose one Nextcloud folder on their computer and see how much will fit, which items need attention and where the copy will go.
- Ask before copying. Stop if the destination becomes shared. Keep Nextcloud untouched and put the copy in a fresh folder in the member’s private Stube home.
- Resume after interruption. Show a receipt accounting for every item and let the member open the verified copies in Files.
- Prove it by disconnecting halfway through a holiday folder, resuming, opening the same pictures in Files and checking that the originals still open in Nextcloud.

## Capabilities

### New Capabilities

- `nextcloud-files-import` covers preview, consent, copying, recovery and verification of one folder.

### Modified Capabilities

None.

## Impact

A client workflow uses the Files module and existing uploads. Files adds an optional private destination condition to POST /api/files/v1/files and POST /api/files/v1/folders and their files_write and files_create_folder tools. No new endpoints or resources. WebDAV (RFC 4918) reads the source. No vendor protocol enters the core.

This trial copies current accessible files and folders only. It excludes ongoing sync, shares, ownership, prior versions, trash, calendars, contacts and server-wide migration. It never advises deleting the source.

## Graphical trial (#1825)

A member who already syncs Nextcloud can inspect one local folder in Files web without installing the terminal client. First show the size and exclusions before any upload. Follow with guarded copying, recovery and an in-app trial. The local preview changes no REST or MCP operation.

Use Files → Upload → Preview Nextcloud folder on web. For the same Stube account, compare GET /api/files/v1/folders/{id}/children with files_list after the copy. The General host test covers ZIP selection and recovery in Chromium. Native picker and device storage proof remain open under [#1825](https://github.com/cedricziel/stube/issues/1825).

## General app

A member with a Nextcloud folder downloaded as a ZIP can use General → Files → Upload → Preview Nextcloud folder, choose the ZIP in the system document picker and finish the same trial inside the app. Use the existing verified module host, Files operations and MCP counterparts. No bridge or server privilege changes. This is a local snapshot, not remote sign-in or continuous sync.
