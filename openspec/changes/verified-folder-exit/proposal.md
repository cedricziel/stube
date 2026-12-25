# Proposal

## Why

A member ending the trial (#1603) still has Nextcloud but lacks a checked copy of this month's changes. They should be able to open their edited document, new file and backed-up phone original offline, alongside the older copy, without an administrator.

## What Changes

Offer a verified local copy of one managed folder in Files on supported desktop browsers. Repeat for Home/Photos or another trial folder. Show what failed or was excluded. Keep existing copies.

## Capabilities

### New Capabilities

- `verified-folder-exit` covers the member's local copy and read-back check.

### Modified Capabilities

None.

## Impact

Files web only. Use the File System Access API and existing authenticated Files listings and content GETs. No REST or MCP changes, core addition, Nextcloud access, sync, backup restore, import comparison, album metadata or history export.
