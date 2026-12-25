# account-sign-out Specification

## Purpose

Lets a person sign out of Stube on all their devices at once, and lets a household administrator end a member's access to that household until the member signs in again.

## ADDED Requirements

### Requirement: Sign out everywhere

An account SHALL be able to end all its browser sign-ins and refresh-token grants through `POST /api/v1/me/sign-out`. With `keep_current` true, the default, the grant the request was made with and the grants handed over from it or to it SHALL stay. Access tokens of an ended sign-in or grant SHALL be refused from the next request on.

#### Scenario: Lost phone

- **WHEN** an account signed in on a phone and in a browser sends `POST /api/v1/me/sign-out` from the browser
- **THEN** the response is 204, the phone's access token gets 401 with problem type `urn:stube:problem:unauthenticated`, its refresh gets `invalid_grant`, and the browser stays signed in

#### Scenario: This device too

- **WHEN** the request carries `keep_current` false
- **THEN** the response is 204 and the next request with the caller's own access token gets 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Sign-in under way

- **WHEN** an authorization code issued before the sign-out is redeemed after it
- **THEN** the token endpoint answers `invalid_grant`

#### Scenario: Other accounts

- **WHEN** an account signs out everywhere
- **THEN** the sign-ins and grants of every other account keep working

#### Scenario: Not signed in

- **WHEN** a request without a valid token calls `POST /api/v1/me/sign-out`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and nothing ends

#### Scenario: Retried sign-out

- **WHEN** a sign-out that kept the current device is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned and a device that signed in since stays signed in

### Requirement: App passwords and access tokens are a separate choice

Signing out SHALL leave app passwords and personal access tokens working unless the request carries `revoke_app_credentials` true. An account's own sign-out then deletes them in every household; an administrator's deletes only those of the administrator's household.

#### Scenario: Not chosen

- **WHEN** an account signs out everywhere without `revoke_app_credentials`
- **THEN** its app passwords and personal access tokens still authenticate

#### Scenario: Chosen

- **WHEN** the request carries `revoke_app_credentials` true
- **THEN** the account's app passwords and personal access tokens no longer authenticate

### Requirement: An administrator signs a member out of the household

A member with `manage_members` SHALL be able to sign out another member they may manage through `POST /api/v1/household/members/{account}/sign-out`, from a first-party app and with authentication within the last 10 minutes. It SHALL end the member's grants bound to that household. The membership and the member's role SHALL stay.

#### Scenario: Administrator signs a member out

- **WHEN** an admin with recent authentication sends the request for a `member`
- **THEN** the response is 204, the member's access tokens for that household get 401 with problem type `urn:stube:problem:unauthenticated`, and the member is still listed with the same role

#### Scenario: Member cannot sign others out

- **WHEN** a `member` or `guest` sends the request for another member
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing ends

#### Scenario: Administrator and owner

- **WHEN** an `admin` sends the request for an `owner` or another `admin`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing ends

#### Scenario: Sign-in too old

- **WHEN** the administrator authenticated more than 10 minutes ago
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and nothing ends

#### Scenario: Not a member

- **WHEN** the target is not a member of the current household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Own account

- **WHEN** the target is the caller
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and nothing ends

#### Scenario: Retried request

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned and a sign-in the member made since still works

### Requirement: The household needs a new sign-in

After an administrator signed a member out, the household SHALL accept only sign-ins of that member made later. This covers authorization requests, refreshes, token exchanges and access tokens.

#### Scenario: Browser still signed in

- **WHEN** the member's browser, still signed in to Stube, asks for a grant for that household
- **THEN** the member has to sign in again first

#### Scenario: Silent request

- **WHEN** the same request carries `prompt=none`
- **THEN** the client gets the OAuth error `login_required`

#### Scenario: Device switched to another household

- **WHEN** a device that was bound to another household during the sign-out exchanges its token for this one
- **THEN** the token endpoint answers `invalid_grant`

#### Scenario: New sign-in

- **WHEN** the member signs in again
- **THEN** the new grant works for that household

### Requirement: Other households are not affected

An administrator's sign-out SHALL NOT end the member's access to any other household, nor tell the administrator that the member belongs to one.

#### Scenario: Member of two households

- **WHEN** an owner of household A signs out a member who also belongs to household B
- **THEN** the member's grants, access tokens, app passwords and personal access tokens for B keep working, and the response is the same 204 as for a member of A alone

### Requirement: The screens say what ends

The web app SHALL offer both actions, each behind a confirmation. The confirmation SHALL say what ends and that app passwords and access tokens keep working unless the unticked choice is ticked. The administrator's confirmation SHALL name the person and the household.

#### Scenario: Own devices

- **WHEN** a person opens "Sign out everywhere" under Sessions and devices
- **THEN** "Keep this device signed in" is ticked and revoking app passwords and access tokens is not

#### Scenario: Member of the household

- **WHEN** an administrator chooses "Sign out" for a member under Members
- **THEN** the confirmation names the member and the household, and nothing ends before it is confirmed

#### Scenario: Not offered

- **WHEN** an administrator looks at their own row or at a member they may not manage
- **THEN** no "Sign out" action is shown there
