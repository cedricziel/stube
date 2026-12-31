# The backup ledger runs off the UI thread

## Why

Someone who backs up their photos and keeps using the app gets a frozen screen: every ledger commit runs on the UI isolate and waits there for the disk. A 100-photo backup made 806 commits, and on a loaded Linux box with the ledger on disk the longest stall was seconds.

## What Changes

- The backup ledger's SQLite runs on a background isolate, one per open ledger, through drift's isolate support.
- Unchanged: opening an existing ledger never creates one, the journal and synchronous modes, one commit per step, the lock waits, and everything a person sees.

Not in this change: batching commits, a shared or long-lived database isolate, and the import queue's database.

## Capabilities

### New Capabilities

- `photos-backup-ledger`: where the ledger's database work runs, and when its file is free again.

## Impact

`clients/apps/photos/lib/backup/` only. Opening a ledger starts an isolate, and each statement costs a message to it and back.
