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

### Requirement: Settings makes an authenticator key on request

Settings SHALL make an authenticator key only when the person chooses "Set up a password", or "Change password" when a password already signs in, and SHALL keep none once they leave that view or save the password. It SHALL show the key with a QR code drawn in the page and a copy button; the key and link work without the picture.

#### Scenario: Authenticator key on request

- **WHEN** a member opens Security, chooses to set up or change the password, leaves and comes back
- **THEN** no key or `otpauth:` link is in the page before they choose it, and none after they come back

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

For owners and admins the Admin app SHALL manage the household's name, members and roles, invitations (link, optional email), apps on and off, module data purge (owners), account quotas, search language and reindex, sign-in join rules, the recovery audit and the household export.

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

#### Scenario: Large text in Admin

- **WHEN** an admin opens any section on a phone of 320 pixels, with text of up to twice its size
- **THEN** nothing is cut or scrolls sideways, and only a word that is wider than its card, such as an address, continues on the next line
- **AND** the storage figures take one column, and each account's button is below its name

#### Scenario: Large text in a window of a tablet's width

- **WHEN** a member opens Settings or Admin with text of twice its size in a window less than 1,440 pixels wide
- **THEN** the sections and the chosen section take turns, as in a window of less than 720 pixels with text of the usual size

#### Scenario: Member opens Admin by deep link

- **WHEN** a `member` opens `/app/system/admin/members`
- **THEN** the window shows a `urn:stube:problem:forbidden` problem saying that only household owners and admins can use Admin, and sends no request for household data (members may list members, so the server would not refuse that first request; it refuses every change)

#### Scenario: Retried invitation

- **WHEN** the admin's invitation request is retried with the same `Idempotency-Key` after a network error
- **THEN** one invitation exists and the shown URL is the same

### Requirement: Admin manages the instance for instance admins

For instance admins with an instance-admin sign-in, the Admin app SHALL list and manage accounts (status, admin flag, recovery link), households (create, suspend, quota, usage), identity providers, join-rule approvals, registered clients, system status, mail and external storage.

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

### Requirement: The invitation form offers email

The Admin invitation form SHALL offer an optional email address, confirm `email: "queued"` answers, and show the problem's title and keep the form when the server answers that mail is not configured.

#### Scenario: Email invitation

- **WHEN** an admin invites `grandma@example.org` with role `member` and the response has `email: "queued"`
- **THEN** the form confirms that the invitation email is on its way and the invitation appears in the pending list

#### Scenario: Mail not configured

- **WHEN** the server answers 503 with problem type `urn:stube:problem:mail:not-configured`
- **THEN** the form shows the problem's title, keeps the entered values, and no invitation appears in the list

#### Scenario: Retried email invitation

- **WHEN** the request is retried with the same `Idempotency-Key` after a network error
- **THEN** one invitation is listed

#### Scenario: Member cannot invite by email

- **WHEN** a `member` sends an invitation with an email through a forged request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the form shows its title

### Requirement: Settings shows the member's storage use

Settings SHALL show the caller's used and reserved bytes against their account quota, or "No limit set for your account", from `GET /api/v1/storage/usage`, and household totals only when the response contains them.

#### Scenario: Usage with a quota

- **WHEN** a member with a 50 GB quota and 12 GB used opens Settings → Storage
- **THEN** a meter shows 12 GB of 50 GB used

#### Scenario: Usage without an account quota

- **WHEN** a member without an account quota opens Settings → Storage
- **THEN** the section says no limit is set for their account and does not promise that uploads fit

#### Scenario: Member without manage permission

- **WHEN** a `member` opens Settings → Storage
- **THEN** no household totals are shown, as the response contains none

#### Scenario: Usage unavailable

- **WHEN** the usage request answers 429 with problem type `urn:stube:problem:rate-limited`
- **THEN** the section shows the problem's title instead of a meter

### Requirement: Household Apps admin shows content access

The household Apps admin SHALL show, for each app, the object types whose content it declares it may read (`content_reads`).

#### Scenario: Photos reads files

- **WHEN** an admin opens Apps while Photos declares `content_reads: ["files/file"]`
- **THEN** the Photos row says that it can read the content of Files files

### Requirement: Instance Admin shows system status and key backup

For instance admins, the Admin app SHALL show the instance status from `GET /api/v1/admin/system`, keep a key-backup banner on every instance section until the backup is acknowledged, and send the acknowledgement with step-up.

#### Scenario: Acknowledge the key backup

- **WHEN** an instance admin confirms "I have stored the key backup" and the server answers 401 `urn:stube:problem:step-up-required`
- **THEN** the step-up popup opens, the request is retried once with the same `Idempotency-Key`, and the banner disappears

#### Scenario: Key rotated meanwhile

- **WHEN** the acknowledgement answers 409 with problem type `urn:stube:problem:conflict`
- **THEN** the status is reloaded and the banner shows the new fingerprint

#### Scenario: Household owner

- **WHEN** a household owner without the instance-admin flag opens System
- **THEN** the view shows the title of the server's 403 `urn:stube:problem:forbidden` answer and no status

### Requirement: Instance Admin shows mail status and sends a test

For instance admins, the Admin app SHALL show the mail status from `GET /api/v1/admin/mail` without credentials and send a test email through `POST /api/v1/admin/mail/test` with step-up, showing the result or the problem's title.

#### Scenario: Test email fails

- **WHEN** the test answers 502 with problem type `urn:stube:problem:mail:delivery-failed` and `reason: "auth"`
- **THEN** the section shows the problem's title and the reason

#### Scenario: Mail not configured

- **WHEN** the status says `configured: false`
- **THEN** the test action is disabled and the section says that mail is not configured

#### Scenario: Member opens Mail

- **WHEN** a `member` opens `/app/system/admin/mail`
- **THEN** the view shows the title of the server's 403 `urn:stube:problem:forbidden` answer

### Requirement: Instance Admin manages external storage

For instance admins, the Admin app SHALL list Files' external mounts without host paths and set which households may use each mount, sending the list with an `Idempotency-Key`; households allowed in the server configuration SHALL be shown locked.

#### Scenario: Allow a household

- **WHEN** an instance admin allows household H for mount `media` after the admin sign-in
- **THEN** `PUT /api/v1/admin/files/mounts/media/households` is sent and the list shows H as allowed

#### Scenario: Retried save

- **WHEN** the save is retried with the same `Idempotency-Key` after a network error
- **THEN** the stored list is the same as after one save

#### Scenario: Files absent

- **WHEN** `GET /api/v1/admin/files/mounts` answers 404
- **THEN** the External storage section is hidden

#### Scenario: Household owner

- **WHEN** a household owner without the instance-admin flag opens External storage
- **THEN** the view shows the title of the server's 403 `urn:stube:problem:forbidden` answer and no mount

### Requirement: Admin groups its sections and fits a phone

Admin SHALL list its sections with icons under Household (Members, Invitations), Backups and storage (Backups, Storage, Household data) and Setup (Apps, Search, Sign-in), each only for who may use it. Below the compact breakpoint the root route SHALL show only that list and a section route only the section with a link back to it. Every section route SHALL keep working, `/overview` as the address of Backups.

#### Scenario: Wide window for who runs the server

- **WHEN** an instance admin opens Admin in a wide window
- **THEN** the grouped list is beside the Backups section

#### Scenario: Wide window for an owner who does not run the server

- **WHEN** a household owner who is not an instance admin opens Admin
- **THEN** Backups is not listed and Members is shown

#### Scenario: Phone

- **WHEN** an admin opens Admin in a 390 px window
- **THEN** only the grouped list shows, and choosing a section shows it with a way back

#### Scenario: An address from before

- **WHEN** an instance admin opens `/app/system/admin/overview`
- **THEN** the Backups section shows

### Requirement: Admin sections read alike

A section SHALL have one title and one sentence and group its contents in cards. Members SHALL show the people first, one row each with initial, name and role, and the household's name in its own card below, with Save only while the name differs. Below the compact breakpoint a person's role and actions SHALL sit under the name. Signing a person out and removing them SHALL still ask first.

#### Scenario: Members on a phone

- **WHEN** an owner opens Members in a 360 px window, in English or German
- **THEN** every person's role sits under their name, with Sign out and Remove side by side where they may be used

#### Scenario: Unchanged household name

- **WHEN** the household's name is as saved
- **THEN** no Save button shows

### Requirement: Settings groups its sections and fits a phone

Settings SHALL list its sections with icons under You, This home and Stube. Below the compact breakpoint the root route SHALL show only that list, a section route only the section with a link back to it, and focus SHALL move with the view. Every section route SHALL keep working.

#### Scenario: Wide window

- **WHEN** a person opens Settings in a wide window
- **THEN** the grouped list is beside the Profile section

#### Scenario: Phone

- **WHEN** a person opens Settings in a 390 px window
- **THEN** only the grouped list shows, and choosing Storage shows that section with a way back

#### Scenario: Deep link on a phone

- **WHEN** a person opens `/app/system/settings/sessions` in a 390 px window
- **THEN** Sessions and devices shows with a way back to the list

### Requirement: Settings sections read alike

Each Settings section SHALL have one title and one sentence, group its rows in cards, and put actions that sign out everywhere, leave a household or delete the account last, apart from the rest. Sign-in, step-up, passkey, password and token behaviour SHALL NOT change.

#### Scenario: Leaving a household

- **WHEN** a member opens Settings → Households
- **THEN** leaving is in its own card after the list and the other actions
