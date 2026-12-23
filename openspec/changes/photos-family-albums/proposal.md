# Family albums: look first, then add

## Why

A member collects the photos of a holiday into an album and nobody else in the household can see it. Albums are owner-only. To show the photos, the member must share the Files folder that holds them, which shows everything in that folder, or send copies.

**Who benefits:** everyone in the household. **Smallest usable outcome:** a member shares an album with people in the household, and they look at its photos and videos. **Proof:** member B opens "Shared with me" in Photos and sees the album of member A, and loses it when A removes the share.

## What Changes

- The person sharing picks household members, or "Everyone in the household", on the web or in the Photos app, sees who has access and removes them.
- The other person finds the album under "Shared with me", with the owner's name, views it and downloads from it, and can leave the share.
- Only photos whose file the owner may edit are shown to others. The share screen says how many photos the others will not see.
- The photos of a shared album do not enter the viewer's timeline, search or lookup.
- Module change in Photos, with two core additions that other modules need too: share events (Photos, Files) and membership events (Photos, Files).

## Non-goals

- Viewers adding photos. That is a later change with its own role: add, and remove only one's own. The designed `editor` role renames the album and removes anyone's photos, so it is not that role.
- Guests, groups, public links and people outside the household.
- Notifications. Notifications are not built; a viewer finds the album under "Shared with me".
- An MCP tool for sharing in this version (documented parity exemption until authorization group 15 ships `core_share`).

## Capabilities

### New Capabilities

- `photo-family-albums`: a household member shares an album for looking.

### Modified Capabilities

None is archived yet. This change narrows the sharing requirements of the `photos` change's `photo-albums` spec for version 1 and replaces "Albums are owner-only until sharing lands" once task group 5 ships.

## Impact

- **REST:** `POST`, `GET` and `DELETE /api/v1/shares` accept `photos/album`. `GET /api/photos/v1/albums` answers `filter=shared`; the album read, item list and thumbnail routes answer viewers; the owner's album read gains the count of photos others do not see. Household owners get a list of left-behind albums and can delete one (`GET` and `DELETE` under `/api/photos/v1/albums/left-behind`).
- **MCP:** `photos_list_albums`, `photos_get_album` and `photos_list_album_assets` answer viewers with the same results as REST. No sharing tool, and none for left-behind albums.
- **Standards:** RFC 9457 problems, CloudEvents, the existing share API.
- **Clients:** Photos web and the Photos app. The web share panel of Files moves to `web/packages/ui` on its second use. The share import screen (`photos-share-import`) must name the audience of a shared album.
- **Decided on 2026-12-23:** viewers get originals, location included, and a departed owner's shared album is left behind without an owner (design, "Decisions of 2026-12-23").
