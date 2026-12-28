# Proposal

## Why

A person who wants to leave their current cloud can download their photo library as ZIP files or folders. Next to each picture lies a small JSON file with its capture time, place and caption, and folders stand for albums. Uploading only the pictures loses the dates that are not in the picture, the places, the captions and the albums, so the old cloud stays needed.

## What Changes

**Outcome:** on the web, a person picks the unpacked export folder or its ZIP files, sees what would happen, confirms, and gets their pictures, dates, places, captions and albums in Photos, with a receipt for every item. **Proof:** import a synthetic export in two ZIP parts with one album, stop halfway, pick it again and finish. Each picture is stored once, the album is complete, and the receipt has one line per file in the export.

- **Import an exported library** in Photos reads the export in the browser. Nothing is sent before the person confirms.
- The preview shows photos and videos, albums, what is already in Stube, what is left out and what needs attention.
- Pictures go to a private folder in the person's home space. The export's details are written beside each picture as a standard XMP file.
- Photos uses the details from such a file only where the picture has none of its own.
- A second run of the same export adds only what is missing, also the details of pictures that are in Stube without them.

## Module or core

Module `photos`: its web client, and one rule in its metadata precedence. The pure helper `stube-xmp` reads one more property. No core or SDK change.

## REST and MCP

`POST /api/photos/v1/assets/lookup` and `photos_lookup` answer one more field, `own`, from the same service and authorization check; the parity test covers both. Nothing else is added or changed. The client uses the existing uploads, `GET /api/photos/v1/assets/{id}`, `POST /api/files/v1/nodes/stat`, `POST /api/files/v1/folders`, `POST /api/files/v1/files`, `POST /api/photos/v1/assets/lookup` and album routes, which keep their MCP counterparts, authorization checks and parity tests.

## Entry points

- Web: Photos, **Import an exported library**.
- In-app: none. An export is downloaded to a computer. Hub hides the entry.
- REST and MCP: the lookup says which matches are the caller's own copies. An assistant can already create the same files, XMP files and albums with existing tools.

## Standard

XMP (ISO 16684-1) for the details, ZIP (APPNOTE, with ZIP64) for the archive, IETF resumable uploads, RFC 9457 problems. The JSON files follow no standard, so they are read by shape and never stored.

## Non-goals

- Signing in to another service, or fetching anything from the network.
- Faces, comments, favourites, shared albums and sharing settings from the export.
- An import job on the server, and importing after the page is closed.
- Archives other than ZIP.
- Replacing details, or an XMP file, of photos that are already in Stube.
- Places and captions of videos in Photos. They are kept in the file beside the video.

## Capabilities

### New Capabilities

- `photos-library-import`: read, preview and import an exported photo library in the browser.

### Modified Capabilities

- `photo-library`: an XMP file can say that it only fills gaps, and the content-hash lookup names the caller's own copies.

## Impact

- `server/crates/stube-xmp`, `server/crates/stube-photos/src/meta/precedence.rs`, `server/crates/stube-photos/src/lookup.rs`.
- `server/crates/stube-photos/web`: reader, import engine and dialog. Adds the ZIP reader Files already uses.
- `docs/photos-import-library.md`.
