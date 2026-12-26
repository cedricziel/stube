## ADDED Requirements

### Requirement: Confirm an individual session in web Settings

Settings SHALL identify the current session and offer individual sign-out only for other sessions returned by the account's session list. Before sending a deletion it SHALL show the selected client and sign-in details and require confirmation.

#### Scenario: Check a session and cancel
- **WHEN** a member selects another session and cancels the confirmation
- **THEN** Settings sends no deletion and keeps both sessions visible

#### Scenario: Approve one sign-out
- **WHEN** the person confirms one session and identity responds with 204
- **THEN** Settings removes that row and leaves this device marked

#### Scenario: Identity declines the request
- **WHEN** identity returns HTTP 403 with problem type `urn:stube:problem:forbidden`
- **THEN** Settings reports the problem title and retains the row without claiming success

#### Scenario: Retry after a refusal
- **WHEN** the person tries again after a refusal
- **THEN** Settings requires confirmation again and targets the same selected ID using the existing DELETE contract
