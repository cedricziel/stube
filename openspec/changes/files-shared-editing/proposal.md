# Edit one household document together

## Why

Two people revising a trip plan by email can each finish with a different
“final” attachment. Would editing together solve a recurring problem that
taking turns on a shared file leaves unsolved? [#1618](https://github.com/cedricziel/stube/issues/1618)
poses that question. Household demand remains unconfirmed.

## What Changes

This P2 discovery proposal defines a future demonstration. Two signed-in
household members open one managed Home document from Files in an integrated
office editor. Both see their contributions after reopening. The Home owner
can undo an accidental overwrite, then remove the other editor's access
while the document is still open.

Keep implementation and deployment on hold until both the
[history demonstration](../files-version-history/proposal.md) and evidence
of recurring demand meet the [decision criteria](design.md). Keep the issue
open until the full demonstration passes.

## Capabilities

### New Capabilities

- `files-shared-editing` describes the proposed two-person acceptance scenarios.

### Modified Capabilities

None. The proposal relies on existing sharing rules and the planned
one-version history limit.

## Impact

Files owns the document. This proposal changes no core or module runtime,
REST endpoints, MCP tools or resources. It uses OpenDocument Text (ODT)
as a candidate portable example and RFC 9110 preconditions for stale saves.
It selects no editor, protocol or compatibility layer. Guest editing,
discussion, other formats, offline merging and longer history are out of scope.
