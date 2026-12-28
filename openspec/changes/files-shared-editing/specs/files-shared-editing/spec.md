## Purpose

Define the future household demonstration for editing one shared document safely in Files. These scenarios remain unproven.

## ADDED Requirements

### Requirement: Keep both contributions in one file

Two household members with view and edit rights SHALL be able to work concurrently on one managed Home document through an integrated office editor and reopen the saved result in Files.

#### Scenario: Plan a trip together

- **GIVEN** the Home owner grants a second member edit access only to a synthetic trip plan
- **WHEN** both open it from Files in separate browsers and the owner adds “Train at 9” while the member adds “Bring maps” in a different paragraph
- **THEN** each sees both edits before closing the editor
- **AND** after saving and closing both sessions, each reopens the same file and sees both lines exactly once
- **AND** a fresh download opens with both lines in a compatible desktop editor

#### Scenario: Opening the editor cannot grant access

- **WHEN** a viewer attempts to edit, or an unshared member or another household attempts to open or save the plan using a copied address
- **THEN** the viewer cannot change the file and strangers receive no document data or editing access
- **AND** authenticated Files requests without object access return 404 `urn:stube:problem:not-found` and leave contents and history unchanged

### Requirement: Recover the joint save

The Home owner with current view and edit rights SHALL be able to reverse one distinct overwrite without changing the file identity or grants.

#### Scenario: Undo an accidental replacement

- **WHEN** the owner replaces the jointly saved plan with a blank document in one save and confirms restoration after seeing who will see it
- **THEN** both members reopen the same plan with both lines intact and the owner can still recover the blank version
- **AND** a delayed save based on the displaced blank version fails with 412 `urn:stube:problem:precondition-failed` and preserves both versions

#### Scenario: Editing does not include history

- **WHEN** the shared editor, an owner who lost edit rights or a member of another household lists history or attempts restoration
- **THEN** authenticated requests with operation scopes return 404 `urn:stube:problem:not-found` without revealing versions or changing either copy

### Requirement: End access during editing

Removing the member's sole grant SHALL stop further reads, live updates and writes through existing and new sessions as soon as revocation commits.

#### Scenario: Revoke while an edit is pending

- **GIVEN** the member has an open editor and a save queued but uncommitted
- **WHEN** the owner revokes the grant and adds “New meeting point”
- **THEN** the member sees that access ended, receives no new line and cannot resume through refresh, reconnect or the old address
- **AND** neither the queued save nor a fresh edit lands, even after retry, and the owner reopens the plan with the new line intact
- **AND** authenticated Files reads and writes by the former editor return 404 `urn:stube:problem:not-found` without disclosing history

#### Scenario: An unrelated member cannot cancel the share

- **WHEN** an unrelated member without sharing authority tries to revoke the editor's grant
- **THEN** the request returns 404 `urn:stube:problem:not-found` and both participants retain access

#### Scenario: Retry after a lost response

- **WHEN** an authorized caller repeats a successful share, save, restore or revocation with the same Idempotency-Key and request
- **THEN** each operation returns its original result without duplicating a grant, advancing history again, reversing a restore or reinstating access
- **AND** for equivalent initial states and actors, corresponding REST and MCP operations agree on contents, history, grants and denials
