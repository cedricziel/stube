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
