# Spec Delta: federation

## Purpose

Lets people sign in to Stube with an upstream OpenID Provider configured by an instance admin, links upstream identities to accounts by issuer and subject, and lets households decide who may join through upstream login.

## ADDED Requirements

### Requirement: Upstream provider configuration

Instance admins SHALL manage upstream OpenID Providers through `/api/v1/admin/identity-providers` with a slug, display name, issuer, client ID, client secret, scopes, `enabled`, `allow_account_creation` and `trusted_for_auto_join`. The server validates the issuer by fetching its discovery document. Client secrets are write-only.

#### Scenario: Add provider

- **WHEN** an instance admin posts a provider whose issuer serves valid discovery metadata
- **THEN** the response is 201 and `/login` shows a button for it

#### Scenario: Unreachable issuer

- **WHEN** the issuer's discovery document cannot be fetched or its `issuer` differs
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Secret not readable

- **WHEN** an instance admin reads a provider
- **THEN** the response omits the client secret and shows only whether one is set

#### Scenario: Change a provider without its secret

- **WHEN** an instance admin replaces a provider's settings with `PUT` and leaves the client secret out
- **THEN** the stored secret stays; only an explicit `null` removes it

#### Scenario: Non-admin manages providers

- **WHEN** an account without the instance admin flag calls `POST /api/v1/admin/identity-providers`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried provider creation

- **WHEN** the creation is retried with the same `Idempotency-Key`
- **THEN** one provider exists and the stored response is returned

### Requirement: Providers in use keep their identity

The slug and issuer of a provider SHALL NOT change after creation, because the redirect registered at the provider names the one and linked identities the other. Both SHALL be unique. A provider that accounts are linked to SHALL NOT be deleted; disabling it stops sign-in and keeps the links.

#### Scenario: Delete a provider in use

- **WHEN** an instance admin deletes a provider that an account is linked to
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and the provider and its links remain

### Requirement: Upstream login flow

`/login/federated/{slug}` SHALL start an authorization code flow with PKCE S256, `state` and `nonce` against the provider. `state` is bound to a short-lived cookie set on the browser that started the flow; the callback SHALL reject a `state` that is not bound to the calling browser. The callback validates the ID token's signature, `iss`, `aud`, `exp` and `nonce`. A disabled provider SHALL not be usable.

#### Scenario: Linked identity signs in

- **WHEN** the upstream ID token's (`iss`, `sub`) is linked to an active account
- **THEN** a session is created with `amr` containing `fed`

#### Scenario: State mismatch

- **WHEN** the callback's `state` does not match the stored value
- **THEN** sign-in fails with the generic login failure page and no session is created

#### Scenario: Callback from another browser

- **WHEN** a valid callback URL started in browser X is opened in browser Y
- **THEN** browser Y gets the generic login failure page and nothing is linked or signed in

#### Scenario: Disabled provider

- **WHEN** someone opens `/login/federated/{slug}` for a disabled provider
- **THEN** the response is 404

### Requirement: Upstream starts are limited apart from passkeys

Starts SHALL be limited to 60 per client IP in 15 minutes, counted apart from passkey sign-in. A start at an unknown or disabled provider SHALL NOT count and SHALL NOT make an outbound request. A start, to sign in or to link, whose `Sec-Fetch-Mode` is present and not `navigate`, or whose `Sec-Fetch-Dest` is present and not `document`, SHALL be refused.

#### Scenario: Another website asks for sign-ins

- **WHEN** a page makes a visitor's browser request `/login/federated/{slug}` more than 60 times in 15 minutes, for a provider that exists or not
- **THEN** starting a passkey sign-in from the same IP still works

#### Scenario: Start limit reached

- **WHEN** an IP starts a 61st upstream sign-in within 15 minutes
- **THEN** the response is 429 and the provider is not asked

#### Scenario: Embedded start

- **WHEN** a browser requests `/login/federated/{slug}` with `Sec-Fetch-Mode: no-cors`, as for an image, or with `Sec-Fetch-Dest: iframe`
- **THEN** the response is 403, nothing is counted and no sign-in is started

### Requirement: Upstream sign-ins side by side

One browser SHALL be able to have up to five upstream sign-ins under way, each bound by a cookie of its own; a sixth start SHALL replace the oldest. A callback SHALL clear only the cookie of the sign-in its `state` names.

#### Scenario: Two tabs

- **WHEN** a person starts an upstream sign-in in two tabs and finishes both
- **THEN** both succeed

#### Scenario: Callback nobody started

- **WHEN** a website sends the browser to a callback with an unknown `state` while a sign-in is under way
- **THEN** the callback fails and the sign-in under way still succeeds

### Requirement: Upstream sign-in is only as recent as the provider says

A session from an upstream sign-in SHALL carry the ID token's `auth_time`, and one without it SHALL NOT count as recent. When the browser already holds a Stube session, or the authorization request asks for a new sign-in, the server sends `max_age=0` and SHALL refuse an ID token whose `auth_time` is missing or more than 60 seconds (clock difference) before the flow started. A refused upstream sign-in SHALL offer the other ways to sign in without losing where it was going.

#### Scenario: Provider still knows the person

- **WHEN** the ID token's `auth_time` is an hour old
- **THEN** the session's authentication is an hour old and a sensitive operation asks for step-up

#### Scenario: Step-up through the provider

- **WHEN** a signed-in browser starts `/login/federated/{slug}` and the ID token's `auth_time` predates the start or is missing
- **THEN** no session is created and the page asks for a passkey or password

### Requirement: Linking by issuer and subject

Upstream identities SHALL be linked to accounts only by the pair (`iss`, `sub`), unique across the instance. Linking happens only at `/account/link/{slug}`, needs a session authenticated within the last 10 minutes, a browser-bound `state`, and a confirmation page naming the provider and the upstream account before the link is stored. The server SHALL NOT link or merge accounts by email address.

#### Scenario: Explicit link

- **WHEN** a signed-in account with recent authentication completes `/account/link/{slug}` and confirms
- **THEN** the identity appears in `GET /api/v1/me/federated-identities`

#### Scenario: Stale session

- **WHEN** the session authenticated more than 10 minutes ago opens `/account/link/{slug}`
- **THEN** the person is asked to sign in again before the upstream flow starts

#### Scenario: Link CSRF

- **WHEN** an attacker makes a victim's browser open a link callback that the attacker's browser started
- **THEN** the `state` is not bound to the victim's browser, the page shows the generic failure and no link is created

#### Scenario: Same email, unlinked

- **WHEN** an upstream identity whose verified email equals an existing account's email signs in and is not linked
- **THEN** it is not signed into that account

#### Scenario: Identity already linked elsewhere

- **WHEN** an account tries to link an (`iss`, `sub`) already linked to another account
- **THEN** the page shows a conflict message and no link is created

### Requirement: Unlinking upstream identities

An account SHALL be able to unlink an upstream identity through `DELETE /api/v1/me/federated-identities/{id}`, or on `/account/security`, unless it is the account's only way to sign in: another way is an intact passkey, a password or an identity at an enabled provider. A linked identity is not another way when the last passkey is removed, because an instance admin can disable its provider.

#### Scenario: Unlink the only sign-in method

- **WHEN** an account without passkeys or password unlinks its only upstream identity
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

#### Scenario: Unlink another account's identity

- **WHEN** an account deletes an identity ID belonging to someone else
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried unlink

- **WHEN** the unlink is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

### Requirement: Account creation through upstream login

An unlinked upstream identity SHALL get a new account only when the provider has `allow_account_creation` and either an invitation is being accepted or the person confirms an offer from at least one active join rule. Otherwise the login page states that no account exists and creates nothing.

#### Scenario: Admitted by join rule

- **WHEN** an unlinked identity with verified email `ann@family.example` signs in and household H has a domain rule for `family.example`
- **THEN** after the person confirms the offer, an account is created, linked to (`iss`, `sub`) and made a member of H with the rule's role

#### Scenario: Not admitted

- **WHEN** an unlinked identity matches no invitation and no join rule
- **THEN** no account is created and the page shows the no-account message

### Requirement: Household join rules

Owners and admins SHALL manage join rules for the current household through `/api/v1/household/join-rules`. Without rules a household is invite-only. A rule names a provider marked `trusted_for_auto_join`, a match (`email_domain` with a verified email, or `claim` name and value) and a role of `member` or `guest`. Every new rule is `pending` and has no effect until an instance admin approves it through `/api/v1/admin/join-rules/{id}`.

#### Scenario: Add domain rule

- **WHEN** an owner adds an `email_domain` rule `family.example` for a trusted provider with role `member`
- **THEN** the response is 201 with `status: pending`

#### Scenario: Pending rule admits nobody

- **WHEN** a person matching a pending rule signs in upstream
- **THEN** no membership is offered or created

#### Scenario: Instance admin approves

- **WHEN** an instance admin approves the rule with an `instance:admin` token and recent authentication
- **THEN** the rule's status is `active`

#### Scenario: Untrusted provider

- **WHEN** a rule names a provider not marked `trusted_for_auto_join`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Member manages rules

- **WHEN** a `member` calls `POST /api/v1/household/join-rules`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried rule creation

- **WHEN** the creation is retried with the same `Idempotency-Key`
- **THEN** one rule exists and the stored response is returned

### Requirement: Auto-join on login

At each upstream login the server SHALL evaluate active join rules and, for each matching household the account does not belong to, ask the person once on a confirmation page whether to join; only on confirmation is a membership created. Domain rules match only when `email_verified` is true. A declined offer, or an account that left or was removed, gets a join block and is never offered that household again.

#### Scenario: Confirmed join

- **WHEN** a person matching an active rule of household H confirms the offer
- **THEN** the account becomes a member of H with the rule's role

#### Scenario: Declined join

- **WHEN** the person declines
- **THEN** no membership is created and H is not offered again

#### Scenario: Unverified email

- **WHEN** the upstream ID token has `email_verified: false` with a matching domain
- **THEN** no offer is shown and no membership is created

#### Scenario: Claim rule

- **WHEN** an active rule requires claim `groups` to contain `family` and the ID token has `groups: ["family"]`
- **THEN** the person is offered membership of that household

#### Scenario: Removed member returns

- **WHEN** an account removed from household H signs in again with a matching identity
- **THEN** it is not offered H

#### Scenario: Member who left returns

- **WHEN** an account that left household H voluntarily signs in again with a matching identity
- **THEN** it is not offered H

