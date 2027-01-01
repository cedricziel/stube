# Spec Delta

## Purpose

Lets household members share objects with accounts, groups, the whole household or people without accounts, change and revoke those shares, and manage the groups they share with, over REST and MCP alike.

## ADDED Requirements

### Requirement: Share an object with a role

`POST /api/v1/shares` with `object`, `subject` and `role` SHALL grant the role by writing one tuple and SHALL return 201 with the share (`id`, `object`, `subject`, `role`, `expires_at`, `created_by`). `subject` SHALL be an account, `stube:core:group:<id>`, or `stube:core:household:<id>` with `audience` `members` (owner, admin, member) or `everyone` (all roles).

#### Scenario: Share with an account

- **WHEN** account X, who holds `share` and `edit` on folder F, shares F with account Y as `editor`
- **THEN** the response is 201 and a check of `edit` on F for Y returns true

#### Scenario: Share with the whole household

- **WHEN** account X shares album A with `stube:core:household:H` and `audience` `members` as `viewer`
- **THEN** every `member`, `admin` and `owner` of H can view A and guests cannot

#### Scenario: Sharer cannot see the object

- **WHEN** account X without `view` on folder F posts a share for F
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Object does not exist

- **WHEN** a household admin posts a share for a folder ID that does not exist
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried share with the same Idempotency-Key

- **WHEN** account X repeats the same share request with the same `Idempotency-Key`
- **THEN** the second response equals the first, one tuple exists and one audit entry is recorded

### Requirement: Share subjects belong to the household

An account subject SHALL be a current member of the household and a group subject SHALL be a group of the household; otherwise the request SHALL fail with 400 `urn:stube:problem:validation`.

#### Scenario: Pre-granting a non-member

- **WHEN** account X shares folder F with account Q, who is not a member of the household
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/subject` and no tuple is written

### Requirement: Roles are module-declared

The `role` SHALL be one of the share roles the object's type declares; each share role names a relation and the permission it implies.

#### Scenario: Unknown role

- **WHEN** account X shares folder F with role `superuser`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/role`

### Requirement: Link-only share roles

A module MAY declare a share role that only a share link may hold. Its relation SHALL accept links and nothing else. Every way of creating or changing a share SHALL refuse it for an account, a group, a household and a guest with 400 `urn:stube:problem:validation` pointing at `/role`, and no tuple write SHALL give its relation to anything but a link. Other roles SHALL behave as before.

#### Scenario: Direct share with a link-only role

- **WHEN** account X shares an object with member Y, or with the household, using a link-only role
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/role` and no tuple is written

#### Scenario: Existing share changed to a link-only role

- **WHEN** account X changes member Y's share to a link-only role
- **THEN** the response is 400 and the share keeps its role

#### Scenario: Link with a link-only role

- **WHEN** account X creates a share link with a link-only role
- **THEN** the link is created

### Requirement: Sharing cannot escalate

Creating or changing a share or share link SHALL require the `share` permission on the object and the permission the role implies.

#### Scenario: Viewer with share right grants editor

- **WHEN** account X holds `share` and `view` but not `edit` on folder F and shares F with Y as `editor`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no tuple is written

#### Scenario: Viewer without share right

- **WHEN** account X holds only `view` on folder F and shares F with Y as `viewer`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: One role per subject and object

Sharing an object with a subject that already holds a share role on it SHALL replace the existing role and keep the share `id`.

#### Scenario: Promote viewer to editor

- **WHEN** Y holds `viewer` on F and X shares F with Y as `editor`
- **THEN** Y holds only `editor` on F, the share `id` is unchanged, and the audit log shows the `viewer` removal and the `editor` addition

### Requirement: Change a share that exists

`PATCH /api/v1/shares/{id}` SHALL change the `role`, `expires_at` or, for a share with the household, `audience` of that share and SHALL return 200 with it. What the request leaves out SHALL stay as it is; `expires_at` `null` SHALL make the share permanent. The share SHALL keep its id, creation time and creator. A change SHALL need the same permissions as sharing and SHALL never create a share.

#### Scenario: Change the role

- **WHEN** Y holds `viewer` on F until a date, and X changes the share to `editor` with the `etag` X read
- **THEN** the response is 200, Y holds only `editor` on F until the same date, the share `id` is unchanged and one `dev.stube.core.share.updated` event is written

#### Scenario: The share was removed meanwhile

- **WHEN** X reads the share of F with Y, another device of X removes it, and X changes the share's role
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and Y has no access to F

#### Scenario: Change without the right to share

- **WHEN** account Y, who may view F but not share it, changes the role of a share on F, or X changes it to a role whose permission X does not hold
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the share is unchanged

#### Scenario: Another household's share

- **WHEN** an account of household B changes a share of household A
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the share is unchanged

#### Scenario: The new audience has a share of its own

- **WHEN** F is shared with the household as `members` and as `everyone`, and X changes the audience of one share to that of the other
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and both shares are unchanged

### Requirement: A change names the version it was read with

Every returned share SHALL carry an `etag` that differs whenever its role, audience or expiry does. A change SHALL carry it in `If-Match`.

#### Scenario: The share was changed meanwhile

- **WHEN** X changes a share with an `etag` read before another change to it, or without `If-Match`
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed` and the share stays as the other change left it

### Requirement: Share panel changes a share in place

The web share panel SHALL change the role of a share listed with an `etag` through `PATCH /api/v1/shares/{id}`. For a share listed without one, which an older server returns, it SHALL share again with the same subject, audience and expiry.

#### Scenario: The person was removed while the panel was open

- **WHEN** X's panel lists Y, another device of X removes Y, and X picks another role for Y in the panel
- **THEN** the panel says that Y's access was removed, reads the list again without Y, and Y has no access

#### Scenario: Somebody else changed the share first

- **WHEN** X picks a role for Y after another manager changed Y's share
- **THEN** the panel says so and shows the role the other manager set

### Requirement: Share panel marks the link just made

The web share panel SHALL mark the newest link in its list as just made for as long as it shows that link's address.

#### Scenario: Another link exists already

- **WHEN** X makes a second link for F in the panel
- **THEN** only the second link is marked as just made, and after a third one only the third

### Requirement: Shares may expire

A share request MAY include `expires_at` in the future; the grant SHALL stop at that time. A request without `expires_at` SHALL make the share permanent.

#### Scenario: Expiry in the past

- **WHEN** account X shares F with `expires_at` one minute ago
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/expires_at`

### Requirement: List shares of an object

`GET /api/v1/shares?object=<id>` SHALL return the object's direct shares, cursor-paginated with sealed cursors, to callers holding `share` on the object.

#### Scenario: Owner lists shares

- **WHEN** account X with `share` on F lists shares of F, which is shared with Y and group Family
- **THEN** the response is 200 with two items

#### Scenario: Viewer cannot list

- **WHEN** account Y with `view` but not `share` on F lists shares of F
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: List shares with me

`GET /api/v1/shares?subject=me` SHALL return the shares naming the caller, a group the caller belongs to, or a household audience the caller belongs to, cursor-paginated, omitting objects of modules disabled for the household.

#### Scenario: Shared via group

- **WHEN** folder F is shared with group Family and account X is a Family member
- **THEN** X's `subject=me` listing contains the share of F

#### Scenario: Other members' direct shares are not listed

- **WHEN** folder G is shared only with account Y
- **THEN** account X's `subject=me` listing does not contain G

### Requirement: Revoke a share

`DELETE /api/v1/shares/{id}` SHALL delete the share, with whatever role it has by then, and return 204, for callers holding `share` on the object or named directly as the share's subject. It SHALL accept only share-role tuples whose subject is not a share link, and treat any other ID as not found.

#### Scenario: Recipient leaves a share

- **WHEN** account Y deletes a share that names Y on folder F
- **THEN** the response is 204 and Y can no longer view F

#### Scenario: Unrelated member revokes

- **WHEN** account Z, who cannot view F, deletes a share on F
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Revoked while its role changes

- **WHEN** account X deletes the share of F with Y while another request changes its role
- **THEN** the response is 204 and Y has no access to F

#### Scenario: Structural tuple is not a share

- **WHEN** account X, who holds `share` on folder F, sends `DELETE /api/v1/shares/{id}` with the ID of F's `parent` or `owner` tuple
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the tuple remains

#### Scenario: Retried revoke with the same Idempotency-Key

- **WHEN** account X repeats a successful revoke with the same `Idempotency-Key`
- **THEN** the replayed response is 204 and no further audit entry is recorded

### Requirement: Create a share link

`POST /api/v1/share-links` with `object`, `role`, optional `expires_at` (default 7 days, at most 365 days ahead) and optional `password` SHALL create a link, grant the role to its `core/link` subject, and return 201 with `id` (`stube:core:link:<uuid>`), `url` and `token`. The URL SHALL carry the token only in its fragment.

#### Scenario: Link created

- **WHEN** account X with `share` and `view` on album A creates a `viewer` link
- **THEN** the response is 201 with a token of at least 256 bits of entropy, a `url` of the form `<public_url>/s/#<token>` and `expires_at` seven days ahead

#### Scenario: Link without share right

- **WHEN** account Y with only `view` on album A creates a link
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried link creation with the same Idempotency-Key

- **WHEN** account X repeats a link creation with the same `Idempotency-Key`
- **THEN** the replayed response carries the same link `id` and `token` and only one link exists

### Requirement: Link tokens are stored hashed

The server SHALL store only a hash of a link token; no later response other than an idempotent replay of the creating request SHALL return the token.

#### Scenario: Listing links hides tokens

- **WHEN** account X lists links of album A with `GET /api/v1/share-links?object=<A>`
- **THEN** each item has `id`, `role`, `expires_at`, `has_password`, `created_by` and no `token`

### Requirement: List share links

`GET /api/v1/share-links?object=<id>` SHALL list the object's live links to callers holding `share` on it; with `mine=true` it SHALL restrict results to links created by the caller, including across visible objects without household management. Without either filter it SHALL list every live link in the household to callers holding `manage` on the household.

#### Scenario: Admin oversees all links

- **WHEN** a household admin calls `GET /api/v1/share-links`
- **THEN** the response is 200 listing every unexpired, unrevoked link in the household, each with `object` and `created_by`

A link whose object no longer resolves for the caller SHALL be left out of every listing except the `mine=true` one, because the link stays live and its maker has to be able to end it. There the row SHALL name the object only by its ID and type, titled "Unavailable folder" or "Unavailable item".

#### Scenario: The maker lost sight of the object

- **WHEN** the object of a member's link is in the trash or no longer visible to them, and they list with `mine=true`
- **THEN** the link is listed without a title, name or address of the object, and they can revoke it

#### Scenario: Member lists household links

- **WHEN** a household `member` calls `GET /api/v1/share-links` without `object` or `mine=true`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Redeem a share link

`POST /api/v1/share-links/redeem` with a valid `token` (and `password` when set) SHALL require no authentication and SHALL return an access token valid for at most 10 minutes, bound to the link's household, whose principal is the link, with scope `<module>:read` plus `<module>:write` only when the role implies `edit`. A link-only role implying `submit` is the exception. It SHALL receive only `<module>:submit` and a relative submission URL.

#### Scenario: Redeem and read

- **WHEN** an anonymous client redeems a valid `viewer` link to album A and reads A with the returned token
- **THEN** the read succeeds and the token's scope is `photos:read` only

#### Scenario: Expired, revoked or unknown token

- **WHEN** a client redeems an expired, revoked or nonexistent token
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` in each case

#### Scenario: Idempotency-Key on anonymous redeem

- **WHEN** an anonymous client sends two redeem requests with the same `Idempotency-Key`
- **THEN** the header is ignored and each request is redeemed independently

### Requirement: Link state lookup for token verification
The system SHALL let the token verifier look up a link by ID and return its household, whether it is revoked, its expiry and the scopes its role grants, reading current state on every call; an unknown ID SHALL yield no state.

#### Scenario: Lookup of a live link
- **WHEN** the verifier looks up an unexpired, unrevoked `viewer` link to album A
- **THEN** it receives the link's household, `revoked` false, the link's expiry and scopes `photos:read`

#### Scenario: Lookup after revocation
- **WHEN** a link is revoked and the verifier looks it up in the next request
- **THEN** it receives `revoked` true and the request is answered 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Lookup of an unknown link
- **WHEN** the verifier looks up a link ID that does not exist
- **THEN** it receives no state

### Requirement: Password-protected links

A link with a password SHALL redeem only with the correct password. Only a password sent to such a link SHALL count as an attempt. At most 5 wrong passwords SHALL be verified within 15 minutes, even when they arrive at once, unless a correct one clears them; after that the link SHALL refuse further attempts for the rest of the window. While only running verifications stand in the way, an attempt SHALL wait for them up to 5 seconds.

#### Scenario: Many people open a link without a password

- **WHEN** 20 redeem requests for one link without a password arrive at the same time
- **THEN** all of them redeem

#### Scenario: Opening without a password

- **WHEN** a password-protected link is opened more than 5 times without a password and then with the correct one
- **THEN** it redeems

#### Scenario: A locked link after the window

- **WHEN** a link locked by wrong passwords is opened without a password after the window has ended
- **THEN** it asks for the password, and the correct one redeems
- **AND** the same opening inside the window returns 429 and does not extend it

#### Scenario: Missing or wrong password

- **WHEN** a client redeems a password-protected link without or with a wrong password
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`, `password_required: true` and a `WWW-Authenticate` header

#### Scenario: Concurrent guessing

- **WHEN** 20 wrong-password redeem requests for one link arrive at the same time
- **THEN** at most 5 are verified and the rest receive 429 with problem type `urn:stube:problem:rate-limited` and a `Retry-After` header

#### Scenario: Many people open a link with its password

- **WHEN** 10 redeem requests with the correct password arrive for one link at the same time
- **THEN** all of them redeem

#### Scenario: A visitor leaves during the check

- **WHEN** a client with the correct password disconnects before the answer
- **THEN** its attempt no longer counts

### Requirement: Link access stays on its object

A link principal SHALL hold only what its role grants on the linked object and its declared descendants, SHALL NOT be able to share, list subjects, create links or open event streams, and SHALL lose access as soon as the link expires or is revoked, even with an unexpired access token.

#### Scenario: Sibling object

- **WHEN** a link to folder F is used to read sibling folder G
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Revoked while token still valid

- **WHEN** a link is revoked and its 10-minute access token is used one minute later
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: Revoke a share link

`DELETE /api/v1/share-links/{id}` SHALL mark the link revoked, delete its tuple and return 204, for callers holding `share` on the linked object or who created the link.

#### Scenario: Member without rights revokes

- **WHEN** account Z, who can view album A but lacks `share` and did not create the link, deletes it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Caller cannot see the object

- **WHEN** account Q, who cannot view album A and did not create the link, deletes it
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried link revoke with the same Idempotency-Key

- **WHEN** account X repeats a successful link revoke with the same `Idempotency-Key`
- **THEN** the replayed response is 204

### Requirement: Create, rename and delete groups

Callers with `manage_groups` on the household SHALL create (`POST /api/v1/groups`), rename (`PATCH /api/v1/groups/{id}`) and delete (`DELETE /api/v1/groups/{id}`) groups; callers with `view` on a group SHALL read it. Deleting a group SHALL delete every tuple naming it.

#### Scenario: Admin creates a group

- **WHEN** a household admin posts `{ "name": "Family" }` to `/api/v1/groups`
- **THEN** the response is 201 with the group's global ID and the admin is its `manager`

#### Scenario: Member cannot create a group

- **WHEN** a household `member` posts to `/api/v1/groups`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Non-member reads a group

- **WHEN** a household `guest` who is not in group Family gets `/api/v1/groups/{Family}`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Deleted group's shares vanish

- **WHEN** an admin deletes group Family, which held `viewer` on folder F
- **THEN** no tuple names Family and its former members lose `view` on F unless granted otherwise

#### Scenario: Retried group creation with the same Idempotency-Key

- **WHEN** a household admin repeats a group creation with the same `Idempotency-Key`
- **THEN** the replayed response carries the same group ID and one group exists

#### Scenario: Retried rename and delete with the same Idempotency-Key

- **WHEN** a household admin repeats a rename and then a delete of group Family, each with its own `Idempotency-Key`
- **THEN** each replayed response equals the first and the group was renamed once and deleted once

### Requirement: Manage group members

Callers with `manage` on a group SHALL add (`PUT /api/v1/groups/{id}/members/{member_id}`) and remove (`DELETE` on the same path) members, where `member_id` is an account of the household or another group of the household.

#### Scenario: Nest a group

- **WHEN** a manager of group Family puts `stube:core:group:Kids` as a member
- **THEN** the response is 204 and members of Kids can view objects shared with Family

#### Scenario: Add a non-member account

- **WHEN** a group manager puts an account that is not a household member
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Member without manage adds someone

- **WHEN** account Y, a plain member of group Family, puts account Z into Family
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried member add and remove with the same Idempotency-Key

- **WHEN** a group manager repeats an add and later a remove of the same member, each with its own `Idempotency-Key`
- **THEN** each replayed response equals the first and one audit entry exists per operation

### Requirement: Sharing changes emit CloudEvents

Creating, changing or deleting a share, creating or revoking a link, and creating, renaming or deleting a group SHALL each write one CloudEvent (`dev.stube.core.share.created|updated|deleted`, `dev.stube.core.link.created|deleted`, `dev.stube.core.group.created|updated|deleted`) in the same transaction; no event SHALL contain a link token.

#### Scenario: Share event committed with the share

- **WHEN** account X shares folder F with Y as `viewer` and the request commits
- **THEN** one `dev.stube.core.share.created` event with subject `stube:core:share:<id>` and household H is delivered after commit

#### Scenario: Denied share emits nothing

- **WHEN** account Y without `share` on F attempts to share F and receives 403
- **THEN** no share event is written

### Requirement: Sharing over MCP matches REST

The MCP tools `core_share`, `core_update_share`, `core_unshare`, `core_list_shares` and `core_revoke_share_link` SHALL call the same service functions as the REST endpoints and return the same results and errors for the same principal.

For Files account grants, `core_share` is create-only. It SHALL return 409 `urn:stube:problem:conflict` if POST would replace or reuse an existing grant, including one with an expiry.

#### Scenario: Same shares on both paths

- **WHEN** account X lists shares of folder F over REST and with `core_list_shares`
- **THEN** both return the same items

#### Scenario: Denied over MCP

- **WHEN** an agent acting for account Y, who lacks `share` on F, calls `core_share` on F
- **THEN** the tool returns an error result with problem type `urn:stube:problem:forbidden`, as REST returns 403

### Requirement: Share tools take files, folders and added calendars

The share tools SHALL accept files, folders and added calendars. For an added calendar the subject can also be the caller's household with the audience `members`. For any other object or subject they SHALL return 400 `urn:stube:problem:validation` before anyone is asked. `core_unshare` says for an account what it can still do. For the household it says only that the share ended.

#### Scenario: Subject that an object cannot have

- **WHEN** an agent calls `core_share` with an album, with a file and the household, or with a calendar and a group, a link, `everyone` or the household without an audience
- **THEN** the tool returns an error result with problem type `urn:stube:problem:validation`, nobody is asked and nothing is written

### Requirement: Exposing tools require confirmation

`core_share`, `core_update_share`, `core_unshare` and `core_revoke_share_link` SHALL be annotated destructive, SHALL require an `idempotency_key` and user confirmation, and SHALL NOT place user-controlled text in the confirmation message, except the name of a person who gains access as described below. Confirmation protects honest clients from model mistakes, not against a malicious client.

#### Scenario: Stop guest access without revealing the link

- **WHEN** an approved agent with `core:write` and write scope for the linked module calls `core_revoke_share_link` with the global link ID and an idempotency key
- **THEN** the host asks for confirmation of each new revocation even with unattended writes enabled, naming only the link ID, and the REST service checks creator or share authority before revocation or replay
- **AND** success returns only `{"revoked":true}` and a retry does not repeat the audit entry

#### Scenario: Revocation stays within approved modules

- **WHEN** either the agent token or the current app approval lacks write scope for the linked module, even on a retry
- **THEN** the call fails without changing guest access

#### Scenario: A private link and its bearer stay private

- **WHEN** a non-creator without object visibility or module write scope attempts revocation
- **THEN** a private link and an unknown link both return not found
- **AND** submitting a guest URL instead of a link ID fails validation without echoing the submitted URL

#### Scenario: Share awaits confirmation

- **WHEN** an agent calls `core_share` on album A
- **THEN** no share exists until the user confirms, and the confirmation names the object by global ID, not by title

#### Scenario: The module says what a share gives

- **WHEN** an agent with write scope for the object's module calls `core_share`, or `core_update_share` with a larger role, and that module answers what can be seen or changed after it
- **THEN** the confirmation opens with that answer, in fixed words without a title, then says the role and the object by global ID, and ends with who gains access: "everyone in the household except guests", or the account's ID and after it the person's name in quotes, cut to 60 characters and without quotes, line breaks, control or direction characters of its own
- **AND** the module is not asked when the agent lacks its write scope, and the confirmation then tells nothing about the object

#### Scenario: The module says nothing

- **WHEN** the object's module gives no answer, as for every file and folder, or nobody gains anything because a share ends or its role gets smaller
- **THEN** the confirmation names only IDs and roles, byte for byte as without this rule, and no call is refused for it

#### Scenario: Missing idempotency key

- **WHEN** an agent calls `core_share` without `idempotency_key`
- **THEN** the tool returns an error result with problem type `urn:stube:problem:validation`

#### Scenario: Retried share with the same key

- **WHEN** an agent calls `core_share` on album A twice with the same `idempotency_key` and the same arguments, confirming the first call
- **THEN** one share exists and the second call returns the same result as the first

### Requirement: Share links are created over REST only

The system SHALL NOT offer an MCP tool that creates a share link, and SHALL NOT return a share-link token or link URL in any MCP result. A share-link token is an anonymous bearer that reaches household data from outside the household, and user confirmation cannot stop a malicious MCP client from keeping it. Share links SHALL be created only with `POST /api/v1/share-links`.

#### Scenario: No link-creation tool

- **WHEN** an agent acting for account X, who holds `share` on album A, lists tools
- **THEN** no tool creates a share link

#### Scenario: Calling the tool name fails

- **WHEN** an agent calls a tool named `core_create_share_link` on album A
- **THEN** the call fails with JSON-RPC error `-32602` as for any unknown tool, and no link exists

#### Scenario: Denied account gets the same answer

- **WHEN** an agent acting for account Y, who lacks `share` on album A, calls `core_create_share_link` on A
- **THEN** the call fails with JSON-RPC error `-32602`, the same as for account X, so the response reveals nothing about Y's rights

#### Scenario: REST still creates links

- **WHEN** account X calls `POST /api/v1/share-links` on album A with an `Idempotency-Key`
- **THEN** the response is 201 with the token, as before
