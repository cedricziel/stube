# files-member-role Specification

## Purpose

Let a sharer change a household member’s direct role on a file or folder in Files without interrupting access or changing the expiry.

## Requirements

### Requirement: Change a direct member's role in Files

Files on the web and in Apple Hub SHALL let a sharer change a versioned direct household account grant in Details between Can view and Can edit. Files SHALL send only the role with the listed If-Match value and SHALL never recreate a grant during an edit.

#### Scenario: An authorized change preserves the grant

- **WHEN** a sharer changes a member's role on a folder or file
- **THEN** the panel reflects the same grant with the new role and unchanged expiry and audience, matching the authorized PATCH result
- **AND** replaying the same request with the same Idempotency-Key creates no grant

#### Scenario: No permission

- **WHEN** the caller lacks share permission
- **THEN** neither host lists grants or offers edits and an unauthorized change through PATCH fails with 403 urn:stube:problem:forbidden

#### Scenario: A conflicting change or removal

- **WHEN** PATCH returns 412 urn:stube:problem:precondition-failed or 404 urn:stube:problem:not-found
- **THEN** the panel explains the conflict and reloads without retrying the edit

#### Scenario: Other rows

- **WHEN** an authorized sharer sees groups, household grants, links, unknown roles or grants without a version or identifiable member
- **THEN** those rows offer no role change
