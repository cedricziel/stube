# Spec Delta

## Purpose

Defines how Stube stores who-relates-to-what as relationship tuples, how core and modules declare object types, relations and permissions, and how tuple changes are written, cleaned up and audited.

## ADDED Requirements

### Requirement: Tuples are household-scoped

The system SHALL store every relationship tuple with the household it belongs to and SHALL make a tuple invisible to, and without effect on, requests acting in any other household.

#### Scenario: Tuple in another household has no effect

- **WHEN** household A holds a tuple granting account X `editor` on folder F, and X sends a check for `edit` on F with a token bound to household B
- **THEN** the check returns false

#### Scenario: Database session without household sees no tuples

- **WHEN** a household-scoped transaction for no household selects from the tuple table
- **THEN** it reads zero rows

### Requirement: Objects and subjects are addressed by global ID

The system SHALL accept objects and subjects only as global IDs (`stube:<module>:<type>:<uuidv7>`), mapping each to object type `<module>/<type>` and its UUID, and SHALL reject malformed IDs.

#### Scenario: Malformed object ID is rejected

- **WHEN** a client sends `POST /api/v1/authz/check` with object `files-folder-123`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/object`

### Requirement: Modules declare object types as data

A module SHALL declare its object types as contributions, each with relations (and the subject types each relation accepts), permissions (unions of terms), one visibility permission and its share roles. Type names SHALL be namespaced by the contributing module id; only the core may declare `core/*` types.

#### Scenario: Module type is namespaced

- **WHEN** module `files` declares a type `folder`
- **THEN** the type is registered as `files/folder` and checks on `stube:files:folder:<uuid>` use it

#### Scenario: Module may not declare core types

- **WHEN** module `files` declares a type named `core/household`
- **THEN** server startup fails naming module `files` and the type

### Requirement: Declarations are validated at startup

The server SHALL refuse to start when any declaration references an undeclared relation, permission or type, uses an arrow whose left side is not a relation, names an undeclared household permission, defines a cycle of computed usersets within one type, reuses a name for a relation and a permission, declares share roles without a `share` permission, or declares a link-only share role whose relation accepts anything but links.

#### Scenario: Arrow through a permission is rejected

- **WHEN** a type declares permission `view = parent->view` where `parent` is a permission, not a relation
- **THEN** startup fails with an error naming the type, the permission and `parent`

#### Scenario: Computed userset cycle is rejected

- **WHEN** a type declares `view = edit` and `edit = view`
- **THEN** startup fails with an error naming both permissions

#### Scenario: Unknown household permission is rejected

- **WHEN** a type declares `share = owner + household:superadmin`
- **THEN** startup fails naming `household:superadmin`

### Requirement: Tuple writes are validated

The system SHALL reject a tuple whose object type is undeclared, whose relation is a permission or undeclared, whose relation does not accept the subject type, or whose household differs from the caller's, and SHALL apply none of the tuples in that write.

#### Scenario: Write to a permission is rejected

- **WHEN** a module writes tuple `files/folder:F#view@core/account:X`, where `view` is a permission
- **THEN** the write returns a validation error and no tuple from that write is stored

#### Scenario: Disallowed subject type is rejected

- **WHEN** a module writes `files/folder:F#parent@core/account:X` and `parent` accepts only `files/folder`
- **THEN** the write returns a validation error

### Requirement: Tuple writes join the caller's transaction

The system SHALL apply tuple additions and removals in the caller's household transaction, so they commit or roll back together with the data they protect.

#### Scenario: Rolled-back transaction leaves no tuple

- **WHEN** a module creates a folder row and its `owner` tuple in one transaction and the transaction rolls back
- **THEN** neither the folder row nor the tuple exists and a later check for `edit` on the folder returns false

### Requirement: Tuple writes are idempotent

Adding an existing tuple SHALL leave one tuple and set its expiry to the value given (none meaning permanent); removing an absent tuple SHALL succeed without effect. Only an actual insert, expiry change or delete SHALL produce an audit entry.

#### Scenario: Duplicate add

- **WHEN** a module adds `files/folder:F#editor@core/account:X` twice with no expiry
- **THEN** exactly one such tuple exists and one `tuple.added` audit entry is recorded

#### Scenario: Expiry change is audited

- **WHEN** a module re-adds an existing tuple with a new expiry
- **THEN** the tuple carries the new expiry and one `tuple.updated` audit entry is recorded

### Requirement: Tuples may expire

A tuple MAY carry an expiry time; from that time on it SHALL have no effect on any check, listing or explanation.

#### Scenario: Expired grant stops working

- **WHEN** account X holds `viewer` on album A with expiry 10:00 and checks `view` on A at 10:00:01
- **THEN** the check returns false

### Requirement: Deleting an object removes its relationships

When a module removes an object's relationships in the transaction that deletes the object, the system SHALL delete every tuple naming the object as object or subject and revoke the object's share links, auditing each removal.

#### Scenario: Deleted folder leaves no shares or links

- **WHEN** folder F, shared with Y and published as a link, is deleted with its relationships removed
- **THEN** no tuple names F, F is absent from Y's shared-with-me listing, and redeeming the link returns 404 with problem type `urn:stube:problem:not-found`

### Requirement: Removed objects keep their relationships for change reporting

When an object's relationships are removed, the system SHALL retain them for 30 days, the change-log retention window, solely to answer whether a principal could view the object at the time of deletion. Retained relationships SHALL NOT affect any check, listing or explanation of live objects, and SHALL be deleted after 30 days or when the household is purged.

#### Scenario: Former viewer learns of the deletion

- **WHEN** folder F, shared with Y as `viewer`, is deleted with its relationships removed, and the change filter asks within 30 days whether Y could view F
- **THEN** the answer is true, and `/changes` lists F as destroyed for Y

#### Scenario: Never-authorized member is not told

- **WHEN** folder F, never shared with member Z, is deleted with its relationships removed, and the change filter asks whether Z could view F
- **THEN** the answer is false, and `/changes` does not list F for Z, so Z learns nothing about F

#### Scenario: Retained tuples grant nothing live

- **WHEN** folder F with a `viewer` tuple for Y is deleted with its relationships removed, and Y then checks `view` on F
- **THEN** the check returns false, and F appears in neither Y's shared-with-me listing nor an explanation

#### Scenario: Retention ends

- **WHEN** the daily prune runs 31 days after F was deleted
- **THEN** F's retained relationships are gone and the change filter answers false for Y

### Requirement: Household roles come from memberships

The type `core/household` SHALL expose relations `owner`, `admin`, `member` and `guest` from the account's current membership role, and permissions `view`, `view_members` (all roles); `edit` (owner, admin, member); `manage`, `manage_members`, `manage_join_rules`, `manage_service_accounts`, `manage_groups`, `view_audit` (owner, admin); `own`, `manage_owners`, `delete` (owner). Role relations SHALL NOT be writable.

#### Scenario: Role change takes effect without tuple writes

- **WHEN** identity changes account X's membership in household H from `member` to `guest` and commits
- **THEN** the next check of `edit` on `core/household:H` for X returns false and `view` returns true

#### Scenario: Writing a role tuple is rejected

- **WHEN** a module writes `core/household:H#admin@core/account:X`
- **THEN** the write returns a validation error

### Requirement: Household permissions apply to every object of the household

A permission term `household:<permission>` SHALL hold on any object when the principal holds that permission on the object's own household.

#### Scenario: Admin may share any folder

- **WHEN** `files/folder` declares `share = owner + parent->share + household:manage` and household admin Z holds no tuple on folder F
- **THEN** a check of `share` on F for Z returns true and for a `member` without tuples returns false

### Requirement: Leaving a household removes the account's relationships

When an account's membership is deleted, the system SHALL, in the same transaction, delete every tuple in that household whose subject is that account and revoke share links the account created, auditing each with actor `system`.

#### Scenario: Re-joined account does not regain old shares

- **WHEN** account X, who had `editor` on folder F, is removed from household H and later re-added as `member`
- **THEN** a check of `edit` on F for X returns false

#### Scenario: Removed member's links stop working

- **WHEN** account X created a share link and is removed from household H
- **THEN** redeeming that link returns 404 with problem type `urn:stube:problem:not-found`

### Requirement: A returning member owns what they owned

The system SHALL keep a removed account's `owner` tuples aside, where they grant nothing, and write them again in the transaction that makes the account a member of that household again. It SHALL drop one when its object or ownership is removed, or its account or household is deleted. No other relation SHALL be restored.

#### Scenario: Re-joined account

- **WHEN** account X, who is `owner` of folder F, is removed from household H and later added again
- **THEN** a check of `edit` on F for X returns true, and between the two it returns false

### Requirement: Groups have nested members

The type `core/group` SHALL have relation `member` accepting `core/account` and `core/group#member`, relation `manager` accepting `core/account`, and permissions `view` (member, manager, `household:manage`) and `manage` (manager, `household:manage`).

#### Scenario: Nested group membership

- **WHEN** account X is a `member` of group Kids and Kids is a `member` of group Family, and folder F grants `viewer` to `core/group:Family#member`
- **THEN** a check of `view` on F for X returns true

### Requirement: Account and link are subject types

The types `core/account` and `core/link` SHALL be declared without relations; they SHALL be usable only as tuple subjects, and no check whose object is one of them SHALL grant access.

#### Scenario: Account as object

- **WHEN** a module checks `view` on `stube:core:account:<X>`
- **THEN** the call returns an undeclared-permission error and grants nothing

### Requirement: Types of disabled or absent modules keep their tuples

Tuples of a module disabled for a household SHALL be kept and still evaluated by the core; tuples of a module not compiled in SHALL be kept but SHALL never grant access until the module's data is purged.

#### Scenario: Re-enabled module keeps its shares

- **WHEN** household H disables module `photos` and re-enables it a week later
- **THEN** every album share that existed before is effective again

#### Scenario: Purged module loses its tuples

- **WHEN** household H purges module `photos`' data
- **THEN** no tuple of a `photos/*` type written up to the purge remains in H, and the share links to those objects no longer work

#### Scenario: Photos is turned on again before the cleanup runs

- **WHEN** household H purges module `photos`' data, turns it on again and shares a new album before the cleanup runs
- **THEN** the new album's share stays

### Requirement: Permission changes are audited

Every tuple addition, expiry change or removal, share-link creation, revocation, redemption and failed redemption SHALL append an audit entry with time, household, actor (subject and client id), action, object, relation, subject and expiry, in the same transaction. Audit entries SHALL NOT be updatable, and SHALL NOT be deletable from a household-scoped request.

#### Scenario: Share creation is audited

- **WHEN** account X shares folder F with account Y as `viewer` and the request commits
- **THEN** the audit log holds one `tuple.added` entry with actor X, object F, relation `viewer`, subject Y

#### Scenario: Rolled-back write leaves no audit entry

- **WHEN** a tuple write's transaction rolls back
- **THEN** no audit entry for it exists

#### Scenario: Household request cannot delete audit rows

- **WHEN** a household-scoped transaction deletes from the audit table
- **THEN** the statement fails and every entry remains

### Requirement: Household admins read the audit log

`GET /api/v1/authz/audit` SHALL return the household's audit entries newest first, cursor-paginated with sealed cursors, optionally filtered by `object`, and only to callers with `view_audit` on the current household and scope `core:admin`.

#### Scenario: Admin reads audit for an object

- **WHEN** a household admin calls `GET /api/v1/authz/audit?object=stube:files:folder:F`
- **THEN** the response is 200 with `items` for F only, newest first, and `next_cursor`

#### Scenario: Member is denied

- **WHEN** a household `member` calls `GET /api/v1/authz/audit`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Audit entries expire after the retention period

The system SHALL delete audit entries older than `[authz] audit_retention_days` (default 365) at least once a day, and SHALL keep every younger entry.

#### Scenario: Default retention

- **WHEN** the daily prune runs with default configuration and the log holds entries 366 and 364 days old
- **THEN** the 366-day-old entry is gone and the 364-day-old entry remains

#### Scenario: Invalid retention setting

- **WHEN** `stube.toml` sets `[authz] audit_retention_days = 0`
- **THEN** server startup fails naming `authz.audit_retention_days`
