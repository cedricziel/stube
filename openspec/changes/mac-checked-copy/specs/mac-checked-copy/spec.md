# Spec Delta

## Purpose

Let Mac household members independently check an ordinary local copy of a managed Home folder.

## ADDED Requirements

### Requirement: One-time checked copy

Hub on Mac SHALL offer a destination picker for a managed direct Home folder, disclose hidden items, preserve existing copies and count only reopened files matching authorized BLAKE3 listings.

#### Scenario: Repeat an authorized export

- **WHEN** a member chooses the same destination twice
- **THEN** two independent trees include readable nested and hidden files without sending edits

#### Scenario: Incomplete copy

- **WHEN** a path is unsafe, occupied, external, unreadable, missing a hash, mismatched or a listing changes
- **THEN** the report marks the copy incomplete and identifies the affected path or scope

#### Scenario: Access ends

- **WHEN** a listing or read returns HTTP 404 with type `urn:stube:problem:not-found` or the account route expires
- **THEN** denied bytes never count and no further work continues under another account

#### Scenario: Stop a stalled copy

- **WHEN** the member leaves the route or changes accounts while a listing or download stalls
- **THEN** Hub cancels the request and releases the destination without waiting for the server, and late responses cannot write to or close a subsequent copy
