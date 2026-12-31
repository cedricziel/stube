# Proposal

## Why

A member who wants to attach a Stube document to a mail on the iPhone must open Hub, export the file, switch apps and attach the copy. Saving a PDF from another app into Stube takes the same detour. On the Mac, only one flat folder can be kept offline. Stube is missing from the places where people pick files: the Files app, Finder and the file picker of every other app.

## What Changes

- Hub adds Stube as a place in the Files app on iPhone and iPad and in Finder on the Mac. Home and every shared space the member can view appear there as folders. A member turns it on once in Hub's settings.
- The place gets a sign-in of its own, limited to files, which the member can end alone. Ending Hub's sign-in ends it too.
- Members open, save, create, rename, move and trash files from any app. When two people changed the same file, both drafts stay.
- More on both platforms: previews, the trash, and **Open in Hub** for versions and sharing. On the Mac also **Keep Downloaded**, reading parts of large files, and search, which Apple does not offer to such apps on iPhone and iPad.
- A space tells clients whether the caller may change it, so a viewer's folder is read-only in Finder instead of failing after an edit.

The smallest usable outcome is groups 1 to 5: attach a document from a shared space to a mail with the system file picker on an iPhone. The proof for saving is a Mac without a connection: edit a document in Finder while somebody else changes it, reconnect, and find both drafts.

Not included: files of mounted folders, folders shared one by one outside a shared space, taking over the Mac's Desktop and Documents folders, push notifications through Apple, more than one household at a time, Android, Linux and Windows. Hub's **Offline folder** stays until this has been proven on real Macs. No compatibility layer is added.

## Capabilities

### New Capabilities

- `files-provider-sign-in`: the system's file access gets a limited sign-in from Hub, and loses it when a member ends it.
- `apple-files-provider`: Stube's files in the Files app and in Finder.

### Modified Capabilities

None in `openspec/specs`. The open change `files` gains `can_edit` in its space listing, and `blob-storage` accepts the narrower scope `core:upload`. The PRs that change the behaviour amend those changes too.

## Impact

Two parts belong to the core. It alone issues credentials, and the sign-in reuses the way `hub-watch-direct-connection` signs the Watch in. The scope `core:upload` serves Files and Photos, which both attach uploaded blobs. Everything else is Files and the Hub app.

- REST: `POST /api/v1/me/files-provider-sign-ins` is new. `GET /api/files/v1/spaces` gains `can_edit`. The upload, blob check, `createFile` and `replaceFileContent` operations ask for `core:upload` instead of `core:write`, which includes it.
- MCP: none added or changed. No tool lists spaces today. The sign-in is a credential, which no tool returns. The file operations keep the tools they have.
- Web and app entry points: Hub's settings turn it on and off. The sign-ins page in Hub and on the web ends it. Files on the web and in Hub show the same files.
- Clients: a Swift package shared by the iPhone and Mac extensions, two extension targets, Hub's settings, and the generated Swift client, which only reads today.
- Standards: OAuth 2.0 device grant (RFC 8628) for redeeming, refresh token rotation and revocation (RFC 7009), RFC 9457 problems, RFC 9110 conditional and range requests, JMAP-style change states (RFC 8620), resumable uploads (`draft-ietf-httpbis-resumable-upload`) and `Idempotency-Key`. Apple's File Provider framework is the only way into the Files app and Finder. WebDAV cannot be added to the Files app by a third-party app, and its single `PUT` cannot resume a large upload.

| In the Files app and Finder | REST operation | MCP action |
| --- | --- | --- |
| Browse | `listSpaces`, `listFolderChildren`, `batchStatNodes`, `listSpaceChanges` | `files_list`, `core_resolve` |
| Open | `downloadFile`, `fileThumbnail` | `files_read` up to 1 MiB, previews exempt |
| Save | `createUpload`, `createFile`, `replaceFileContent`, `createFolder` | `files_write`, `files_replace`, `files_create_folder` |
| Rename, move, trash, restore | `updateNode`, `trashNode`, `restoreNode` | as Files offers today, tracked in #1823 |
| Search | `searchFiles` | `core_search` |

Evidence goes into [#3437](https://github.com/cedricziel/stube/issues/3437).
