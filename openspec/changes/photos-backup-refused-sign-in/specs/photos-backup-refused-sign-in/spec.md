## ADDED Requirements

### Requirement: A refused fresh sign-in stops the run

When the server refuses a backup request as unauthenticated, the app SHALL refresh the token and resend once. If it refuses the fresh token too, the whole run SHALL stop. No item SHALL be marked failed or left out and no attempt SHALL be used.

#### Scenario: Every append is refused

- **WHEN** the server answers every append with `401` `urn:stube:problem:unauthenticated`
- **THEN** one refresh and two appends are made
- **AND** the item stays uploading with no attempt used

#### Scenario: The refreshed token is accepted

- **WHEN** only the first token is refused
- **THEN** the run backs everything up

### Requirement: A refused backup request keeps the person signed in

A second refusal of a backup request SHALL NOT sign the person out. Requests outside a backup run SHALL behave as before. A refresh that the server refuses SHALL still end the session.

#### Scenario: Refused twice

- **WHEN** the server refuses a backup request and then its resend
- **THEN** the person stays signed in

#### Scenario: The session has ended

- **WHEN** the server refuses the refresh
- **THEN** the session ends as before

### Requirement: The Backup page says why and retries

After such a stop the Backup page SHALL say that the server did not accept the sign-in, that nothing is lost and what to do, in English and German. "Back up now", opening the app and the next automatic run SHALL each try again, and the message SHALL go after a success. It SHALL count for the stuck-backup notice.

#### Scenario: The next run goes through

- **WHEN** the server accepts the sign-in again and a run finishes
- **THEN** the message is gone without anything being cleared

### Requirement: The iOS background upload resends once per wake

A background chunk refused as unauthenticated SHALL be resent at most once per wake, with a freshly forced token. Without one, because the refresh could not happen, it SHALL NOT be resent in that wake. Refused sends SHALL NOT count towards giving an upload up as stalled. A resend refused too, while its token is still valid, SHALL stop the run with the same message and leave no chunk with the system.

#### Scenario: The refresh cannot happen

- **WHEN** a chunk comes back `401` and the server cannot be reached for a refresh
- **THEN** nothing is resent and the refused token is not sent again
- **AND** a later wake tries the refresh again

#### Scenario: A refused resend

- **WHEN** a chunk sent with a fresh token comes back `401`
- **THEN** no further chunk is handed over in that wake
- **AND** no attempt is used
