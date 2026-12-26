# Proposal

## Why

The server finds albums by title and description (`photos-search-albums`) and the web launcher shows them, but the phone's Search still lists photos only. A person who types `Urlaub` on the phone does not find the album `Urlaub in Ligurien`, though it is one tap away on the web.

## What Changes

One client PR, commit scope `app-photos`.

- **An Albums group above the photos.** When the server lists the `photos/album` source, the phone's search also asks for albums with the same query and shows up to three rows above the photo grid, then `Show all albums (N)`, which expands in place. No group when nothing matches or the albums part failed.
- **A row, not a card.** Cover on the left, title (one line), and below it the item count and `Shared by <name>` when the album is not the person's own. The cover is its own small widget (`PhotosAlbumCover`) so the phone redesign's album card can share it.
- **Count, cover and sharer come from the album routes**, as the server design says: a hit carries none of them. The phone reads the viewer's own albums and the albums shared with them, and a hit that is in neither is not shown, so no cover or title appears that the person may not see.
- **A tap opens the album** on a page of its own; Back returns to the results with the query and scroll position kept.
- **Independent of the photos.** Albums are asked with every query the photos are, an older answer never replaces a newer one, and a failed or offline albums part leaves the photo results alone.

## Capabilities

### Modified Capabilities

- `photos-online-search`: ADDED one requirement (the phone shows matching albums above the photos). The requirement "Search adds no other surface or inactive control" still holds: the group appears only with results and carries no inactive control.

## Impact

- **Who benefits:** a household member on the phone looking for a trip, an event or a person's album by the name given to it.
- **Smallest outcome:** typing `Urlaub` on the phone shows the album `Urlaub in Ligurien` above the matching photos, and a tap opens it.
- **Cost:** one extra search request per query (limit 50, first page only) and, at most once per screen, the two album lists and the member names.

## Non-goals

- Paging through more than the first 50 album hits; the group says how many it holds.
- The phone redesign's album card, filter chips and header (another worker); a server change; the web launcher (done).
- Words of an album's photos, people or members in the match.
