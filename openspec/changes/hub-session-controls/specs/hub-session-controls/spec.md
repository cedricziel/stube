## ADDED Requirements

### Requirement: Manage personal sessions inside Hub

Hub SHALL list the signed-in member's sessions in Settings, mark this device, identify the client and sign-in time in accessible action names and require confirmation before deleting another session through identity.

#### Scenario: Confirm another session
- **WHEN** a member reviews another sign-in and confirms sign-out
- **THEN** Hub sends DELETE for that ID, reloads the list on 204 and keeps the current device signed in without leaving the app

#### Scenario: Decline confirmation
- **WHEN** the person cancels
- **THEN** Hub sends no DELETE

#### Scenario: Read or sign-out denied
- **WHEN** identity returns 403 with problem type `urn:stube:problem:forbidden` on list or delete
- **THEN** Hub shows the refusal without claiming success and allows reloading the list

#### Scenario: Retry after a failed sign-out
- **WHEN** a member reloads after an uncertain deletion
- **THEN** Hub issues only a GET and another deletion needs fresh confirmation for a listed session
