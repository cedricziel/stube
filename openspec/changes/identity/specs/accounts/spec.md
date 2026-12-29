# Spec Delta: accounts

## Purpose

Defines who exists on a Stube instance and how people belong to households: instance-wide accounts, household memberships with roles, invitations, service accounts, instance administrators and the first-run bootstrap.

## ADDED Requirements

### Requirement: Instance-wide accounts

The system SHALL model each person as one instance-wide account with a global ID `stube:core:account:<uuidv7>`, a unique lowercase `username`, a `display_name`, an optional `email` with an `email_verified` flag, a `status` of `active` or `disabled`, and a `kind` of `person` or `service`. Accounts are created only by bootstrap, invitation acceptance, a federated login a join rule admits, or service account creation; there is no open self-registration.

#### Scenario: Read own account

- **WHEN** an authenticated account calls `GET /api/v1/me`
- **THEN** the response is 200 with its global ID, username, display name, email, email_verified, instance_admin flag and `password_sign_in`, which says whether a password signs this account in

#### Scenario: Unauthenticated read

- **WHEN** a request without a valid bearer token calls `GET /api/v1/me`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Username already taken

- **WHEN** an account accepting an invitation chooses a username that another account already uses
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and no account is created

### Requirement: Account profile update

An account SHALL be able to change its own `display_name` and `username` through `PATCH /api/v1/me` with `If-Match`; it SHALL NOT be able to set `email_verified`, `status`, `kind` or `instance_admin` this way.

#### Scenario: Rename self

- **WHEN** an account sends `PATCH /api/v1/me` with a new display name and the current ETag
- **THEN** the response is 200 with the new display name and a new ETag

#### Scenario: Attempt to self-promote

- **WHEN** an account sends `PATCH /api/v1/me` setting `instance_admin` to true
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and the flag is unchanged

#### Scenario: Stale ETag

- **WHEN** the `If-Match` value does not match the current account version
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Retried profile update

- **WHEN** the same `PATCH /api/v1/me` is sent twice with the same `Idempotency-Key`
- **THEN** the second response repeats the first status and body and the account version advances once

### Requirement: Account deletion

An account SHALL be able to delete itself through `DELETE /api/v1/me` after step-up authentication, unless it is the last owner of any household or the last instance admin. Deletion revokes all its sessions and tokens, removes its memberships (emitting one `dev.stube.core.membership.removed` per household), and erases its credentials.

#### Scenario: Delete self

- **WHEN** an account that owns no household alone calls `DELETE /api/v1/me` with a token whose `auth_time` is within 10 minutes
- **THEN** the response is 204 and its refresh tokens, sessions and personal access tokens no longer authenticate

#### Scenario: Last owner cannot delete self

- **WHEN** the only owner of a household calls `DELETE /api/v1/me`
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` naming the household

#### Scenario: Last instance admin cannot delete self

- **WHEN** the only instance admin calls `DELETE /api/v1/me`
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

#### Scenario: Deletion leaves every household

- **WHEN** an account that belongs to households A and B deletes itself
- **THEN** one `dev.stube.core.membership.removed` event is committed for A and one for B

#### Scenario: Retried deletion

- **WHEN** `DELETE /api/v1/me` is retried with the same `Idempotency-Key` after succeeding
- **THEN** the stored 204 response is returned

### Requirement: Account data export

An account SHALL be able to export its own profile, memberships, linked upstream identities, consent grants (each with the resource it was given for) and token metadata as one JSON document from `GET /api/v1/me/export`. The export never contains credential secrets, password hashes, TOTP seeds, recovery codes or token values.

#### Scenario: Export own data

- **WHEN** an account calls `GET /api/v1/me/export`
- **THEN** the response is 200 JSON containing its profile, memberships with roles, and no secret material

#### Scenario: Export without authentication

- **WHEN** a request without a valid token calls `GET /api/v1/me/export`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: Households

A household SHALL have a global ID `stube:core:household:<uuidv7>`, a name and a status of `active` or `suspended`. The account that creates a household becomes its first `owner`. Household creation through `POST /api/v1/households` is open to instance admins, and to every account when the instance setting `identity.household_creation` is `anyone`.

#### Scenario: Instance admin creates a household

- **WHEN** an instance admin calls `POST /api/v1/households` with a name
- **THEN** the response is 201 with the new household and the caller holds the `owner` membership

#### Scenario: Ordinary account denied household creation

- **WHEN** `identity.household_creation` is `admins` and a non-admin account calls `POST /api/v1/households`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried household creation

- **WHEN** `POST /api/v1/households` is retried with the same `Idempotency-Key`
- **THEN** exactly one household exists and the second response repeats the first

### Requirement: List own households

An account SHALL be able to list the households it is a member of through `GET /api/v1/me/households`, independent of the household its token is bound to. Each item carries the household global ID, name, the caller's role and `current: true` for the household of the presented token, `false` otherwise.

#### Scenario: Member of two households

- **WHEN** an account with memberships in households A and B calls `GET /api/v1/me/households` with a token bound to A
- **THEN** the response lists A with `current: true` and B with `current: false`, each with the caller's role, and nothing about other households

#### Scenario: Unauthenticated listing

- **WHEN** the request carries no valid token
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Token without `core:read`

- **WHEN** a member calls `GET /api/v1/me/households` with a token that carries neither `core:read` nor `instance:admin`
- **THEN** the response is 403 `insufficient_scope` naming `core:read` and lists no household

#### Scenario: Generated client decodes the list

- **WHEN** a client generated from the `OpenAPI` document decodes the body of `GET /api/v1/me/households`
- **THEN** the `OpenAPI` response is `MyHouseholds` (`items`, `next_cursor`) of `MyHousehold` (`id`, `name`, `role`, `current`, all required), each item exposes those fields typed, and the documented names equal the names on the wire

### Requirement: Current session

`GET /api/v1/me/session` SHALL return exactly `{account_id, household_id, role, client_id, scopes, kind}` for the presented token. The MCP tool `core_whoami` (served by `mcp-host`) returns the same object for the same principal.

#### Scenario: Session of a household token

- **WHEN** a `member` of household H calls `GET /api/v1/me/session` with a `stube-app` token
- **THEN** the response is 200 with H's global ID, role `member`, client `stube-app`, the token's scopes and kind `user`

#### Scenario: REST and MCP parity

- **WHEN** the same account in the same household calls `GET /api/v1/me/session` and, through an MCP client, `core_whoami`
- **THEN** both return the same `account_id`, `household_id` and `role`; `client_id`, `scopes` and `kind` differ only as the two tokens differ

#### Scenario: Instance-admin token

- **WHEN** a token with only `instance:admin` calls `GET /api/v1/me/session`
- **THEN** the response is 200 with `household_id: null` and `role: null`

### Requirement: Household management

Owners SHALL be able to rename the current household (`PATCH /api/v1/household`) and delete it (`DELETE /api/v1/household`, step-up required); admins MAY rename it. Deletion sets `core.households.deleted_at`, revokes every token bound to the household and emits `dev.stube.core.household.deleted` so every data-owning crate purges its rows and blobs.

#### Scenario: Owner renames household

- **WHEN** an owner sends `PATCH /api/v1/household` with a new name and the current ETag
- **THEN** the response is 200 with the new name

#### Scenario: Member cannot rename

- **WHEN** a `member` sends `PATCH /api/v1/household`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Owner deletes household

- **WHEN** an owner with recent authentication calls `DELETE /api/v1/household`
- **THEN** the response is 204 and access tokens bound to that household are rejected with 401 `urn:stube:problem:unauthenticated`

#### Scenario: Retried rename

- **WHEN** the rename is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and the household version advances once

### Requirement: Household purge

After a household is deleted, identity SHALL delete its own household-bound rows (memberships, invitations, join rules and blocks, consent grants, refresh families, PATs, app passwords) in an instance-scope job, and SHALL hard-delete the `core.households` row only when both `[identity] household_purge_after_days` (default 30) have passed since `deleted_at` and `Events::lanes_passed` is true for its `household.deleted` event.

#### Scenario: Identity rows purged

- **WHEN** the purge job runs for a deleted household H
- **THEN** no membership, invitation, join rule, consent grant, refresh family, PAT or app password of H remains

#### Scenario: Hard delete after the grace period

- **WHEN** 30 days have passed since H's `deleted_at` and every subscriber lane has passed H's `household.deleted` event
- **THEN** the `core.households` row of H is deleted and H's global ID resolves to 404 `urn:stube:problem:not-found` everywhere

#### Scenario: Not yet due

- **WHEN** H was deleted 10 days ago
- **THEN** the `core.households` row of H still exists with `deleted_at` set

#### Scenario: Subscriber still behind

- **WHEN** 40 days have passed but one subscriber lane has not passed H's `household.deleted` event
- **THEN** the `core.households` row of H still exists

### Requirement: Membership roles

Each membership SHALL carry exactly one role: `owner`, `admin`, `member` or `guest`. Owners manage all roles; admins manage `member` and `guest` memberships only; members and guests manage none. A household SHALL always keep at least one owner.

#### Scenario: Owner promotes member to admin

- **WHEN** an owner sends `PATCH /api/v1/household/members/{account}` with role `admin`
- **THEN** the response is 200 and the member's role is `admin`

#### Scenario: Admin cannot promote to admin

- **WHEN** an admin sends `PATCH /api/v1/household/members/{account}` with role `admin` or `owner`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Last owner cannot be demoted

- **WHEN** the only owner is changed to any other role
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and the role is unchanged

#### Scenario: Unknown member

- **WHEN** a caller targets an account that is not a member of the current household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried role change

- **WHEN** the role change is retried with the same `Idempotency-Key`
- **THEN** the second response repeats the first

### Requirement: List household members

Every member of the current household, including guests, SHALL be able to list its members with global ID, display name and role through `GET /api/v1/household/members`. Email addresses SHALL be visible to owners and admins only.

#### Scenario: Member lists members

- **WHEN** a `member` calls `GET /api/v1/household/members`
- **THEN** the response is 200 with every member's global ID, display name and role and no email addresses

#### Scenario: Non-member cannot list

- **WHEN** a token bound to a household the account no longer belongs to calls `GET /api/v1/household/members`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: List former members

A household's owners SHALL be able to name those who left it or were removed, through `GET /api/v1/household/former-members`: the global ID and display name of each account that left or was removed, is not a member now and still exists. The list SHALL NOT carry a username, an email address or a date, and SHALL NOT include an account whose invitation or join was declined. Nobody but an owner reads it. It is REST only.

#### Scenario: Owner lists former members

- **WHEN** an owner calls `GET /api/v1/household/former-members` after one person left and another was removed
- **THEN** the response is 200 with the global ID and display name of both, and `next_cursor` null

#### Scenario: Not listed

- **WHEN** an account that left has since joined again or has been deleted, or a join was declined
- **THEN** that account is not in the list

#### Scenario: Only owners

- **WHEN** an `admin`, `member` or `guest` calls `GET /api/v1/household/former-members`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Leaving and removing members

A member SHALL be able to leave the current household (`DELETE /api/v1/household/members/{own id}`); owners and admins SHALL be able to remove members they may manage. Leaving or removal deletes the membership, emits `dev.stube.core.membership.removed`, immediately invalidates the account's tokens bound to that household, and deletes the account's app passwords and personal access tokens for that household. Those for other households stay.

#### Scenario: Admin removes a guest

- **WHEN** an admin calls `DELETE /api/v1/household/members/{guest}`
- **THEN** the response is 204 and the guest's next request with a token bound to that household returns 401

#### Scenario: App passwords and access tokens of a former member

- **WHEN** a member with an app password and a personal access token for each of two households leaves or is removed from one of them, and later joins it again
- **THEN** the old app password and token for that household are refused, and those for the other household still work

#### Scenario: Member cannot remove another member

- **WHEN** a `member` calls `DELETE` on another member's membership
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Last owner cannot leave

- **WHEN** the only owner tries to leave
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

#### Scenario: Retried removal

- **WHEN** the removal is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

### Requirement: Credentials belong to one membership

An app password, personal access token or device setup link stored before the account's current membership of its household began SHALL be refused, by one clock for both times. A role change does not begin a new membership.

#### Scenario: Credential stored while the member is removed

- **WHEN** an app password, access token or device setup link is stored after its member's removal, and the person joins again
- **THEN** it is refused, one made after joining works, and a later role change alters neither

### Requirement: Invitations

Owners and admins SHALL be able to create invitation links for the current household with a role they may grant, an expiry (default 7 days, maximum 30 days) and a maximum use count (default 1). The token is shown once at creation as `<public_url>/invite/<token>`; only its hash is stored.

#### Scenario: Admin invites a member

- **WHEN** an admin calls `POST /api/v1/household/invitations` with role `member`
- **THEN** the response is 201 with the invitation ID, expiry and one-time URL

#### Scenario: Admin cannot invite an owner

- **WHEN** an admin creates an invitation with role `owner` or `admin`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Guest cannot invite

- **WHEN** a `guest` calls `POST /api/v1/household/invitations`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried invitation creation

- **WHEN** the creation is retried with the same `Idempotency-Key`
- **THEN** exactly one invitation exists and the stored response, kept sealed under the master key and including the same URL, is returned

### Requirement: Invitation acceptance

An invitation SHALL be accepted at `/invite/<token>` or through `POST /api/v1/invitations/accept`. A signed-in account gains a membership with the invited role; a visitor without an account creates one by enrolling a passkey, password plus TOTP, or an allowed federated login. On the page, the account, its membership, the use of the invitation and that first method SHALL be saved in one transaction, or none of them. Expired, revoked, exhausted or unknown tokens behave identically.

#### Scenario: Closing the page leaves nothing behind

- **WHEN** a visitor opens an invitation page, or enters only a name, and saves no passkey or password
- **THEN** no account exists, the username stays free and the invitation can still be used

#### Scenario: A visitor joins with their first sign-in method

- **WHEN** a visitor saves a passkey, or a password with a matching authenticator code, on the invitation page
- **THEN** they are a member with the invited role, are signed in with a full session and are offered recovery codes

#### Scenario: The username is taken at the last moment

- **WHEN** the username was taken between opening the page and saving the method
- **THEN** nothing is saved, the invitation can still be used and the visitor is asked for another username

#### Scenario: A way into Stube

- **WHEN** a signed-in account has joined through an invitation, or opens the account security page with a full session
- **THEN** the page links to Stube

#### Scenario: Existing account accepts

- **WHEN** a signed-in account opens a valid invitation and confirms
- **THEN** it becomes a member with the invited role and the invitation's use count increases by one

#### Scenario: Invalid invitation

- **WHEN** a token is expired, revoked, used up or unknown
- **THEN** `POST /api/v1/invitations/accept` returns 404 with problem type `urn:stube:problem:not-found` and the page shows the same generic message

#### Scenario: Already a member

- **WHEN** an account accepts an invitation to a household it already belongs to
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and its role is unchanged

#### Scenario: Retried acceptance

- **WHEN** `POST /api/v1/invitations/accept` is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and the use count increases once

### Requirement: Invitation revocation and listing

Owners and admins SHALL be able to list pending invitations (without tokens) and revoke them through `DELETE /api/v1/household/invitations/{id}`.

#### Scenario: Revoke invitation

- **WHEN** an admin revokes a pending invitation
- **THEN** the response is 204 and the link no longer admits anyone

#### Scenario: Member cannot list invitations

- **WHEN** a `member` calls `GET /api/v1/household/invitations`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried revocation

- **WHEN** the revocation is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

### Requirement: Service accounts

Owners and admins SHALL be able to create service accounts in the current household with role `member` or `guest`, receive a client ID and a client secret shown once, rotate the secret and delete the service account. A service account cannot log in interactively and belongs to exactly one household.

#### Scenario: Create service account

- **WHEN** an admin calls `POST /api/v1/household/service-accounts` with role `member`
- **THEN** the response is 201 with the service account global ID, client ID and secret

#### Scenario: Service account role too high

- **WHEN** a service account is requested with role `admin` or `owner`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Member cannot create service accounts

- **WHEN** a `member` calls `POST /api/v1/household/service-accounts`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried creation

- **WHEN** the creation is retried with the same `Idempotency-Key`
- **THEN** one service account exists and the stored response, kept sealed under the master key, returns the same secret

### Requirement: Recent sign-in for lasting access

An owner or admin invitation and a service account's secret outlive the sign-in that made them. Creating such an invitation, creating a service account and rotating its secret SHALL require step-up, as creating an app password does: a first-party Stube app and a sign-in at most 10 minutes old. Invitations as `member` or `guest` SHALL NOT. No MCP tool does any of this; one added later SHALL require the same.

#### Scenario: Owner invitation without a recent sign-in

- **WHEN** an owner whose sign-in is more than 10 minutes old creates an invitation with role `owner` or `admin`
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and no invitation exists

#### Scenario: Owner invitation after signing in again

- **WHEN** the owner confirms the sign-in inside the app and the app repeats the request
- **THEN** the response is 201 with the one-time URL

#### Scenario: Service account secret without a recent sign-in

- **WHEN** an owner or admin whose sign-in is more than 10 minutes old creates a service account or rotates its secret
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and no secret was made

#### Scenario: Member invitation with an older sign-in

- **WHEN** an owner or admin whose sign-in is more than 10 minutes old creates an invitation with role `member` or `guest`
- **THEN** the response is 201

#### Scenario: Step-up in another client

- **WHEN** a third-party client or a personal access token asks for an owner or admin invitation or a service account
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Recent sign-in for promotions

A promotion outlives the sign-in that made it. Changing a guest or member to `admin` or `owner`, or an admin to `owner`, SHALL require the same step-up. The role the member has when the change is saved decides. Every other role change SHALL NOT. No MCP tool changes roles; one added later SHALL require the same.

#### Scenario: Promotion without a recent sign-in

- **WHEN** an owner whose sign-in is more than 10 minutes old changes a guest or member to `admin` or `owner`, or an admin to `owner`
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and the role is unchanged

#### Scenario: Promotion after signing in again

- **WHEN** the owner confirms the sign-in inside the app and the app repeats the request
- **THEN** the response is 200 with the new role

#### Scenario: Promotion by someone who may not grant the role

- **WHEN** an admin whose sign-in is more than 10 minutes old changes a member to `admin`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, and nobody is asked to sign in

#### Scenario: Promotion in another client

- **WHEN** a third-party client or a personal access token of an owner changes a member to `admin` or `owner`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the role is unchanged

#### Scenario: Other role changes with an older sign-in

- **WHEN** an owner whose sign-in is more than 10 minutes old changes an owner to `admin`, or anyone to `member` or `guest`
- **THEN** the response is 200, unless the household would lose its last owner

### Requirement: Instance administrators

An account flag `instance_admin` SHALL grant management of the instance through `/api/v1/admin/*`: listing accounts (ID, username, display name, email, status, last login), disabling and enabling accounts, granting and revoking the flag, listing, creating, suspending and resuming households, managing upstream identity providers and join-rule approvals, and listing or deleting registered clients. Calls require the `instance:admin` scope; mutations also require step-up.

#### Scenario: Disable an account

- **WHEN** an instance admin with an `instance:admin` token and recent authentication sends `PATCH /api/v1/admin/accounts/{id}` with `status: disabled`
- **THEN** the account's sessions and tokens stop authenticating and new logins fail with the generic login error

#### Scenario: Non-admin calls admin API

- **WHEN** an account without the flag calls any `/api/v1/admin/` endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Household token on admin API

- **WHEN** an instance admin calls `/api/v1/admin/accounts` with a token that has `core:admin` but not `instance:admin`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Admin mutation without step-up

- **WHEN** the `instance:admin` token's `auth_time` is older than 10 minutes and it calls a mutating admin endpoint
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

#### Scenario: Suspend household

- **WHEN** an instance admin suspends a household
- **THEN** tokens bound to it are rejected with 401 and authorization requests for it end with OAuth error `access_denied`

#### Scenario: Idempotency-Key on admin endpoints

- **WHEN** a mutating admin request is sent twice with the same `Idempotency-Key`
- **THEN** the header is ignored because the token has no household, and each admin mutation is a full-state set (`status`, `instance_admin`, `suspended`) so the second request leaves the same state

### Requirement: At least one instance admin

The instance SHALL always keep at least one active instance admin: the last one cannot clear its flag, be disabled or delete itself.

#### Scenario: Remove last instance admin

- **WHEN** the only instance admin clears its own flag
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

#### Scenario: Disable last instance admin

- **WHEN** the only instance admin sets its own `status` to `disabled`
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

### Requirement: Instance admins have no household data access

Being an instance admin SHALL NOT grant membership, tokens, or visibility into a household's members, groups, shares, invitations, join rules or module data. Instance admins SHALL NOT read credentials, password hashes, TOTP seeds, recovery codes, session or token values or consent grants, and SHALL NOT act as an account except through the audited recovery link. The admin household listing shows only ID, name, status, creation time and member count.

#### Scenario: Admin lists households

- **WHEN** an instance admin calls `GET /api/v1/admin/households`
- **THEN** each item contains ID, name, status, created_at and member_count and no member identities

#### Scenario: Admin requests a token for a foreign household

- **WHEN** an instance admin who is not a member of household H exchanges a token for H
- **THEN** the token endpoint returns OAuth error `invalid_target` and no token is issued

#### Scenario: Admin authorizes for a foreign household

- **WHEN** the same admin sends an authorization request with `household` = H
- **THEN** the client is redirected with OAuth error `access_denied`

### Requirement: Recovery codes offered after the first sign-in method

When a person who had to add a sign-in method has added it and has no unused recovery code, the pages SHALL offer to show a set, with "Later" next to it. Nothing is generated until they ask. The codes can be copied or downloaded, and are never required. While an account has no unused code, `/account/security` SHALL say so.

#### Scenario: Save after set-up or an invitation

- **WHEN** a new account adds its passkey or password
- **THEN** the next page offers the codes; showing them offers copy, download and "I saved them"
- **AND** "I saved them" and "Later" lead to Stube itself, unless an app's request resumes

#### Scenario: Later

- **WHEN** the person chooses "Later", or leaves before asking for the codes
- **THEN** no code exists and `/account/security` reminds them

#### Scenario: Sign-in started by an app

- **WHEN** an app's authorization request sent the person to sign in, they used a recovery code within 10 minutes, and they add a method
- **THEN** the request resumes afterwards, also after "Later"

#### Scenario: Nothing else chooses where to return

- **WHEN** the browser visits a page while enrolment is pending, or the recovery sign-in carries an authorization request without a valid sign-in marker
- **THEN** that request is not remembered

#### Scenario: Another sign-in

- **WHEN** the person signs out, or the browser signs in again another way
- **THEN** the remembered request is forgotten

#### Scenario: Codes already saved

- **WHEN** a person who has unused codes adds a method
- **THEN** there is no offer

#### Scenario: Web settings

- **WHEN** an account with no unused code opens security settings in the web client
- **THEN** it is told so, and creating a set asks for no confirmation

#### Scenario: Old codes

- **WHEN** a new set replaces no unused code
- **THEN** neither the pages nor the web client say that old codes stop working

#### Scenario: No code at hand

- **WHEN** a person opens the recovery-code sign-in page
- **THEN** it says the person who runs the server can make a recovery link

### Requirement: Admin-issued account recovery

An instance admin SHALL be able to make a one-time recovery link for another active person with `POST /api/v1/admin/accounts/{id}/recovery-link`, and revoke an unused one with `DELETE`. Each request needs a first-party `instance:admin` token, the account's flag and authentication within 10 minutes. The link follows the rules of `stube admin recovery-link`: once, one hour, replacing an unused one. An owner's or admin's household role SHALL NOT be enough.

#### Scenario: Used, expired, replaced or revoked link

- **WHEN** a link is opened after it was used, after an hour, after a newer one was made or after it was revoked
- **THEN** the response is 404 with the generic invalid-link page and nothing changes

#### Scenario: Not an instance admin

- **WHEN** a member, a household owner or admin, a third-party client, or an account whose flag was cleared calls either route
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no link is made or revoked

#### Scenario: Without step-up

- **WHEN** the admin's authentication is older than 10 minutes
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and no link is made or revoked

#### Scenario: Unknown or disabled account

- **WHEN** the ID names no active person
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Nothing to revoke

- **WHEN** an admin revokes a link that was used or revoked, has expired or never existed
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Power of a recovery link

A recovery link SHALL let whoever opens it take over the account. Continuing ends the account's browser sessions and refresh families and starts a restricted session, which becomes a full one once it adds a passkey or sets a new password and authenticator. Passkeys, an unreplaced password, recovery codes, app passwords, access tokens and linked identities stay, so clients that use them stay connected. The spec accepts this for family-run recovery; the ended sign-ins tell the owner.

#### Scenario: Recovery link used

- **WHEN** an instance admin makes a link and the person continues from it
- **THEN** every earlier sign-in of the account has ended, the new session can only add a sign-in method, and the audit entry has `used_at`

### Requirement: No web recovery link for administrators

Both routes SHALL refuse an account that administers the instance, the caller's own included, so no admin can make or cancel another's link; its link comes only from the server host. A link made on the web SHALL stop working when its account becomes an instance admin, or when its maker is disabled, deleted or loses the flag.

#### Scenario: Another administrator or oneself

- **WHEN** either route names an instance admin, also one with an unused link from the server host
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`, its detail points to the server host, and that link still works

#### Scenario: Rights change while a link waits

- **WHEN** the person becomes an instance admin, or the admin who made the link loses the flag
- **THEN** opening the link answers 404 and nothing changes

### Requirement: Recovery link secrecy

The server SHALL store only the link's hash and send the link once, with `Cache-Control: no-store`. It ignores `Idempotency-Key` and writes no replay record. No log, listing, audit entry or problem contains the link. No MCP tool exists: `/mcp` tokens never carry `instance:admin`, and credentials stay away from models.

#### Scenario: Retried request

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** a new link is made, the first one no longer works, and nothing was stored under the key

#### Scenario: Model asks for a link

- **WHEN** an MCP client lists the tools, or calls `/mcp` with an `instance:admin` token
- **THEN** there is no recovery tool, and the token is refused with 401

### Requirement: Recovery audit

Each link made SHALL leave its own audit entry with who made it, for whom, when, and when that link was used, which the owners and admins of the person's households read, and a server-log warning naming both accounts by ID.

#### Scenario: Recovery is visible to household owners

- **WHEN** an admin makes a recovery link for a member of household H
- **THEN** H's owners and admins see an audit entry naming the admin, the account and the time, without the link, in `GET /api/v1/household/audit/recoveries`

#### Scenario: Member cannot read recovery audit

- **WHEN** a `member` of H calls `GET /api/v1/household/audit/recoveries`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Account list for recovery

`GET /api/v1/admin/accounts` SHALL list the people with an account to an instance admin: `id`, `username`, `display_name`, `status`, `instance_admin`, and `recovery_link_expires_at` while an unused link still works. It SHALL NOT contain households, memberships, credentials or the link.

#### Scenario: A waiting link is visible

- **WHEN** a link was made for a person and not used
- **THEN** the person's entry has `recovery_link_expires_at`, and it is null once the link was used, expired or was revoked

#### Scenario: Household owner lists accounts

- **WHEN** a household owner without the instance-admin flag calls it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Host-issued recovery link

`stube admin recovery-link <username>`, run on the server host, SHALL print a `/recover/<token>` URL for an active person, and nothing SHALL log it. The link works once, for one hour, and replaces an unused one. Continuing from it ends the account's browser sessions and refresh families and starts a restricted session that can only add a sign-in method. Existing credentials stay.

#### Scenario: Locked out owner gets back in

- **WHEN** the operator runs the command and the owner opens the link and continues
- **THEN** opening alone changed nothing, continuing lets them add a passkey or a password with an authenticator, and every earlier session has ended

#### Scenario: Old, used or replaced link

- **WHEN** a link is opened after an hour, after it was used, or after a newer one was made
- **THEN** the response is 404 with the generic invalid-link page and nothing changes

#### Scenario: Unknown username

- **WHEN** the command names no active person
- **THEN** it prints no link and exits with status 1

#### Scenario: Owners see it

- **WHEN** an owner of the account's household reads `GET /api/v1/household/audit/recoveries`
- **THEN** the entry appears with no `issued_by`, with `used_at` set once the link was used, which the server also logs as a warning

### Requirement: First-run bootstrap

While no instance admin exists, the server SHALL generate a one-time setup token at startup, log the `/setup` URL containing it and write it to `<server.data_dir>/setup-token` with mode 0600. `/setup` with that token creates the first account, sets `instance_admin`, creates the first household with that account as owner, and starts a restricted session in which the account enrols its first credential. `/setup` is disabled once that account has a sign-in method.

#### Scenario: First start

- **WHEN** the server starts against an empty database
- **THEN** the log contains a `/setup?token=` URL and `/setup` with that token renders the setup form

#### Scenario: Wrong setup token

- **WHEN** `/setup` is requested with a wrong or missing token
- **THEN** the response is 404 and the failure counts toward the setup rate limit

#### Scenario: Setup completed

- **WHEN** setup succeeds
- **THEN** the account is an instance admin and owner of the new household, the setup-token file is deleted, and later `/setup` requests return 404

#### Scenario: Session lost before a credential

- **WHEN** setup created the account but its browser lost the session before enrolling a credential, and the server restarts
- **THEN** a new setup token is logged, and `/setup` with it resumes with the same account in a restricted session instead of creating another account

#### Scenario: Setup submitted twice

- **WHEN** two setup submissions race with the same token
- **THEN** exactly one account and one household are created and the other submission gets the setup-unavailable page

### Requirement: Identity change events
Identity SHALL emit household-scoped CloudEvents (`source` = `/households/<id>/core`) in the transaction that makes the change: `dev.stube.core.household.created`, `dev.stube.core.household.deleted`, `dev.stube.core.membership.created`, `dev.stube.core.membership.updated` (role change) and `dev.stube.core.membership.removed`. Event data carries global IDs and roles, never credentials or email addresses. Account deletion emits one `membership.removed` per household.

#### Scenario: Member added
- **WHEN** an invitation acceptance creates a membership in household H
- **THEN** one `dev.stube.core.membership.created` event with `subject` = the account global ID and `household` = H is committed with the membership

#### Scenario: Member removed
- **WHEN** an admin removes a member from household H
- **THEN** one `dev.stube.core.membership.removed` event is committed with the deletion, and none is written if the transaction rolls back

#### Scenario: Household deleted
- **WHEN** an owner deletes household H
- **THEN** one `dev.stube.core.household.deleted` event with `household` = H is committed with the soft delete

### Requirement: Deleted accounts are announced to former households
Account deletion SHALL emit `dev.stube.core.account.deleted` once in every household the account is or was a member of, so a module can delete what it still keeps of that account.

#### Scenario: Someone who left deletes the account
- **WHEN** an account leaves household A and later deletes itself
- **THEN** A receives one `dev.stube.core.account.deleted` event naming the account
