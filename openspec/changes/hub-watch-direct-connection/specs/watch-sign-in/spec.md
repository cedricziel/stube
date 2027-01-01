# Spec Delta

## Purpose

Give a member's Apple Watch its own limited sign-in from Hub on the iPhone, without a password or a code to type, and let the member end it.

## ADDED Requirements

### Requirement: Hub starts a sign-in for the Watch

`POST /api/v1/me/watch-sign-ins` SHALL accept only a bearer token of client `stube-app` and SHALL return a single-use code valid for at most 60 seconds. The answer SHALL name the server's public address. The code SHALL be bound to the account, household and sign-in of that token, stored only as a hash and never logged. An account SHALL get at most 10 codes per minute. No MCP tool SHALL create or return one.

#### Scenario: Turn it on

- **WHEN** a member turns on **Use the Watch without iPhone** in Hub while the Watch is reachable
- **THEN** Hub sends the server's public address and a code to the Watch, the Watch redeems the code, and Hub shows that the Watch is connected
- **AND** neither the member's password nor Hub's own tokens leave the iPhone.

#### Scenario: The Watch cannot be connected

- **WHEN** the iPhone cannot reach the Watch, or the Watch cannot reach the server's public address
- **THEN** Hub says which of the two it is, and the Watch keeps using the iPhone.

#### Scenario: The Watch does not answer

- **WHEN** Hub gave the Watch the code and gets no answer
- **THEN** Hub ends a sign-in that the Watch may have made. It shows the setting as off only after the Watch confirms that, and otherwise says that the Watch may still have access and where to end it at once.
- **AND** a Watch that is still redeeming the code when Hub turns it off ends the new sign-in and keeps nothing.

#### Scenario: Turn it off while the Watch is out of reach

- **WHEN** a member turns it off and the iPhone cannot reach the Watch
- **THEN** Hub says that the Watch still has access and where to end it at once, and the Watch gives it up the next time it hears from the iPhone.

#### Scenario: Another client asks

- **WHEN** a token of `stube-web`, `stube-tv`, `stube-watch` or a third-party client calls the endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no code exists.

#### Scenario: No token

- **WHEN** the endpoint is called without a bearer token
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`.

#### Scenario: Retried request

- **WHEN** Hub repeats the request with the same `Idempotency-Key` after a lost reply
- **THEN** a second code is returned, the unused first one expires within 60 seconds, and at most one sign-in is redeemed from each code.

#### Scenario: Too many codes

- **WHEN** an account asks for an eleventh code within a minute
- **THEN** the response is 429 with problem type `urn:stube:problem:rate-limited` and a `Retry-After` header, and no code exists.

#### Scenario: Server without this feature

- **WHEN** the server answers 404 because it is older
- **THEN** Hub says that the server needs an update and the Watch keeps using the iPhone.

### Requirement: The Watch redeems the code once

The token endpoint SHALL redeem the code only for client `stube-watch`, once, into a refresh family of its own that is linked to Hub's. `stube-watch` SHALL NOT be able to start a device authorization itself, so nobody can send a member a link that allows a Watch.

#### Scenario: Code used twice

- **WHEN** the same code is redeemed a second time, by another client or after it expired
- **THEN** the response is 400 with OAuth error `invalid_grant` and no token is issued.

#### Scenario: Somebody else starts a request as the Watch

- **WHEN** a request to `/oauth/device_authorization` names `stube-watch`
- **THEN** the response is 400 with OAuth error `unauthorized_client`.

#### Scenario: Access lost before redemption

- **WHEN** the member signs out of Hub, switches it to another household, is removed from the household or is disabled after the code was made, or Hub had to repeat a refresh because the reply was lost
- **THEN** redeeming it returns `invalid_grant`.

### Requirement: The Watch gets only what it shows

A Watch sign-in SHALL have at most `tasks:read`, `tasks:write` and `calendar:read`, never more than Hub's own sign-in or the token that asked for the code has, and SHALL stay bound to one household. What devices such as the TV may ask for SHALL NOT change.

#### Scenario: Request beyond the Watch's access

- **WHEN** a Watch token is used for Files, Photos, household administration or the instance
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing is read or changed.

#### Scenario: Narrowed token

- **WHEN** Hub's sign-in covers tasks and calendar, but the token that asks for a code covers neither
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no code exists.

#### Scenario: Calendar is not installed

- **WHEN** the instance runs without Calendar
- **THEN** the sign-in covers tasks only and Today shows the calendar as unavailable.

#### Scenario: The TV asks for tasks

- **WHEN** `stube-tv` asks for `tasks:read`
- **THEN** the response is 400 with OAuth error `invalid_scope`, as before.

### Requirement: A member can end the Watch's access

The Watch SHALL appear as **Stube on Apple Watch** in the member's sign-ins. Ending it there SHALL stop its access at once and leave Hub signed in. Ending Hub's sign-in, or switching Hub to another household, SHALL end the Watch's too. Access that ended SHALL come back only when a member turns it on again.

#### Scenario: Lost Watch

- **WHEN** a member ends **Stube on Apple Watch** on the web
- **THEN** the next request from the Watch is refused, also with a token issued before, and the Watch deletes its sign-in and the stored list.
- **AND** Hub on the iPhone stays signed in and does not connect the Watch again by itself.

#### Scenario: Another member tries

- **WHEN** a member calls `DELETE /api/v1/me/sessions/{id}` with the Watch sign-in of somebody else
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and that Watch keeps its access.
