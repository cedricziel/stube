# Proposal

## Why

Today the only way to get a photo or video into Stube Photos is camera-roll backup (not built yet) or the web desktop. A person who gets a photo in a chat, a mail or another app, or who wants one specific photo in their library now, has no path. The phone's share sheet is where they look first, and today Stube is not in it.

This change adds that path for photos and videos, for one or several at a time, from any other app, on Android and iOS. It is small because most of the machinery exists: the resumable upload client (`clients/packages/stube_core/lib/src/upload/`), the server's check, upload, Files and album routes, and the Photos app's account and album code.

## What Changes

- **Who benefits and the friction.** A household member who receives or finds a photo or video in another app. Today they save it to the camera roll, wait for a backup that is not built yet, or open the web desktop and upload it by hand. After this change they tap Share, pick Stube Photos, confirm the account and an optional album, and the file is in their library with its original bytes and metadata.
- **Smallest usable end-to-end outcome.** On Android: share three photos from a chat app, see a sheet that names the account and household and offers "Add to album" for albums the person can write to, confirm, and watch three files reach the library, once each, with the album holding them. On iOS: the same through a Share extension that hands the confirmed files to the app. The observable proof is the named tests in `tasks.md` and the manual device checks in `clients/TESTING.md` (group 8). The first deliverable is this Android slice only (foreground, resumes on the next open, with a queue screen that shows status, retry, discard and a library check); iOS and background continuation follow and do not block it.
- **Android.** The Photos app receives `ACTION_SEND` and `ACTION_SEND_MULTIPLE` for `image/*` and `video/*` only, copies the shared streams into app-private staging while the sender's URI grant is alive, and shows a Flutter confirmation sheet.
- **iOS.** A new Share extension target in the Photos app (`dev.stube.photos.share`), activated for images and movies only, stages the shared files in a new App Group container and shows a small native confirmation sheet from a snapshot of accounts and writable albums that the app keeps in the same container. The app picks the confirmed batch up and uploads it. In v1 the extension hands off and the app uploads the next time it is opened, with no OS guarantee of sooner.
- **One pipeline.** A durable per-account import queue in the Photos app runs every item through: exact-file lookup (`POST /api/photos/v1/assets/lookup`), the blob check (`POST /api/v1/blobs/check`), the existing resumable upload, `POST /api/files/v1/files` into a private folder of the person's home space, a bounded wait for the asset, and one `POST /api/photos/v1/albums/{id}/assets` when an album was chosen. It follows the backup's Wi-Fi-only default; mobile data is an explicit per-share opt-in.
- **Private by default and never silent.** Nothing is added to an album unless the person chooses one. Album audiences cannot be verified in v1 (albums are owner-only, the share routes do not see them), so choosing an album always shows an audience warning that claims neither private nor shared, acknowledged once per destination; the album list is re-read right before each add and a missing, unwritable or changed album holds the step. Files go into a private folder the app creates itself and checks at execution (the folder and every ancestor to the home root, at that moment only), never into a pre-existing folder found by name. The change creates no share, no link and no permission.
- **Original bytes.** The staged file is the file the sender supplied: no re-encoding, no metadata stripping, no renaming of content, GPS included when the sender's file has it. What the operating system withholds before the app sees the bytes (location redaction by pickers and `MediaStore`, converted HEIC) is documented and shown, not worked around. A Live Photo keeps both of its parts, still and video, but only when the sender supplies both; nothing pairs them by file name.
- **Server.** No server change is expected. The change adds no route, MCP tool, migration or event, and needs no new OAuth scope (the Photos app already requests `core:write`, `files:write`, `photos:read` and `photos:write`).
- **Core or module.** Neither. It is client work in the Photos app plus two additive Dart SDK pieces in `stube_core` (a BLAKE3 stream hasher, which `mobile-apps` 12.2 also needs). No core service, module or `stube-sdk` Rust surface changes.
- **Standards.** Uploads follow the IETF resumable-upload draft the server already implements (interop version 11, `stube_core` `ResumableUploader`); errors are RFC 9457 problems read by `type`; EXIF, XMP and the file's own bytes are left to the file format standards. On the platform side: Apple's App Extension and App Group mechanisms and Android's `Intent.ACTION_SEND` contract.

## Amends

One statement in the in-flight `mobile-apps` change is narrowed. The edit is made in this change's PR, in `mobile-apps`' own file, and listed under "Spec amendments" in the PR; nothing else in `mobile-apps` changes.

- **`mobile-apps/proposal.md`, Non-Goals: "An iOS share extension; Android share intents only."** becomes "An iOS share extension, other than the Photos app's for photos and videos (change `photos-share-import`); Android share intents only." Why: the user asked for iOS share-in for photos and videos, and the non-goal would otherwise contradict that. The General app and every other module still get no iOS extension.

The General app is not amended. It keeps declaring what Files declares (`share_targets` `*/*`, `files/design.md`), and its future "Save to Files" stays a separate action from importing into Stube Photos. Where both apps are installed and both declare a matching share target for the shared type, the person picks one in the OS chooser and only that app acts; nothing is asserted about how the OS lists them, and neither app hands anything to the other.

## Non-Goals

- Sending a copy out or saving to the device ("Send copy", "Save to device"); a later change.
- Automatic camera-roll backup (`mobile-apps` groups 12 to 18) and any use of the backup ledger's library scan.
- Direct integrations with Immich, Google Photos or any other photo service.
- Deleting or cleaning up the sender's original, or anything in the camera roll.
- Similarity, near-duplicate or perceptual dedup of any kind; only the exact bytes (BLAKE3) count.
- Editing, cropping, resizing, converting HEIC, compressing or stripping metadata.
- Share-in of non-media types and of any other module, and any change to what the General app or Files already accept from the share sheet.
- Share-in on the web desktop, and a compatibility layer for any other app's share protocol.
- Creating or changing shares, share links, album permissions or households from the sheet.

## Capabilities

### New Capabilities
- `photos-share-import`: what a person sees and gets when they share photos and videos from another app into Stube Photos on Android and iOS: the destination sheet, privacy, exact bytes, exact-file dedup, the durable queue, account isolation, bounded staging, cancel and retry, and named failures.

### Modified Capabilities

None. The `mobile-apps` statement above is in-flight change text, not an entry under `openspec/specs/`; it is narrowed in place and recorded under "Amends".

## Impact

- **Code.** `clients/apps/photos` (import queue, engine, sheet, Android intake, iOS extension target), `clients/packages/stube_core` (hasher; no breaking change), `clients/fastlane` and `scripts/tests/test_fastlane_config.py` (two bundle ids and an App Group for signed builds), `clients/TESTING.md`, `.claude/skills/stube-ui/SKILL.md`, and a user guide `docs/photos-share-import.md`.
- **Server and APIs.** None changed. `server/openapi.json`, the generated Dart client and every route stay as they are. Parity is therefore unchanged: the capability composes routes that already have REST and MCP parity tests (`files`, `photos_lookup`, album add), and adds no capability of its own to the server.
- **Dependencies and provisioning.** No new Dart package for sharing (small platform code instead of a third-party plugin). iOS needs a new App ID, an App Group and provisioning profiles in the existing Apple developer team before any signed build (design "Prerequisites"); that is an account action, not code.
- **Depends on.** Already built: `ResumableUploader` and the upload state-store contract, `AccountSessions`, the owner album list client, the account-scoped ledger conventions of `mobile-apps` 12.1a. Not required: backup scan, Files target, policies or scheduling (`mobile-apps` 12.1b to 18); group 7 of this change builds on 15 and 16 when they land.
