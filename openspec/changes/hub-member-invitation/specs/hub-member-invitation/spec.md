## ADDED Requirements

### Requirement: Invite one ordinary member

Hub SHALL offer the current household's owners and admins a confirmed member invitation for one use within seven days and share it only on a separate action.

#### Scenario: Approve creation and choose a recipient
- **WHEN** a household manager confirms an invitation for the named household
- **THEN** Hub requests a one-use member link and makes the system share sheet available without displaying the secret URL

#### Scenario: Approval refused
- **WHEN** the person cancels or the server returns HTTP 403 with problem type `urn:stube:problem:forbidden`
- **THEN** cancellation makes no request and neither outcome offers a link to share

#### Scenario: Retry after an uncertain response
- **WHEN** the connection drops after creation and the person retries
- **THEN** all attempts use the same Idempotency-Key and identical body

#### Scenario: Invalid response
- **WHEN** the returned invitation points to another origin
- **THEN** Hub withholds the share action

#### Scenario: Retry window elapsed
- **WHEN** a manager retries after the gateway's 24-hour replay window
- **THEN** Hub sends no request under the expired key and requires separate confirmation for a new invitation
