## ADDED Requirements

### Requirement: Read the active roster from Settings

Web Settings SHALL let a member review names, usernames and household roles in the current household without displaying email or administrative actions.

#### Scenario: Check membership before sharing
- **WHEN** a member opens the current household's roster
- **THEN** Settings shows the authorized member list and distinguishes household roles from server administration

#### Scenario: Access removed
- **WHEN** the person reopens the roster and identity responds with HTTP 403 and problem type `urn:stube:problem:forbidden`
- **THEN** the problem is visible and previous rows are absent
