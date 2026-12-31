# Spec Delta

## Purpose

Let the Files app and Finder reach a member's files with a limited sign-in from Hub, without a password to type, and let the member end it.

## ADDED Requirements

### Requirement: Hub starts a sign-in for the system's file access

`POST /api/v1/me/files-provider-sign-ins` SHALL accept only a bearer token of client `stube-app` and SHALL return a single-use code valid for at most 60 seconds. The code SHALL be bound to the account, household and sign-in of that token, stored only as a hash and never logged. An account SHALL get at most 10 codes per minute. No MCP tool SHALL create or return one.

#### Scenario: Turn it on

- **WHEN** a member turns on **Show in Files** or **Show in Finder** in Hub
- **THEN** Hub redeems the code on the same device and Stube appears as a place
- **AND** Hub's own tokens never reach the extension.

#### Scenario: Another client asks

- **WHEN** a token of any client other than `stube-app` calls the endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no code exists.

#### Scenario: No token

- **WHEN** the endpoint is called without a bearer token
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`.

#### Scenario: Retried request

- **WHEN** Hub repeats the request with the same `Idempotency-Key` after a lost reply
- **THEN** a second code is returned, the unused first one expires within 60 seconds, and each code gives at most one sign-in.

#### Scenario: Server without this feature

- **WHEN** the server answers 404 because it is older
- **THEN** Hub says that the server needs an update and adds no place.

### Requirement: The code works once and only for this client

The token endpoint SHALL redeem the code only for client `stube-files-provider`, once, into a refresh family of its own that is linked to Hub's. That client SHALL NOT be able to start a device authorization itself.

#### Scenario: Code used twice

- **WHEN** the same code is redeemed a second time, by another client or after it expired
- **THEN** the response is 400 with OAuth error `invalid_grant` and no token is issued.

#### Scenario: Somebody else starts a request

- **WHEN** a request to `/oauth/device_authorization` names `stube-files-provider`
- **THEN** the response is 400 with OAuth error `unauthorized_client`.

### Requirement: The sign-in reaches files only

The sign-in SHALL have at most `files:read`, `files:write` and `core:upload`, never more than Hub's own sign-in has, and SHALL stay bound to one household.

#### Scenario: Request beyond files

- **WHEN** its token is used for photos, the calendar, shares, tokens, sign-ins, the household or the instance
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing is read or changed.

#### Scenario: Hub may only read files

- **WHEN** Hub's own sign-in lacks `files:write`
- **THEN** the sign-in lacks it too and every space is read-only in Files and Finder.

### Requirement: A member can end it alone

It SHALL appear as **Stube in Files and Finder** in the member's sign-ins. Ending it there SHALL stop its access at once and leave Hub signed in. Ending Hub's sign-in, or switching Hub to another household, SHALL end it too. Access that ended SHALL come back only when a member turns it on again.

#### Scenario: Lost Mac

- **WHEN** a member ends **Stube in Files and Finder** on the web
- **THEN** its next request is refused, also with a token issued before.

#### Scenario: Another member tries

- **WHEN** a member calls `DELETE /api/v1/me/sessions/{id}` with the sign-in of somebody else
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the sign-in keeps its access.
