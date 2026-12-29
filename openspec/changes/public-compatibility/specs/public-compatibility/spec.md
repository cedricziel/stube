## ADDED Requirements

### Requirement: Publish evidence for compatibility

The website SHALL publish searchable client and standard tables from the same data as the repository guide and link them to the published roadmap.

#### Scenario: Check an existing app
- **WHEN** a reader searches for Finder and selects fixture coverage
- **THEN** the WebDAV write fixture appears without claiming a verified client run

#### Scenario: Browse without scripts
- **WHEN** scripting is disabled
- **THEN** the full tables and roadmap remain reachable from the homepage

#### Scenario: Reject unreliable output
- **WHEN** a verified result lacks versioned evidence or the generated guide is stale
- **THEN** the website build fails
