## ADDED Requirements

### Requirement: Review the selected household in Hub

Hub SHALL offer the current household's member list in Settings, labeling roles as household roles independently of instance administration.

#### Scenario: Check the active household
- **WHEN** a signed-in member opens Household members
- **THEN** Hub shows the selected household, its members and roles without a browser handoff or revealing email addresses

#### Scenario: Refresh denied
- **WHEN** the server refuses a refreshed list with HTTP 403 and problem type `urn:stube:problem:forbidden`
- **THEN** the old roster disappears and the member sees a refusal

### Requirement: Remove a member in Hub

Hub SHALL offer an owner removal of every other member, and an admin removal of members and guests, each behind a confirmation that names the person and the household and says that nothing is deleted. Hub SHALL NOT claim a removal it has no confirmation of.

#### Scenario: Member left
- **WHEN** an admin confirms removing a member
- **THEN** Hub sends `DELETE /api/v1/household/members/{id}`, says the person was removed and reads the list again

#### Scenario: Not allowed
- **WHEN** the viewer is a member or guest, or an admin looking at an owner or admin, or at their own row
- **THEN** no removal is offered

#### Scenario: Role changed meanwhile
- **WHEN** the person's role, or the viewer's right to remove them, changed after the confirmation opened
- **THEN** Hub sends no removal, says why and shows the current list

#### Scenario: Refused
- **WHEN** the server answers 403 with problem type `urn:stube:problem:forbidden`
- **THEN** Hub says access was denied and reads the list again

#### Scenario: Reply lost
- **WHEN** the reply is lost and the person chooses to retry
- **THEN** Hub reads the list first, sends nothing if the member is gone, and says only that the person is no longer a member

### Requirement: Leave the household in Hub

Hub SHALL let a member leave the open household behind a confirmation that says what happens to their access, files and sign-in. Hub SHALL sign out and say the household was left only after the server confirms it.

#### Scenario: Leave
- **WHEN** a member confirms leaving and the server answers 204
- **THEN** Hub signs out and says which household was left

#### Scenario: Only owner
- **WHEN** the viewer is the only owner who is a person
- **THEN** Hub offers no leaving and says to make someone else an owner first

#### Scenario: Last owner refused
- **WHEN** the server answers 409 with problem type `urn:stube:problem:conflict`
- **THEN** the member stays signed in and Hub gives the same explanation

#### Scenario: Reply lost
- **WHEN** the reply is lost
- **THEN** Hub does not claim the household was left
