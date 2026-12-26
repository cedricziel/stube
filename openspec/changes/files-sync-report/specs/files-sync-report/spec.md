## ADDED Requirements

### Requirement: Private folder sync observations

Files SHALL expose the last client report for an owned live Home folder to its member through REST, MCP, web and General in-app Files. The report SHALL contain only a state, server receipt time and freshness. Clients SHALL distinguish missing or stale reports from a current observation and never imply verified success.

#### Scenario: Check from another client

- **WHEN** a signed-in owner submits a conflict and checks the folder through GET, files_sync_report, web and General
- **THEN** all show the same reported conflict and receipt time, marked stale after two minutes
- **AND** before the first report all show no report

#### Scenario: Access denied

- **WHEN** another authenticated account inspects or submits a report
- **THEN** REST and MCP reads and REST writes hide the folder with HTTP 404 problem type `urn:stube:problem:not-found` and both views withhold any prior report

#### Scenario: Membership removed

- **WHEN** a former member uses credentials for the household they left to read, submit or replay a report
- **THEN** authentication rejects the request with HTTP 401 problem type `urn:stube:problem:unauthenticated` before Files can disclose a report

#### Scenario: Retry a report

- **WHEN** a user repeats the same submission with the same Idempotency-Key
- **THEN** the receipt time stays unchanged and a newer report is not replaced
- **AND** a retry after folder removal with a valid session fails with HTTP 404 problem type `urn:stube:problem:not-found`
