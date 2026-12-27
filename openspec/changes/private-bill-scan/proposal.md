# Find a camera scan by the words on the bill

## Why

A member remembers “meter service charge” but cannot identify the right camera filename. With one English bill photographed on a phone and copied to Linux, they can correct the supplier, find that phrase and download and decrypt the unchanged image. A second member without the key cannot read the image or transcript or find the printed phrase. An existing Home viewer may download ciphertext and see file metadata.

## What Changes

- Offer a small Linux client of Files. Review local OCR before sending anything to the member's Stube server.
- Encrypt the original and reviewed text locally with a personal age identity before putting them in a fresh Home folder. Search those transcripts locally and show which folder to open in Files.

## Capabilities

### New Capabilities

- `private-bill-scan` covers review, private filing and retrieval for [#1614](https://github.com/cedricziel/stube/issues/1614).

### Modified Capabilities

None. Files already supports Home, WebDAV and download.

## Impact

Use existing RFC 4918 WebDAV and RFC 9110 conditional writes. No core, REST endpoint, MCP tool or resource changes. No cloud OCR, camera control, PDF processing, shared search integration (#1615), assistant or reminders (#1616), bulk library or compatibility server.

## Graphical retrieval (#1831)

Members with scans in Home can find a printed phrase and export the original from Files without a terminal. Reuse Files REST listing and content reads with local age processing. No new endpoints or tools. Keep keys, phrases and plaintext out of server search and MCP.

## Import a scan (#1831)

A member who already has a photo and on-device OCR text can correct the supplier and file the pair without WebDAV credentials. Reuse guarded Files REST creation and uploads. The corresponding files_create_folder, files_write and files_list tools operate on ciphertext and opaque names within their existing limits. No new endpoints, tools, remote OCR or camera permissions.

## Local recognition in Files

A member can extract English text directly from a selected scan before review, without using a separate scanner or clipboard. Reuse the same encrypted filing flow. No REST, MCP, permission or core changes.

## First use and Hub export (#1831)

A web member can create a dedicated age key without a terminal. In Hub → Files → Upload → Private bills, an existing key enables the same local review and search. Hub can save the encrypted original by object ID. The native bridge cannot receive decrypted bytes. Keep native cleartext save and real device proof tracked in #1831. REST and MCP continue to see ciphertext only.
