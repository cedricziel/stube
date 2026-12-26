# Proposal

## Why

A household member with photos or videos on a computer has to upload them in Files, into some folder, and then find them again in Photos to put them into an album. Photos on the web has no upload.

## What Changes

**Outcome:** a member chooses files, or drops them, on the Photos timeline or in an album, and they land in the library and in that album. **Proof:** upload three files into an album, one of them already in the library. All three are in the album, and two were sent.

- The timeline page and the album's **Add photos** dialog get an upload button. Dropping files works too.
- Each file shows its progress. A person can cancel one and retry what failed.
- A file already in the person's library is not sent again, and is still added to the album.
- Uploads go to the folder "Uploaded to Photos" in the member's home. If other people can see the home, the person decides before anything is sent.
- Files' upload transport and hashing move to a shared package, and its upload panel moves to `@stube/ui`. Files works as before.

## Module or core

Module `photos`, web client only. The shared code goes to the web packages `@stube/upload` and `@stube/ui`, because module UIs may not import each other. No core, SDK or server change.

## REST and MCP

None added or changed. The web client calls existing routes, which keep their MCP counterparts and parity tests.

## Entry points

- Web: this change.
- In-app: the share sheet on Android and iOS, specified in `photos-share-import`.
- REST and MCP: unchanged.

## Standard

Uploads use the IETF resumable upload protocol that core blob storage already serves. Problems are RFC 9457.

## Non-goals

- Choosing the destination folder, or a setting for it.
- Dropped folder trees.
- Continuing after the page is closed or reloaded.
- Uploading through a share link.
- Upload from the Hub or Photos apps.

## Capabilities

### New Capabilities

- `photos-web-upload`: upload photos and videos from a browser into the library and an album.

### Modified Capabilities

- None.

## Impact

- `web/packages/upload` (new) and `web/packages/ui`.
- `server/crates/stube-files/web`: imports the moved code.
- `server/crates/stube-photos/web`: queue, timeline page, Add photos dialog.
- `docs/photos-getting-started.md`.
