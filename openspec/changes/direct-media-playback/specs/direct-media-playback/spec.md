## ADDED Requirements

### Requirement: Direct local preview
Files SHALL open authorized supported images, audio and video independently of indexing, with ranged audio/video delivery and native controls.

#### Scenario: Large home video
- **WHEN** a signed-in user opens a supported video larger than 64 MiB and seeks
- **THEN** playback uses partial content responses and resumes at the selected time without buffering the whole file first

#### Scenario: Photo before indexing
- **WHEN** a user opens a readable supported image before Photos ingestion
- **THEN** Files displays the image directly

#### Scenario: Access denied
- **WHEN** the current access context cannot read the object
- **THEN** the existing content authorization response conceals or denies access and returns no media bytes

### Requirement: Receiver handoff
Clients SHALL offer supported Google Cast and AirPlay receivers and preserve item-scoped authorization when handing off media.

#### Scenario: Start and stop
- **WHEN** a user selects a compatible receiver for a readable item
- **THEN** the receiver can display the image or play and seek the media within its authorized lifetime and stopping ends its grant

#### Scenario: Revoked or expired access
- **WHEN** a receiver requests bytes after revocation, expiry or loss of source permission
- **THEN** the receiver endpoint returns HTTP 404 with the existing not-found problem type and no media bytes

#### Scenario: Retry issuance
- **WHEN** the same principal retries issuance with the same Idempotency-Key through the authenticated REST API
- **THEN** only one live grant is created

#### Scenario: MCP cannot mint receiver credentials
- **WHEN** an MCP client lists tools or attempts to issue a grant, including under unattended-write approval
- **THEN** the host exposes no issuance tool, creates no grant and returns no bearer or receive URL through MCP tools or resources

#### Scenario: Grant requested for an unreadable item
- **WHEN** a signed-in principal requests a receiver grant for an item they cannot read
- **THEN** the API returns HTTP 404 with the existing not-found problem type and grant state remains unchanged
- **AND** the response contains no token

#### Scenario: Another principal attempts to revoke a grant
- **WHEN** a signed-in principal requests revocation of another principal’s grant
- **THEN** the API returns HTTP 404 with the existing not-found problem type and the MCP tool reports the equivalent not-found error
- **AND** the grant retains its prior state and expiry

#### Scenario: No receiver
- **WHEN** discovery is unsupported or the receiver cannot reach Stube
- **THEN** the user can continue playback locally
