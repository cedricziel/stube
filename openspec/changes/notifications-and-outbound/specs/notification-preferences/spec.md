# Spec Delta

## Purpose

Lets each person decide, per household and per notification category, which channels (in-app, push, email) deliver notifications, and whether push messages show their content.

## ADDED Requirements

### Requirement: Only categories with a sender are offered

Preferences SHALL list only categories that have a sender. In slice 1 those are the categories of the module kinds: `photos-albums` from Photos and, once a module sends a share notice, `sharing`. The core's `household` category arrives with the new-member notice.

#### Scenario: Photos only

- **WHEN** a member reads preferences before any module sends a share notice
- **THEN** the only category is `photos-albums`

### Requirement: Only existing channels are offered

Preferences SHALL list, and a patch SHALL accept, only the channels this server can deliver on at all. In slice 1 that is `in_app`: the response has no `push`, `email` or `push_preview`, and a patch naming one SHALL be a 400 `urn:stube:problem:validation` with a JSON Pointer that changes nothing. The scenarios below that name `push`, `email` or `push_preview` apply once that channel exists.

#### Scenario: Slice 1 preferences

- **WHEN** a member reads preferences on a server without push and mail
- **THEN** every category has exactly the channel `in_app` and there is no `push_preview`

#### Scenario: Patching a channel that does not exist

- **WHEN** a member patches `{"categories":{"photos-albums":{"email":true}}}` on that server
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/categories/photos-albums/email` and nothing changes

### Requirement: Categories and defaults

The system SHALL expose the notification categories of every kind contributed by the core and by modules enabled for the household, each with an `id`, a `title` and default channels `in_app`, `push` and `email`. The core SHALL contribute category `sharing` (defaults on, on, on) for kind `core.share-received` and category `household` (defaults on, off, off) for kind `core.member-joined`.

#### Scenario: Defaults for a new member

- **WHEN** a member with no stored preferences reads their preferences
- **THEN** category `sharing` shows all three channels on with `source: "default"` and category `household` shows `in_app` on only

#### Scenario: Module disabled

- **WHEN** module `calendar` contributes category `reminders` and household H disables the module
- **THEN** the category is absent from H's preferences and present again after the module is re-enabled

### Requirement: Reading preferences

`GET /api/v1/notifications/preferences` SHALL return the caller's resolved preferences for the token's household: `push_preview` (default `true`) and `categories`, each with `id`, `title`, `channels` and `source` (`default` or `user`). Preferences SHALL belong to one account in one household; another account's preferences SHALL NOT be readable.

#### Scenario: Own preferences

- **WHEN** a member reads preferences after turning off email for `sharing`
- **THEN** `sharing.channels.email` is `false` with `source` `user`

#### Scenario: Preferences are per household

- **WHEN** an account in households H1 and H2 turns off push for `sharing` with a token for H1 and reads with a token for H2
- **THEN** H2 still shows push on

#### Scenario: Unauthenticated

- **WHEN** a request without a token reads preferences
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Share-link principal

- **WHEN** a share-link token reads preferences
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Token without a household

- **WHEN** an `instance:admin` token without a household reads preferences
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

### Requirement: Updating preferences

`PATCH /api/v1/notifications/preferences` SHALL apply an RFC 7396 merge patch of `{push_preview, categories: {<id>: {in_app, push, email}}}` to the caller's overrides and SHALL return the resolved preferences. A `null` value SHALL remove an override and restore the default. An unknown category or channel, a non-boolean value or an unknown top-level key SHALL be rejected with 400 and problem type `urn:stube:problem:validation` with a JSON Pointer, and SHALL change nothing.

#### Scenario: Turn off a channel

- **WHEN** a member patches `{"categories":{"sharing":{"email":false}}}`
- **THEN** the response is 200 and later share notifications for the member queue no email

#### Scenario: Restore a default

- **WHEN** the member patches `{"categories":{"sharing":{"email":null}}}`
- **THEN** `sharing.channels.email` is `true` with `source` `default`

#### Scenario: Unknown category

- **WHEN** a member patches `{"categories":{"nope":{"push":true}}}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/categories/nope` and nothing changes

#### Scenario: Wrong type

- **WHEN** a member patches `{"push_preview":"no"}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/push_preview`

#### Scenario: Retried patch

- **WHEN** the same patch is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and the stored preferences equal a single application

#### Scenario: Changing someone else's preferences

- **WHEN** member B sends a patch
- **THEN** only B's preferences change and A's are unchanged, because the endpoint addresses the caller's own row only

### Requirement: Effective channels

A channel SHALL be effective for a notification when the caller's override, or else the category default, enables it, and, at delivery, when the channel is available: `push` needs Web Push enabled on the instance and at least one subscription of the account in the household; `email` needs mail configured and a verified address. A disabled `in_app` channel SHALL hide the notification from listings and the event stream while `push` and `email` still apply.

#### Scenario: Push on without a subscription

- **WHEN** `push` is enabled for a category and the account has no subscription
- **THEN** the notification is stored and no `core.push-send` job is queued

#### Scenario: In-app off, email on

- **WHEN** a member disabled `in_app` and kept `email` for `sharing`
- **THEN** the notification does not appear in `GET /api/v1/notifications` and an email is queued

#### Scenario: Preference changed after sending

- **WHEN** a member turns push off after a notification was stored with push on but before its delivery job runs
- **THEN** the delivery uses the decision stored at send time and the member's next notification honours the new preference

### Requirement: Push preview

When `push_preview` is `false`, push payloads SHALL carry the title `New notification` and an empty body; in-app and email content are unchanged.

#### Scenario: Preview off

- **WHEN** a member with `push_preview` `false` receives a share notification
- **THEN** the decrypted push payload has `title` `New notification` and `body` empty and still carries the open `url`

### Requirement: MCP parity and export

The tools `core_get_notification_preferences` and `core_update_notification_preferences` SHALL call the same service functions as the REST routes and return the same result for the same user. The household export SHALL contain `core/notification-preferences.json`, a JSON array of `{account, push_preview, categories}` overrides keyed by account global ID, without `push_preview` while there is no push. An account export SHALL hold only that account's entry.

#### Scenario: Read parity

- **WHEN** the same user reads preferences through REST and through `core_get_notification_preferences`
- **THEN** both return the same document

#### Scenario: Update parity and idempotency

- **WHEN** the same patch is applied through `core_update_notification_preferences` twice with the same `idempotency_key`
- **THEN** the stored result is returned the second time and the preferences equal a single application

#### Scenario: Agent without write scope

- **WHEN** an MCP client without `core:write` calls `core_update_notification_preferences`
- **THEN** the call is refused with insufficient scope

#### Scenario: Export

- **WHEN** an owner exports the household
- **THEN** `core/notification-preferences.json` lists each member's overrides, with no notification titles, bodies or push endpoints
