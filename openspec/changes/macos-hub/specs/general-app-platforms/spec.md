# general-app-platforms Specification

## ADDED Requirements

### Requirement: Stube Hub runs on macOS

Stube Hub SHALL build and launch as the existing `clients/apps/general` application on macOS. It SHALL use the same server registry, account session storage, OIDC sign-in and household/module navigation as the iOS and Android targets.

#### Scenario: Launch Hub on macOS

- **WHEN** a person launches Stube Hub on macOS with no saved account
- **THEN** Hub shows its server and sign-in entry point
- **AND** it uses the shared Hub application identity and navigation

#### Scenario: Restore a saved macOS account

- **WHEN** a person launches Hub on macOS with a saved account
- **AND** the account-folder backup exclusion is confirmed
- **THEN** Hub restores the account through the shared session flow
- **AND** opens the same household module shell used on other supported platforms

#### Scenario: Backup exclusion cannot be confirmed

- **WHEN** the macOS runner cannot set or confirm the account-folder backup exclusion
- **THEN** Hub does not create or read account session storage
- **AND** shows its retryable unavailable state without exposing a filesystem path

### Requirement: macOS sign-in uses the shared identity flow

Hub on macOS SHALL use its existing OIDC authorization flow with PKCE and the configured platform browser authenticator. It SHALL validate the existing callback and retain secrets only through the existing secure-storage implementation.

#### Scenario: Sign in to a server on macOS

- **WHEN** a person signs in to a configured Stube server from Hub on macOS
- **THEN** Hub opens the server-owned OIDC authorization page using the existing platform browser authenticator
- **AND** completes the same PKCE callback validation and session creation as the shared app flow

#### Scenario: Authorization is denied

- **WHEN** the server denies the person's sign-in or household access
- **THEN** Hub shows the existing authorization result
- **AND** does not expose another account's saved household or module state
