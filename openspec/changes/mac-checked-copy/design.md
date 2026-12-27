# Design

## Context

The web exporter requires browser directory handles. Hub's offline pass filters and buffers small direct documents.

## Goals / Non-Goals

Copy ordinary files once with relative paths. No pairing, bookmarks, uploads, tables, CloudEvents or SDK changes.

## Decisions

Reuse DesktopFolder for guarded choices and authenticated reads, children for cursor checks and Blake3Hasher on reopened bytes. Use the existing user-selected sandbox entitlement and descriptor-relative exclusive creation under a fresh directory. Re-read listings to detect changes.

## Risks / Trade-offs

No atomic server snapshot. Changes after a check remain possible. A stopped or failed run can leave partial files. Report the scope and retry separately.
