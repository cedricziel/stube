# Photos: download many photos as one ZIP

## Why

A family member or a guest who looks at a shared album can download its photos only one at a time on the web, and for a Live Photo in two steps. Fifty holiday photos mean fifty clicks.

**Who benefits:** everyone who may see photos in Photos web, most of all people who only see an album that someone shared with them. **Smallest usable outcome:** choose photos, or an album, and get one ZIP of the originals. **Proof:** member B opens the album that A shared, chooses **Download**, and the browser saves one ZIP with every original B may see, Live Photos with both parts, and a note for what could not be added.

Decided on 2026-12-26: location data stays in the originals as today; people who see only a link get no download, as today.

## What Changes

- A person who may see a photo can download a selection of up to 500 photos, or a whole album, as one ZIP of originals. The browser streams it; nothing is built in a temporary file.
- Photos web asks for the download in two steps: a normal request names the photos or the album and answers what is coming (items, size) and a short-lived download address; the browser then opens that address as a native download.
- Every photo is checked again when its bytes are read, so the address gives nobody a right they do not have. A photo that was removed, hidden or taken away in the meantime is left out and the ZIP says so in plain words.
- Names are the file's own for people who hold the photo in their library and `YYYY-MM-DD_HHMMSS.ext` for people who only see the album, as the single download does today. Equal names are numbered.
- A Live Photo contributes its still and its clip.
- Photos web offers **Download** for a selection and for an album. One selected photo downloads as the file itself, not as a ZIP.

This is a module change in Photos plus one pure helper crate that Files and Photos share for streaming ZIP files. The core needs nothing.

## Non-goals

- Removing location data. An original carries what its file carries, to everyone who can download it today.
- Downloads by share links. Links stay refused as for single originals until the link-to-object model exists.
- An MCP tool: an agent reads photos through `photos/asset` resources, and a short-lived address to a byte stream means nothing to it.
- The Photos app on the phone, derivatives or resizing, resumable or parallel downloads, a ZIP built ahead of time.
- Any new server setting.

## Capabilities

### New Capabilities

- `photo-downloads`: the selection or album ZIP, its address, contents, names and reports.

### Modified Capabilities

None. `photo-library`'s requirement for single originals stands; this one adds to it.

## Impact

- **REST:** `POST /api/photos/v1/downloads` and `GET /api/photos/v1/downloads/{token}`; two new operations in the OpenAPI document and the generated Dart client.
- **MCP:** none (see non-goals).
- **Standards:** RFC 9457 problems, ZIP64 in `Stored` mode, RFC 6266 `Content-Disposition`.
- **Code:** a new helper crate (kind `helper`) extracted from `stube-files`' folder archive; Files keeps its behaviour and tests.
- **Clients:** Photos web. The phone apps are not part of this change.
- **Schema:** none. The addresses live in memory.
