# Proposal

## Why

A person looking for a picture in Files sees a row of identical image icons and has to open files one by one, because a camera name such as `IMG_4012.HEIC` says nothing. Photos already makes small previews, but only for its own screens. `design-refresh` task 11.2 asks for one shared thumbnail step, named in a change with both modules, before either builds previews in Files rows.

## What Changes

- **Smallest outcome.** A member opens a folder in Files and sees small pictures for the pictures in it, in the list and in the grid. The proof is that folder on the web at 1440 and 390 pixels, and the same folder inside Hub.
- **Core.** A thumbnail service: one preview per picture file, made when a person first looks at it, or taken from a module that already made one. It is a core addition because two modules need it, Files and Photos.
- **SDK.** A `thumbnails` capability. Additive: module contract 1.20.
- **Files.** One route for the preview of a file, checked like the content route, and previews in the web list and grid.
- **Photos.** Photos hands the previews it has made, old and new, to the service, so nobody waits for work that is already done. Photos keeps its own rows, files and routes.

## Non-goals

- Previews of videos, PDFs, RAW files or SVG.
- Previews for files in mounted folders: their bytes cannot be opened yet (files task 24.3).
- Previews on public link pages.
- Photos' own screens reading from the service, and removing Photos' own previews. Both are a later change.
- New server settings.
- Music cover art.

## REST and MCP

| Method | Path | MCP |
| ------ | ---- | --- |
| GET | `/api/files/v1/files/{id}/thumbnail?v=<content version>` | none: a small picture for a screen, while an agent reads the file with `files_read`. The exemption is written in the route's module documentation, because a `ParityExemption` can only name a tool. |

The route follows HTTP semantics (RFC 9110: `ETag`, `304`, `Retry-After`) and RFC 9457 problems. No standard covers preview images as such; Nextcloud's preview API is a vendor dialect and is left out.

## Web and app entry points

The web Files list and grid. Hub shows the same web module, so no Flutter screen changes.

## Cost

Measured on 27 December 2026 with libvips 8.14.1 and libheif 1.15.1 (Debian bookworm), one thread, on a busy 12-core x86 machine, on ten public photos from Wikimedia Commons resized to at most 4032 pixels. A preview is at most 512 pixels on its longer side, WebP quality 75.

| Source | CPU time per preview | Peak memory | Preview size |
| ------ | -------------------- | ----------- | ------------ |
| JPEG   | 0.08 to 0.19 s       | 39 to 43 MB | 20 to 59 KB  |
| HEIC   | 0.25 to 1.05 s       | 51 to 132 MB | 13 to 52 KB |
| PNG (one) | 0.16 s            | 42 MB       | 20 KB        |

The smallest values belong to one small panorama. For 10,000 pictures the previews take about 0.2 to 0.6 GB of disk. A first look at a screen of 30 HEIC pictures takes about 30 seconds on that machine, one preview after another; a small home server is slower. The times leave out starting the sandbox.

## Capabilities

### New Capabilities

- `thumbnails`: the core service, its cost and safety rules.
- `files-previews`: the route and the web list and grid.
- `photos-previews`: Photos hands its previews over.

## Impact

Core (`stube-sdk`, a new core table, one job kind), the program that wires modules together, `stube-files` and its web module, `stube-photos`, the Dart API client.
