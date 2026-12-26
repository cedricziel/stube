## Context

The Admin window is reserved for managers. The REST roster checks view_members for users including ordinary members.

## Goals / Non-Goals

Show household roles and usernames. Keep email, credential actions and membership changes out of Settings.

## Decisions

Reuse Members in a read-only dialog. Mount only when requested, dropping the list on close so reopening checks access again. No schema, events, disk writes or contract changes.

## Risks / Trade-offs

The route follows the current token. Limit the action to the current membership and disable it while switching.
