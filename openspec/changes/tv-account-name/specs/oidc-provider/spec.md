## ADDED Requirements

### Requirement: Names for a device

A device request MAY ask for `openid` and `profile` beside a library scope. `/oauth/userinfo` SHALL answer a device's access token that has both with `sub`, `name`, `preferred_username` and `household_name`, the current name of the token's household. It SHALL NOT give `household_name` to any other client. The approval page SHALL say that the device will see the person's name and the household's name.

#### Scenario: Approved TV reads the names

- **WHEN** a person allows a TV that asked for `photos:read openid profile`, and the TV calls `/oauth/userinfo`
- **THEN** the answer holds the person's name and the name of the household they chose, and no email address

#### Scenario: Names without a library

- **WHEN** a device asks only for `openid profile`
- **THEN** the response is 400 with OAuth error `invalid_scope`

#### Scenario: TV that did not ask

- **WHEN** a TV signed in with `photos:read` alone calls `/oauth/userinfo`
- **THEN** the response is 403 with `insufficient_scope` and holds no name

#### Scenario: Access has ended

- **WHEN** the account is disabled and the TV calls `/oauth/userinfo`
- **THEN** the response is 401 and holds no name
