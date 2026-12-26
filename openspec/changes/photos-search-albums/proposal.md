# Proposal

## Why

A family named an album `Urlaub in Ligurien` and cannot find it by typing `Urlaub`: search finds photos and files but not the albums that hold them. Photos of that trip carry no word of the album, on purpose: an album name on a photo would show a private album's title to everyone who may see the photo another way, and the permission model has no "this photo and that album" rule to hide it again.

## What Changes

One server PR, commit scope `photos`; clients follow in their own PRs.

- **Albums are their own search results.** Photos declares a search source `photos/album` with permission `view`. A document holds the album's title and its description (everyone who holds `view` reads both in the album list and on the album page) and nothing of its photos or its members. Core search checks `view` on the album when a query runs, so sharing, unsharing and leaving need no reindex, a guest and a member without access find nothing, and a private album's title never reaches a snippet, a facet or a total of anyone else.
- **Writes keep it current.** Creating an album, changing its title or description, and deleting it queue the document (or its removal) in the write's own transaction; a delete removes it from every path that deletes an album row (owner delete, ending a left-behind album, account deletion). Module purge already removes every `photos/` row.
- **A hit opens the album.** The hit renders from the album summary the object resolver already gives (title, deep link `/photos/album/<id>`, "by others"). The count and the cover are **not** in a hit: a client reads them from the album routes, which apply the viewer's own rules for hidden photos. An album that is empty for the viewer is still found.
- **Existing albums are found after the update, with nobody acting.** The new type declares document version 2 from the start (a household with one document by the job's first run and no record counts as version 1, so only a higher version rebuilds the albums made before it), and the core `core.search-versions` job now indexes a type it has never recorded when the household has none of its documents and its source pages at least one (before, only a household that already had documents of the type was rebuilt, so a type added by an upgrade would stay empty for every household with albums).
- Guide (`docs/photos-online-search.md`) says albums are found by name and description.

## Capabilities

### Modified Capabilities

- `photos-online-search`: ADDED one requirement (albums are found by title and description).
- `search` (in-flight `search-source-versions`): the "no documents, no run" rule becomes "a source that pages nothing, no run"; one scenario added for a type added by an upgrade. A source that fails to page leaves its type unrecorded and holds back no other type.

## Impact

- **Who benefits:** a household member looking for a trip, an event or a person's album by the name they gave it.
- **Smallest outcome:** typing `Urlaub` finds the album `Urlaub in Ligurien` for its owner and for everyone it is shared with, and for no one else.
- **Owner:** `photos` module; one small mechanism fix in core search (`versions.rs`).
- **Cost:** one document per album (a few hundred bytes); the first run after the update pages `m_photos.albums` in pages of 200.

## Known limits

Photos are not found by the name of their album (see Why). The description is indexed as written, so a long description is searchable by every word of it.

## Non-goals

- Client search rows (separate PRs: web first, then the phone app on the shared cover card).
- Counts or covers in search hits; album members, people or photo words in an album document; a filter "photos in album X".
