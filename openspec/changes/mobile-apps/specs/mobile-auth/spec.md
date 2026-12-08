# Spec Delta: mobile-auth

## Purpose

Lets the Flutter apps find a Stube server and sign a person in through the server's own login pages in the platform browser, keep them signed in across background work, switch households and sign out, without the apps ever handling a password, TOTP code or passkey.

## ADDED Requirements

### Requirement: Adding a server by URL

`stube_core` SHALL add a server from a URL by fetching `/.well-known/stube` and the OpenID configuration it links to. Release builds SHALL accept only `https` origins with a certificate the platform trusts; debug builds MAY additionally accept `http` on loopback and emulator host addresses. When the discovery `public_url` differs from the entered origin, the app SHALL ask the person before switching to `public_url`,.

#### Scenario: Valid server

- **WHEN** a person enters `home.example.org` and the server answers discovery with name, version and `links.openid-configuration`
- **THEN** the app shows the server's name and offers sign-in against `https://home.example.org`

#### Scenario: Plain HTTP in a release build

- **WHEN** a person enters `http://192.168.1.10:8080` in a release build
- **THEN** the app refuses with "This server needs HTTPS" and stores nothing

#### Scenario: Not a Stube server

- **WHEN** the origin answers `/.well-known/stube` with 404
- **THEN** the app shows "No Stube server found at this address" and stores nothing

#### Scenario: Different public URL

- **WHEN** discovery at `https://192.168.1.10` reports `public_url` `https://home.example.org`
- **THEN** the app asks whether to use `https://home.example.org` and, if confirmed, stores that origin

### Requirement: OpenID metadata comes from the confirmed origin

After the person confirms a switch to `public_url`, the app SHALL discard every document fetched from the entered origin and fetch discovery and the OpenID configuration again from `public_url`. It SHALL use OpenID metadata only when `issuer` equals `public_url` and `authorization_endpoint`, `token_endpoint` and `jwks_uri` are same-origin with it.

#### Scenario: Metadata from a hostile entered origin

- **WHEN** a person enters `https://evil.example`, whose discovery claims `public_url` `https://home.example.org` and links an OpenID configuration with `issuer` `https://home.example.org` and `token_endpoint` `https://evil.example/token`, and the person confirms the switch
- **THEN** the app discards that configuration, fetches `https://home.example.org/.well-known/stube` and its OpenID configuration, and never sends a code or `code_verifier` to `https://evil.example`

#### Scenario: Cross-origin endpoint in the metadata

- **WHEN** the OpenID configuration of `https://home.example.org` names `token_endpoint` `https://other.example/token`
- **THEN** the app refuses to sign in with "This server's sign-in configuration is invalid" and makes no request to `https://other.example`

### Requirement: Sign-in uses the platform browser with PKCE

Sign-in SHALL use the authorization code flow with PKCE S256, `state`, `nonce` and `resource`, run in the platform's authentication browser (never an embedded webview), and redirect as the next requirement states. The app SHALL reject a callback with a different `state` or `iss`, or an ID token that fails validation.

#### Scenario: Passkey sign-in

- **WHEN** the person taps "Sign in", picks a passkey on the server's login page in the platform browser, and the browser returns to `https://stube.58lab.org/oauth/app-callback/photos` with a code
- **THEN** the app exchanges the code with its `code_verifier`, stores the refresh token in the platform keystore, and shows the signed-in household

#### Scenario: Upstream federation

- **WHEN** the person chooses an upstream provider on the server's login page and completes it in the same browser session
- **THEN** the app receives a code and signs in exactly as for a passkey

#### Scenario: Mismatched state

- **WHEN** the callback's `state` differs from the one the app sent
- **THEN** the app discards the code, makes no token request and shows "Sign-in failed, try again"

#### Scenario: Mix-up attack

- **WHEN** the callback carries `iss` different from the discovered issuer
- **THEN** the app discards the code and makes no token request

#### Scenario: Person cancels

- **WHEN** the person closes the browser sheet
- **THEN** the app returns to the sign-in screen with no error and nothing stored

#### Scenario: Access denied by the server

- **WHEN** the callback carries `error=access_denied`
- **THEN** the app shows "Sign-in was not allowed" and stores nothing

### Requirement: Sign-in redirects are claimed per app

Each app SHALL use only its own claimed `https` redirect on the app-link domain (`/oauth/app-callback/photos` for the Photos app, `/oauth/app-callback/general` for the General app), whose association files name only that app for that path. The apps SHALL NOT use a private-use scheme redirect, and SHALL NOT request `instance:admin`.

#### Scenario: Both apps installed

- **WHEN** the Photos and General apps are both installed and the person signs in to the Photos app
- **THEN** the code returns to the Photos app only

#### Scenario: Android browser without Auth Tab

- **WHEN** the default Android browser cannot hand an `https` redirect back through Auth Tab
- **THEN** the Photos app still uses `redirect_uri=https://stube.58lab.org/oauth/app-callback/photos` in Custom Tabs, Android delivers it as a verified App Link to the Photos app only, and another app that registers a custom scheme cannot receive the code

#### Scenario: Admin scope refused

- **WHEN** a modified build requests `instance:admin` for `stube-app`
- **THEN** the redirect carries `error=invalid_scope` and no code is issued

### Requirement: Tokens are stored securely and readable in the background

Refresh tokens SHALL be stored only in the platform keystore with device-only accessibility that permits reads after the first unlock; access tokens SHALL be kept only in memory. Tokens SHALL be excluded from device backups.

#### Scenario: Background task after reboot and unlock

- **WHEN** the phone restarted, was unlocked once, and is locked again when a background backup task starts
- **THEN** the task reads the refresh token and obtains an access token

#### Scenario: Restore to a new phone

- **WHEN** a person restores a device backup onto a new phone and opens the app
- **THEN** no account is signed in and the app asks to sign in

### Requirement: Refresh is serialised across isolates

Token refresh SHALL hold an exclusive lock per account, re-read the stored refresh token after acquiring it, store the rotated token durably before using the new access token, and release the lock. A second isolate needing a token SHALL use the token the first one stored instead of refreshing with the old one.

#### Scenario: UI and background refresh at once

- **WHEN** the UI isolate and a background backup isolate both find their access token expired and refresh concurrently
- **THEN** the server sees the account's current refresh token spent once, the second isolate refreshes with the rotated token, and both continue with valid access tokens

#### Scenario: Lost refresh response

- **WHEN** a refresh request was sent and the connection dropped before the response arrived
- **THEN** the app keeps the stored refresh token and retries with it

#### Scenario: Refresh token rejected

- **WHEN** the token endpoint answers `invalid_grant`
- **THEN** the account is marked signed out with reason "session ended", backup pauses with reason `auth`, and the app shows "Sign in again"

### Requirement: Expired access tokens are refreshed once on 401

When an API call returns 401 with problem type `urn:stube:problem:unauthenticated`, `stube_core` SHALL refresh the access token once and repeat the call with the same `Idempotency-Key`; a second 401 SHALL mark the account signed out.

#### Scenario: Token expired during a mutation

- **WHEN** an album creation returns 401 `urn:stube:problem:unauthenticated` because the access token just expired
- **THEN** the client refreshes, repeats the request with the same `Idempotency-Key`, and the server creates one album

#### Scenario: Membership removed

- **WHEN** the person was removed from the household and the refreshed token is still rejected with 401 `urn:stube:problem:unauthenticated`
- **THEN** the account is signed out and the app shows "You no longer have access to this household"

### Requirement: Household switching

An account that is a member of several households SHALL switch households by token exchange of its current refresh token with the target household's global id. Local caches, sync states and backup devices SHALL be keyed by server, account and household.

#### Scenario: Switch household

- **WHEN** a member of households A and B switches from A to B in the General app
- **THEN** the app exchanges the refresh token with `household=<B>`, shows B's modules, and none of A's cached items are visible

#### Scenario: Switch to a household the account left

- **WHEN** the person tries to switch to household C after their membership in C was removed
- **THEN** the exchange fails, the app stays in the current household and shows "You are no longer a member of C"

### Requirement: Sign-out revokes and clears

Signing out SHALL revoke the refresh token at the server (best effort, which also ends the linked webview session family), delete it from the keystore, clear the module webview cookie store, and cancel scheduled backup work for that account. It SHALL keep the backup ledger, and SHALL delete cached media and metadata only after the person confirms.

#### Scenario: Sign out offline

- **WHEN** the person signs out without network
- **THEN** the token is deleted locally, scheduled backup is cancelled, and a later API call with the old access token is not attempted

#### Scenario: Sign in again on the same phone

- **WHEN** the person signs out and signs in again to the same household
- **THEN** backup continues from the ledger without uploading already backed-up items
