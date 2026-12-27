# Shared albums: tell people about new photos

## Why

An album says "2 new" only to somebody who opens Photos and looks at the album list.

**Who benefits:** everyone who shares an album. **Smallest usable outcome:** the web desktop says once that a shared album has new photos, and opens it. **Proof:** member A adds twelve photos to an album shared with B; some minutes later B has one notice naming the album and A, and opening it shows the album.

## What Changes

- After photos appear in a shared album, Photos waits until the adding has stopped and then sends each other person who can see the album one notification.
- The notification is stored as "12 new photos". The album's name and the adder's name are read when the list is shown.
- One preference category, "New photos in shared albums", on by default, switched per person.

## Placement

A module change in Photos. It uses `ctx.notify()` from `notifications-and-outbound` slice 1 and the jobs service Photos already has. The core needs nothing else.

## Surface

No REST endpoint or MCP tool is added. Notices are listed through the core's route and tool, and marked and switched off through its routes. The web entry point is the tray. The Photos and Hub apps have no inbox yet; that is the next slice, open as `notifications-and-outbound` group 34.

## Standards

None apply beyond those of the notification service.

## Impact

No migration. Photos declares the `notify` capability and one job kind. It emits and consumes no new events. Nothing new lands on disk or in the export. Rollback: the previous binary.

## Non-goals

- Push and e-mail. They are later slices of the core service.
- A notice for removed photos, a new cover or name, or for people who only hold a link.
- Muting one album. The switch is for all shared albums.
- Saying that a person was given an album; that is the core's share notice.
