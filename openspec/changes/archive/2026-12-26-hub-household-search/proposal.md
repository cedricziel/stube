## Why

A household member who remembers a trip currently has to look separately in Files and Photos in Hub. One search should open the itinerary and the photo and stop showing each when sharing ends (#1832).

## What Changes

Add Search household in Hub Settings. Use the same read as the web Launcher, with the current household and server ordering. Leave matching, ranking, offline indexing and other viewers out of scope.

## Capabilities

- `general-app` gains a shared entry point to Files and Photos.

## Impact

Hub and an additive Dart client helper only. No changes to REST GET /api/v1/search, MCP core_search, scopes or module contracts. Existing HTTP safe reads and RFC 9457 failures apply. Track same-account device evidence in [#1832](https://github.com/cedricziel/stube/issues/1832).
