# Spec Delta

## Purpose

Defines how Stube decides whether a principal holds a permission on an object, how it lists objects and subjects, which consistency and latency guarantees hold, and how handlers turn a denial into an error.

## ADDED Requirements

### Requirement: Principals map to subjects

A check SHALL evaluate `User`, `Service` and `Agent` principals as their `core/account` subject in the token's household, and `Link` principals as their `core/link` subject. The instance-admin flag SHALL grant no permission on household objects.

#### Scenario: Agent acts as its user

- **WHEN** an MCP agent token for account X checks `view` on folder F, which X can view
- **THEN** the check returns true

#### Scenario: Instance admin without grant

- **WHEN** an instance admin who is not a member of household H checks `view` on a folder in H
- **THEN** the check returns false

#### Scenario: Token without household

- **WHEN** an instance-admin token without a household calls `POST /api/v1/authz/check`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

### Requirement: Direct relations grant

A permission term naming a relation SHALL hold when a tuple on the object with that relation names the subject directly, or names a userset (`core/group:G#member`, `core/household:H#view`, `core/household:H#edit`) the subject belongs to.

#### Scenario: Household-wide grant

- **WHEN** folder F grants `viewer` to `core/household:H#edit` and account X is a `member` of H
- **THEN** a check of `view` on F for X returns true

#### Scenario: Guest excluded from edit-audience grant

- **WHEN** folder F grants `viewer` to `core/household:H#edit` and account Y is a `guest` of H
- **THEN** a check of `view` on F for Y returns false

### Requirement: Computed usersets grant

A permission term naming another permission of the same type SHALL hold when that permission holds on the same object.

#### Scenario: Editors can view

- **WHEN** `files/folder` declares `view = viewer + edit` and account X holds `editor` on F, where `edit = editor`
- **THEN** a check of `view` on F for X returns true

### Requirement: Tuple-to-userset inheritance grants

A term `rel->perm` SHALL hold when, for any tuple on the object with relation `rel`, `perm` holds on that tuple's subject object.

#### Scenario: Inherit from parent folder

- **WHEN** folder F3 has `parent` F2, F2 has `parent` F1, and account X holds `viewer` on F1
- **THEN** a check of `view` on F3 for X returns true

#### Scenario: Sibling grant does not leak

- **WHEN** account X holds `viewer` on folder F2a and F3 has `parent` F2b
- **THEN** a check of `view` on F3 for X returns false

### Requirement: Evaluation depth is limited

Evaluation SHALL stop descending after 32 nested steps (computed userset, arrow or group nesting). A branch that hits the limit SHALL count as not granted, the check SHALL return false unless another branch grants, and the server SHALL log and count the event.

#### Scenario: Chain deeper than the limit

- **WHEN** account X holds `viewer` only on the root of a 40-folder parent chain and checks `view` on the deepest folder
- **THEN** the check returns false and the metric `stube_authz_depth_exceeded_total` increases by one

#### Scenario: Truncated walk does not poison shallower checks

- **WHEN** after that check X checks `view` on the eighth folder of the chain
- **THEN** the check returns true

### Requirement: Cycles terminate without granting

Evaluation SHALL detect a revisit of the same (object, permission) on the current path and treat that branch as not granted, so cyclic data neither loops nor grants; a result cut short by a cycle SHALL NOT be reused for another check.

#### Scenario: Group cycle

- **WHEN** group A is a `member` of group B, B is a `member` of A, and account X belongs to neither
- **THEN** a check of `view` on a folder shared with `core/group:A#member` for X returns false within the latency target

#### Scenario: Cycle cut is not cached

- **WHEN** folders A and B are each other's `parent`, B also has `parent` C, X holds `viewer` on C, and X checks `view` on B and then on A
- **THEN** both checks return true

### Requirement: Undeclared permissions fail closed

A check naming an undeclared type or permission SHALL return an error and never grant; handlers SHALL treat the error as a denial and log it.

#### Scenario: Typo in permission name

- **WHEN** a module checks `veiw` on a `files/folder`
- **THEN** the call returns an undeclared-permission error and the handler responds as for a denial

### Requirement: Read-your-writes within a transaction

A check, listing or explanation made in the same transaction as a tuple write SHALL reflect that write, including results computed earlier in the transaction.

#### Scenario: Check after grant in the same request

- **WHEN** a handler checks `view` on folder F for X (false), adds `viewer` for X on F, and checks again in the same transaction
- **THEN** the second check returns true

#### Scenario: Group change in the same request

- **WHEN** a handler adds X to group Family, which holds `viewer` on F, after a false check of `view` on F for X, and checks again in the same transaction
- **THEN** the second check returns true

### Requirement: Committed changes are never served stale

After a tuple or membership change commits, every check that starts afterwards SHALL reflect it, regardless of caching, including checks in transactions that began earlier.

#### Scenario: Revocation is immediate

- **WHEN** account X viewed folder F (result cached), then X's `viewer` tuple on F is removed and committed
- **THEN** the next check of `view` on F for X returns false

### Requirement: ACL epoch tracks visibility changes

The system SHALL increase a household's ACL epoch in every committed transaction that writes or removes a tuple able to change visibility, changes a membership, or removes an object's relationships. A tuple able to change visibility that passes its `expires_at` SHALL increase the epoch no later than the first epoch read after that instant, as deleting the tuple would; the epoch SHALL NOT wait for the prune job to delete the tuple.

#### Scenario: Share bumps the epoch

- **WHEN** account X shares folder F with Y and the request commits
- **THEN** the household's ACL epoch is greater than before

#### Scenario: Module reads the epoch for sync tokens
- **WHEN** a module reads its household's ACL epoch, account X then shares folder F with Y, and the module reads it again in a later request
- **THEN** the second value is greater, and no call lets the module read another household's epoch

#### Scenario: Unrelated write leaves the epoch

- **WHEN** a module writes a tuple on a relation that no type's visibility permission reads
- **THEN** the household's ACL epoch is unchanged

#### Scenario: Group nesting bumps the epoch

- **WHEN** account X adds group G2 as a member of group G1
- **THEN** the household's ACL epoch is greater than before

#### Scenario: Expired share bumps the epoch

- **WHEN** account X shared folder F with Y with `expires_at` T, a module read the epoch E before T, and no tuple was written or deleted since
- **THEN** the first epoch read after T returns a value greater than E, the same change deleting the tuple would cause, while the expired tuple is still stored

#### Scenario: Sync state from before the expiry is rejected

- **WHEN** Y's client holds a `/changes` state issued before T for a collection in F, and calls `/changes` with it after T
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes`, and Y's next full list of the collection omits F's objects

### Requirement: Structural relations do not move the epoch

A relation a type declares structural SHALL NOT move the epoch, even though its permissions read it: the tuple records where an object lives, not a grant on an existing object, and the owning module's change log reports the object itself.

#### Scenario: Node create and move leave the epoch

- **WHEN** a module creates a node by writing its declared structural `parent` tuple, or moves the node by swapping that tuple
- **THEN** the household's ACL epoch is unchanged, and the module's `/changes` collection reports the node as created, updated or destroyed

#### Scenario: Expiry of a non-visibility tuple leaves the epoch

- **WHEN** a tuple on a relation that no type's visibility permission reads passes its `expires_at`
- **THEN** the household's ACL epoch is unchanged

### Requirement: Batch check

The system SHALL check one permission for one principal against up to 1000 objects in one call and return a result per object, equal to individual checks.

#### Scenario: Filtering a page of rows

- **WHEN** a module batch-checks `view` for X on 50 photos, of which X can view 30
- **THEN** the result marks exactly those 30 as allowed

### Requirement: List objects

`list_objects` SHALL return the IDs of objects of one type on which the principal holds a permission through relationships, ordered by ID, in pages of at most 500 with a sealed cursor; when the principal holds the permission on every object of the type through a household permission, it SHALL instead return `all_objects: true` and no IDs.

#### Scenario: Paginate shared albums

- **WHEN** account X can view 250 albums and lists `photos/album` `view` with page size 100
- **THEN** three pages return 250 distinct IDs in ascending order with `all_objects` false and the last page has `next_cursor` null

#### Scenario: Admin holds the permission household-wide

- **WHEN** household admin Z lists `files/folder` `share`, where `share` includes `household:manage`
- **THEN** the result has `all_objects: true` and no items

#### Scenario: Nothing visible

- **WHEN** guest Y with no shares lists `files/folder` `view`
- **THEN** the result is an empty page with `all_objects` false and `next_cursor` null

#### Scenario: Cursor from another principal

- **WHEN** account Y presents a cursor issued to account X
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: List subjects

`list_subjects` SHALL return the accounts and share links holding a permission on an object, with groups, household usersets and household permission terms expanded to accounts, each listed once. A link that is revoked or expired grants nothing and SHALL NOT be listed, also while its tuple is still stored.

#### Scenario: Group expanded

- **WHEN** folder F grants `viewer` to group Family with members X and Y, and `editor` to X
- **THEN** `list_subjects(F, view)` returns X and Y once each

#### Scenario: Revoked link

- **WHEN** the creator of the only link on F has left the household, which revokes the link
- **THEN** `list_subjects(F, view)` does not return the link

### Requirement: Hidden objects are not found

A handler denying an operation SHALL respond 404 `urn:stube:problem:not-found` when the object does not exist or the caller lacks the type's visibility permission, and 403 `urn:stube:problem:forbidden` only when the caller holds visibility but not the required permission.

#### Scenario: Cannot see

- **WHEN** account X, without `view` on folder F, sends a delete for F
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, identical to a nonexistent ID

#### Scenario: Can see but not change

- **WHEN** account X, with `view` but not `delete` on folder F, sends a delete for F
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Objects of disabled modules are hidden from core endpoints

The check, sharing and share-link endpoints and MCP tools SHALL treat objects of a module disabled for the caller's household as nonexistent.

#### Scenario: Check on a disabled module's object

- **WHEN** household H disables `photos` and account X, who holds `viewer` on album A, posts a check of `view` on A
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Check endpoint for the caller

`POST /api/v1/authz/check` with `permission` and `object` SHALL return `{ "allowed": bool }` for the calling principal.

#### Scenario: Self check

- **WHEN** account X posts `{ "permission": "edit", "object": "stube:files:folder:F" }` and X can edit F
- **THEN** the response is 200 with `{ "allowed": true }`

#### Scenario: Check on an unseen object leaks nothing

- **WHEN** account X checks `view` on a folder that does not exist and on one X cannot see
- **THEN** both responses are 200 with `{ "allowed": false }`

#### Scenario: Link principal is refused

- **WHEN** a share-link token calls `POST /api/v1/authz/check`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Explain mode for household admins

With `explain: true` or a `subject` other than the caller, the check endpoint SHALL require `manage` on the current household and SHALL return the evaluation tree, evaluated with that subject's own role: per node its object, relation or permission, rewrite kind, result, granting tuple ID and any `depth_exceeded` or `cycle` marker.

#### Scenario: Admin explains a member's denial

- **WHEN** a household admin posts `{ "permission": "share", "object": "stube:files:folder:F3", "subject": "stube:core:account:X", "explain": true }` and X is a `member` without tuples on F3
- **THEN** the response is 200 with `allowed: false` and a `tree` whose `household:manage` node is false

#### Scenario: Member asks for explain

- **WHEN** a household `member` posts a check with `explain: true`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Check over MCP matches REST

The MCP tool `core_authz_check` (read-only) SHALL take the same arguments and return the same result and explanation as `POST /api/v1/authz/check` for the same principal.

#### Scenario: Same answer on both paths

- **WHEN** account X checks `edit` on folder F over REST and through `core_authz_check`
- **THEN** both return the same `allowed` value

#### Scenario: Agent of a member asks for explain

- **WHEN** an agent acting for a household `member` calls `core_authz_check` with `explain: true`
- **THEN** the tool returns an error result carrying problem type `urn:stube:problem:forbidden`

### Requirement: Check latency target

On the reference dataset (design.md, D18), `check` for a folder at depth 20 SHALL meet p99 ≤ 10 ms with the cache disabled and p99 ≤ 0.5 ms with a warm cache, for both granted and denied results.

#### Scenario: Benchmark gate

- **WHEN** the `authz-perf` CI job runs 2000 checks against the reference dataset
- **THEN** it fails if either p99 bound is exceeded
