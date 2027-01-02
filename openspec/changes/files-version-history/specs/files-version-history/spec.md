## Purpose

Let a household member recover the previous contents of a file in their own Home after an accidental overwrite.

## ADDED Requirements

### Requirement: Keep the last distinct contents

Files SHALL retain exactly the most recent displaced contents of each managed Home file, other than a Markdown note (see `files-note-versions`), after successful replacement through any supported writer. The Home owner with current view and edit rights SHALL see the replacement time, size and one-version limit in file details.

#### Scenario: An editor overwrites the budget

- **WHEN** an authorized editor saves B over A, saves B again, then renames the file
- **THEN** the Home owner finds A as the sole previous version even after storage cleanup
- **AND** Files, REST and MCP agree on the available version

#### Scenario: Another save

- **WHEN** the owner replaces B with C
- **THEN** only B is recoverable and permanent deletion removes that history too

#### Scenario: Storage is full

- **WHEN** a replacement cannot fit within quota
- **THEN** it fails with 507 `urn:stube:problem:insufficient-storage` and both copies remain unchanged
- **AND** the window says which storage the problem's `scope` names, what to do, and that nothing was changed

#### Scenario: History stays private

- **WHEN** a share recipient including an editor, a link visitor, another household or an owner who lost access requests history or restore
- **THEN** REST and MCP disclose no version information and make no change, returning 404 `urn:stube:problem:not-found` for an authenticated request with the operation scopes

#### Scenario: An interrupted private import is unpublished

- **WHEN** a private Home creation has committed its reference but has not published the file
- **THEN** history, restore and undo return 404 without publishing the file or retaining a save
- **AND** only the original authorized creation retry can publish it

### Requirement: Restore without losing a newer save

Files SHALL offer confirmation explaining that current recipients will see the restored bytes. Restore SHALL require the selected version and current content tag, preserve the file identity and permissions, and make the displaced contents recoverable.

#### Scenario: Undo an overwrite

- **WHEN** the owner confirms restoring A over B
- **THEN** current readers see A at the same path and the owner can restore B
- **AND** REST and MCP produce equivalent file contents, history and permissions from equivalent starting states

#### Scenario: Retry after a lost response

- **WHEN** the authorized owner repeats the same restore with the same Idempotency-Key
- **THEN** the original success is replayed and the previous version is still B

#### Scenario: A newer edit arrived

- **WHEN** another save changes the file between selection and confirmation
- **THEN** restore fails with 412 `urn:stube:problem:precondition-failed`, preserves the newer save and asks the owner to refresh

#### Scenario: Access revoked while confirming

- **WHEN** the owner loses edit rights before confirming a previously listed version
- **THEN** restore returns 404 `urn:stube:problem:not-found` and leaves both versions intact

### Requirement: Keep private claims with the owner

The blob service SHALL retain a source reference for a module only with the writer’s view permission and the beneficiary’s live own and view permissions. It SHALL charge the beneficiary under normal quota and return the source metadata within the transaction.

#### Scenario: An editor cannot renew the owner's claim

- **WHEN** a shared editor replaces a Home file and later loses access
- **THEN** its history reference lets only the Home account renew a claim
- **AND** a missing reference or either denied permission yields the same not-found error without a charge
