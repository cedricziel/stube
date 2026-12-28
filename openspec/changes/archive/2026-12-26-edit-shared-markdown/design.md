## Context

General already hosts Files and supports device file selection and saving
authorized objects. Use that same web module and the existing upload queue.

## Decisions

Keep the session open. After saving originals with Download, the traveler
can disconnect and open local files with the system picker. A single local
multiline editor treats Markdown as inert source. Limit notes to 1 MiB and
images to 16 MiB. Never follow links or upload the map. Show the destination
and freeze its ID when opening. Retain the draft on dialog dismissal in the
current window until discarded or replaced explicitly. By default there is no persistent cache,
token storage or cross-session draft. Closing the window loses unsaved edits.

For direct editing fetch a selected managed note through authorized content
before going offline. Use the same editor. Keep the existing download path
for originals and upload retry for a queued copy. Recheck access on create.
MCP defaults to fail on collision. Allow explicit rename only for ordinary
writes and retain the private home guard. Binary transfers retain existing
transport exemptions. No schema, tables, events, migration or SDK changes.

## Risks

Device exports survive revocation. Tell travelers to remove them. A suspended
webview can be evicted, so keep local originals and verify saved copies.

## Shared browser sessions

A web account-menu change affects every tab sharing the session cookie.
Signal successful changes with a random local storage marker containing no
account, household or file details. Check again on history restoration.
With storage blocked use a live channel. Unmount the previous desktop even
when navigation cannot complete offline. Warn members to save work in other
tabs first. No remote session polling or new authorization.

## Device recovery

Keep one optional age-encrypted snapshot per account, household and folder.
Use the Files bundle’s existing age library and local storage with a Web
Lock, comparing the saved value before changes. Bind the scope inside the
encrypted payload too. Store only the note name and source with that binding.
A new window must unlock the copy. A closed or switched session cannot
complete a pending operation. Clearing site data or forgetting the passphrase
can lose the copy. This does not enable offline login or replace exports.
