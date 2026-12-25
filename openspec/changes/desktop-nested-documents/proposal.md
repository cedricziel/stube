## Why

Two members preparing a trip offline can each save a new document in a subfolder and come home believing the other person has it. The flat Linux pilot excludes those files. Before the trial, let both laptops see both documents in the paired Home folder after they reconnect.

## What Changes

- Offer an explicit expansion of the existing Linux pairing to new documents and managed subfolders. Keep flat pairings unchanged until the member opts in.
- Report unsupported moves, deletions, links and ambiguous names. Preserve independently created drafts at the same path for comparison.
- Prove two offline creations converge with both clients running again. Keep deployment gated on file history.

## Capabilities

### New Capabilities

- `desktop-nested-documents` extends the Linux Files command with opt-in recursive discovery and creation.

## Impact

Client only, using existing Files listings, create, download and conditional replacement under RFC 9110. No new or changed REST or MCP operations, core services or module contracts. No rename, delete propagation, other platforms, external mounts or compatibility layer.
