# Family albums: add photos

## Why

A member can share an album with the household, and the others can only look. After a holiday or a party the photos are on several phones. To collect them, everyone must send their photos to the album's owner, who then holds copies in their own library.

**Who benefits:** everyone in the household. **Smallest usable outcome:** the owner lets a person add, that person puts their own photos into the album, and the others see them. **Proof:** member B adds a photo from B's library to A's album, member C sees it there with B's name, and B takes it out again.

Decided on 2026-12-23: "look first, then add", chosen per album.

## What Changes

- The owner sets "Can view" (default, as today) or "Can view and add" for a person or for everyone in the household, and changes it later without removing the share.
- A person who may add puts photos from their library into the album, on the web and in the Photos app, and takes out the ones they added.
- The owner takes out any photo. Each photo says who added it.
- An added photo is shown to others only while the person who added it may pass it on and can still take it back.
- Nothing is copied. The photo stays in the adder's library and counts towards the adder's storage only.

This is a module change in Photos. The core needs nothing: the role is a relation and a share role that Photos declares.

## Depends on

`photos-family-albums`: sharing for looking. Its server side must be on main first (pull requests #1539 and #1549). That change is archived before this one, because this one modifies its requirements.

## Non-goals

- Renaming, deleting, reordering, choosing a cover or sharing on by anyone but the owner. The designed `editor` relation does all of that and stays unused.
- Uploading straight into another person's album, the share-sheet import included. A photo enters the library first, then the album.
- Automatic phone-album backup into another person's album.
- Approval of additions by the owner, notifications, comments and reactions.
- Guests, groups and public links.
- An MCP tool for sharing (the existing parity exemption stands).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `photo-family-albums`: adds the "Can view and add" role and attribution; changes who may add and remove, what a member of the audience sees, and what a left-behind album shows.

## Impact

- **REST:** `POST /api/v1/shares` accepts `contributor` for `photos/album`. `POST /api/photos/v1/albums/{id}/assets` and `.../assets/remove` answer a person who may add. Album summaries and reads answer `role: contributor`; album items gain `added_by`; the album read gains `audience` for a person who may add.
- **MCP:** `photos_add_to_album`, `photos_remove_from_album`, `photos_get_album`, `photos_list_albums` and `photos_list_album_assets` behave as their REST routes do.
- **Standards:** RFC 9457 problems, CloudEvents, the existing share API.
- **Clients:** web and Photos app. The shared web share panel gains a way to change a share's role, for albums only for now; Files stays as it is.
- **Schema:** one forward-only migration in `m_photos` that rewrites no row.
