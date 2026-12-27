# Design

## Context

The web exporter requires browser directory handles. Hub's offline pass filters and buffers small direct documents.

## Goals / Non-Goals

Copy ordinary files once with relative paths. No pairing, bookmarks, uploads, tables or CloudEvents. Optional abort triggers on DesktopFolder reads and StubeClient.getStream are additive.

## Decisions

Reuse DesktopFolder for guarded choices and authenticated reads, children for cursor checks and Blake3Hasher on reopened bytes. Use the existing user-selected sandbox entitlement and descriptor-relative exclusive creation under a fresh directory. Re-read listings to detect changes. Cancel pending network waits on route or account exit. Only the traversal unwinds the native file and directory stack, in order, even if the transport ignores cancellation.

## Risks / Trade-offs

No atomic server snapshot. Changes after a check remain possible. A stopped or failed run can leave partial files. Report the scope and retry separately.
