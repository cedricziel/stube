# Shared albums: mark what is new

## Why

When somebody adds photos to a shared album, the others find out only by opening each album and looking.

**Who benefits:** everyone who shares an album. **Smallest usable outcome:** an album says "New" until it was opened, and then how many photos others added since. **Proof:** member A adds two photos to an album shared with B; B's album list says "2 new", and nothing after B opened the album.

## What Changes

- The server keeps, per person and album, when the person last looked, in the household's own tables.
- The album list says whether a shared album was never opened and how many photos others added since, up to "99+".
- An app or web page marks an album seen once it showed its photos.
- The marker follows the person across devices. Nobody else learns whether they looked.

This is a module change in Photos; the core needs nothing.

## Non-goals

- Push, email or app icon badges.
- Telling the owner or anyone else who has looked.
- An MCP tool that marks an album seen: an agent reading an album is not the person looking at it.

## Impact

One schema-only migration (rollback: drop `m_photos.album_visits`). Every album already shared says "New" once after the update, because there is nothing to fill in from.
