## Purpose

Let a household member check a phone's latest backup report away from the device.

## ADDED Requirements

### Requirement: Private phone reports

Photos SHALL keep only the latest report per household, account and enrollment, with scan times, completion and aggregate resource counts. It SHALL exclude media identifiers, names, credentials and OS permission details.

#### Scenario: Another client reads the same report
- **WHEN** the phone submits a report and the same member requests it over GET and MCP
- **THEN** both return identical summaries and another account or household sees none of them

#### Scenario: Replay
- **WHEN** a POST is retried with the same Idempotency-Key or an older observation arrives late
- **THEN** no report is duplicated and the newer observation stands

#### Scenario: Denial
- **WHEN** a caller lacks the required Photos scope
- **THEN** the gateway denies the operation with HTTP 403 and urn:stube:problem:forbidden and MCP denies the read

#### Scenario: Invalid fields
- **WHEN** a member posts a negative count or extra field
- **THEN** HTTP 400 urn:stube:problem:validation leaves the report unchanged

### Requirement: Recovery on the source phone

Web and app SHALL distinguish missing or stale reports, incomplete runs and resources waiting, failed or skipped, and direct people to Backup on the phone for details and retry.

#### Scenario: Interruption and recovery
- **WHEN** an interrupted run follows a completed scan
- **THEN** both clients show the interruption until a newer completed scan and warn at 24 hours without a recent completion

#### Scenario: Revocation
- **WHEN** a refresh loses authorization
- **THEN** the client clears the report and offers no remote access to the phone
