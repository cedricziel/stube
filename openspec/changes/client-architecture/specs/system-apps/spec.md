# Spec Delta

## Purpose

Provides the built-in Settings, Admin and Search apps of the web desktop, so people manage their account, households, members, invitations, apps and quotas, and search everything, without another tool.

## ADDED Requirements

### Requirement: System apps use the module contract and public APIs

Settings, Admin and Search SHALL be mounted through the same `mount(el, ctx)` contract as modules, open at `/app/system/<app>/…`, and call only public REST endpoints, so the server decides every permission.

#### Scenario: Deep link into Settings

- **WHEN** a member opens `/app/system/settings/sessions`
- **THEN** a Settings window opens at Sessions and devices

### Requirement: Settings manages the account

Settings SHALL let a person edit the profile, manage passkeys, password with TOTP, recovery codes and linked identities, list and end sessions, create and revoke app passwords and personal access tokens (secrets shown once), export their data and delete the account, with step-up where the server requires it.

#### Scenario: Create an app password for a music app

- **WHEN** a member creates an app password named "Phone music app"
- **THEN** the password is shown once with the music server URL `<public_url>/dav/music`, and it is not shown again after closing

#### Scenario: End another session

- **WHEN** the member ends the session of another browser in Sessions and devices
- **THEN** that browser's next API call answers 401

#### Scenario: Current session marked

- **WHEN** the member opens Sessions and devices
- **THEN** the current browser's session is marked as this device

### Requirement: Settings renders module settings from their schemas

For each enabled module with a settings schema, Settings SHALL render account settings for everyone and household settings for people who may manage the household (read-only for others), send changed keys as a merge patch, and show validation errors at their fields.

#### Scenario: Change an account setting

- **WHEN** a member switches Photos' account setting `timeline_grouping` to "month"
- **THEN** a merge patch with that key is sent and the form shows the stored value

#### Scenario: Household settings read-only for members

- **WHEN** a `member` opens the household section of a module's settings
- **THEN** the fields are read-only and no patch can be sent

#### Scenario: Server refuses the patch

- **WHEN** a forged household patch from a `member` reaches the server
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the form shows the problem's title

#### Scenario: Invalid value

- **WHEN** the server answers a patch with problem type `urn:stube:problem:validation` and pointer `/week_start`
- **THEN** the `week_start` field shows the error message

#### Scenario: Unsupported schema construct

- **WHEN** a schema property uses `oneOf`
- **THEN** that property is shown read-only as JSON with a note and the rest of the form works

### Requirement: Settings controls appearance and notifications

Settings SHALL let a person choose theme (system, light, dark), contrast (system, more) and motion (system, reduced) and the dock position, stored in the desktop state, and enable or disable Web Push on the current device.

#### Scenario: Dark theme

- **WHEN** a member chooses the dark theme
- **THEN** the shell switches to the dark token values at once and keeps them after a reload

### Requirement: Admin manages the household

For owners and admins the Admin app SHALL manage the household's name, members and roles, invitations (link, and email when mail is configured), apps on and off, module data purge (owners), account quotas, search language and reindex, sign-in join rules, the recovery audit and the household export.

#### Scenario: Invite by link

- **WHEN** an admin creates an invitation for role `member`
- **THEN** the one-time URL is shown with a copy action and the invitation appears in the pending list

#### Scenario: Turn an app off

- **WHEN** an admin turns Photos off
- **THEN** the request succeeds and members' docks lose Photos after their next manifest refresh

#### Scenario: Purge needs typed confirmation

- **WHEN** an owner asks to delete Photos' data
- **THEN** the request is sent only after the owner types the app's name

#### Scenario: Set an account quota

- **WHEN** an admin sets a member's quota to 50 GB
- **THEN** the quota is stored and the storage view shows it next to the member's usage

#### Scenario: Member opens Admin by deep link

- **WHEN** a `member` opens `/app/system/admin/members`
- **THEN** the window shows the problem title of the server's 403 `urn:stube:problem:forbidden` answer and no member data

#### Scenario: Retried invitation

- **WHEN** the admin's invitation request is retried with the same `Idempotency-Key` after a network error
- **THEN** one invitation exists and the shown URL is the same

### Requirement: Admin manages the instance for instance admins

For instance admins with an instance-admin sign-in, the Admin app SHALL list and manage accounts (status, admin flag, recovery link), households (create, suspend, quota, usage), identity providers, join-rule approvals and registered clients.

#### Scenario: Household quota

- **WHEN** an instance admin sets household H's quota to 1 TB after confirming with a passkey
- **THEN** the households view shows H with the new quota and its current usage

#### Scenario: No household data

- **WHEN** an instance admin opens a household in the instance view
- **THEN** it shows id, name, status, creation time, member count, quota and usage, and no member identities

#### Scenario: Instance view for a household owner

- **WHEN** a household owner without the instance-admin flag opens the instance view
- **THEN** after the admin sign-in the server answers 403 with problem type `urn:stube:problem:forbidden` and the view shows its title

### Requirement: Search app finds objects across modules

The Search app SHALL query core search with text, type and facet filters, time range and, when semantic spaces exist, the semantic or hybrid mode; it SHALL page with cursors, render results from object summaries with plain-text snippets, open results, and allow dragging them.

#### Scenario: Filter by type

- **WHEN** a member searches "beach" and filters to `photos/asset`
- **THEN** only photo results are shown and the URL holds the query and filter

#### Scenario: Load more

- **WHEN** the member scrolls to the end of the first page
- **THEN** the next page is requested with the returned cursor and appended without duplicates

#### Scenario: Semantic mode hidden

- **WHEN** the UI manifest has `features.semantic_search: false`
- **THEN** no semantic mode control is shown

#### Scenario: Private results stay private

- **WHEN** Bob searches for a term that matches only Alice's private album
- **THEN** the Search app shows no results, as `GET /api/v1/search` returns none for Bob

### Requirement: Settings schemas are readable over REST and MCP

`GET /api/v1/settings/{module}?include=schema` and `core_get_settings` with `include_schema: true` SHALL add the household and account JSON Schemas to the effective settings, with the same authorization as reading the settings.

#### Scenario: Same answer on both paths

- **WHEN** a member reads `photos` settings with the schema over REST and with `core_get_settings`
- **THEN** both return the same settings and schemas

#### Scenario: Share-link principal

- **WHEN** a share-link principal requests settings with the schema
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Module off

- **WHEN** a member requests `notes` settings with the schema while `notes` is off
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Instance admins can list storage per household

`GET /api/v1/admin/storage` SHALL list, for instance-admin tokens, each household's id, name, quota, used and reserved bytes, paginated with sealed cursors; other principals SHALL get 403 `forbidden`.

#### Scenario: Instance admin

- **WHEN** an instance admin with an `instance:admin` token calls `GET /api/v1/admin/storage`
- **THEN** the response is 200 with one entry per household and no member or file data

#### Scenario: Household owner

- **WHEN** a household owner's household token calls it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Invitations can be sent by email

`POST /api/v1/household/invitations` SHALL accept an optional `email`; with mail configured the server SHALL email the invitation link once per invitation, and without mail it SHALL answer 409 `conflict` and create nothing.

#### Scenario: Email invitation

- **WHEN** an admin invites `grandma@example.org` with role `member` while mail is configured
- **THEN** the response is 201 and one email with the invitation link is sent

#### Scenario: Retried email invitation

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and no second email is sent

#### Scenario: Mail not configured

- **WHEN** the same request is sent while no mail provider exists
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and no invitation exists

#### Scenario: Member cannot invite by email

- **WHEN** a `member` sends an invitation with an email
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no email is sent
