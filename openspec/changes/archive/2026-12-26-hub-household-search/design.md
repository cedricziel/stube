## Context

The trip parity test in photos_search.rs already exercises both transports through revocation. Hub has a hosted Files tab and a native Photos tab.

## Goals / Non-Goals

Open both from one submitted query. Add no browser fallback, server features or local matching.

## Decisions

Use the generated core search call with session authentication. Keep only the submitted query between visits in the household shell. Bind replies to the active route and request. Use the existing link parsers on a same-server address built from the result type and global ID. Never navigate to a returned URL. Reuse manifest checks, Files resolution and the native Photos viewer. No schema, events, disk writes or module ABI changes.

## Risks / Trade-offs

Access may change while looking at a list. Recheck on return, resume and explicit submission. Viewers still authorize their own reads. No continuous polling.
