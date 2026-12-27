## ADDED Requirements

### Requirement: Fresh sign-in for one action

A Stube app SHALL be able to ask for a fresh sign-in in the system browser for one action, with the PKCE, `state`, `nonce`, issuer and redirect checks of a normal sign-in plus `max_age=0` and the open household. The action SHALL run only when the fresh sign-in is for the same server, account and household as the current session. The current session SHALL stay as it is, and the fresh sign-in SHALL be revoked once the action ends or is refused.

#### Scenario: Same person
- **WHEN** the person signs in again as themselves
- **THEN** the action runs once with the fresh sign-in, which is then revoked, and the stored refresh token is unchanged

#### Scenario: Another person
- **WHEN** someone signs in as another account, or the answer names another household
- **THEN** the action does not run, the fresh sign-in is revoked and the current session stays

#### Scenario: Cancelled or denied
- **WHEN** the person closes the browser, or the server answers `access_denied`
- **THEN** the action does not run and no token is requested

#### Scenario: Session changed meanwhile
- **WHEN** the household changed, or the page that asked was closed, while the browser was open
- **THEN** the action does not run and the code is not redeemed

#### Scenario: Revocation did not arrive
- **WHEN** the app is closed or offline before the fresh sign-in is revoked
- **THEN** its refresh token stays only in the platform keystore, is never used as a session, and is revoked at the next start, when the account signs out, or before the next fresh sign-in

#### Scenario: Signed out with one left
- **WHEN** the account signs out, or the app starts signed out or on another saved server, while such a token is stored
- **THEN** it is revoked at the server it came from, the start does not wait for that, and it stays stored for the next start if the server cannot be reached

#### Scenario: Token reply lost
- **WHEN** the reply to the code exchange is lost, does not come in time or is a 5xx
- **THEN** the app sends the code once more, so the server either answers or revokes the grant it had begun

#### Scenario: Uploads running
- **WHEN** the current session refreshes its token while a fresh sign-in is in progress
- **THEN** the refresh succeeds and the running work keeps its session
