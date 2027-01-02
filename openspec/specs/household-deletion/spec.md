# household-deletion Specification

## Purpose

Delete a household's data for good 30 days after its owner deleted it, say so before, and let whoever runs the server bring it back until then.

## Requirements

### Requirement: A deleted household is gone after 30 days

The core SHALL delete a household's data 30 days after its owner deleted it: every row with its `household_id` in the core's tables and in those of every module, its stored files and its open uploads, and at last the household itself. This SHALL include modules that are off or no longer installed. For a household that was deleted before the server knew this rule, the 30 days SHALL start with the update.

#### Scenario: 30 days have passed

- **WHEN** household H was deleted 30 days ago and the daily job runs
- **THEN** no table contains a row of H, and neither its folder of stored files nor its folder of open uploads exists

#### Scenario: 29 days have passed

- **WHEN** H was deleted 29 days ago and the daily job runs
- **THEN** nothing of H is deleted, and a request with an earlier sign-in to H is still refused with 401 `urn:stube:problem:unauthenticated`

#### Scenario: Deleted before the update

- **WHEN** H was deleted 90 days before the update and the job runs on the first night
- **THEN** nothing of H is deleted until 30 days after the update

#### Scenario: A module is no longer installed

- **WHEN** H has rows of a module that the server no longer has
- **THEN** they are deleted with the rest

### Requirement: Only the deleted household is touched

The deletion SHALL leave other households, accounts, mounted folders and backups as they are.

#### Scenario: Same person and same content in another household

- **WHEN** H and K have the same member and the same file, and H is deleted for good
- **THEN** the rows and files of K are unchanged, and the person can sign in to K

#### Scenario: Mounted folder

- **WHEN** H had attached a mounted folder
- **THEN** Stube's rows about it are deleted and every file in the folder stays

#### Scenario: Household in use

- **WHEN** the deletion is called for a household that is not deleted
- **THEN** it refuses and changes nothing

### Requirement: An interrupted deletion is finished

A deletion that stops halfway SHALL go on at the next run until nothing is left. One household that cannot be deleted SHALL NOT keep others from being deleted.

#### Scenario: The server stops halfway

- **WHEN** the server stops after some of H's data was deleted
- **THEN** the next run deletes the rest

### Requirement: Whoever runs the server can undo a deletion

Until the deletion of its data starts, a command on the server's host SHALL bring a deleted household back with its members, roles and data. There SHALL be no other way to undo it. A command SHALL list the deleted households with the last day on which each can come back.

#### Scenario: Undo

- **WHEN** the operator restores H on day 20
- **THEN** its members can sign in again and find their data as it was

#### Scenario: Deleted again

- **WHEN** H is deleted, restored on day 20 and deleted again
- **THEN** its data stays for 30 days from the second deletion

#### Scenario: A moment after the deletion

- **WHEN** the operator restores H less than five minutes after its deletion
- **THEN** the command refuses, says when to try again, and changes nothing

#### Scenario: Too late

- **WHEN** the deletion of H's data has started
- **THEN** the command refuses and says why

#### Scenario: Nothing to undo

- **WHEN** the command names an unknown household or one that is not deleted
- **THEN** it refuses and changes nothing

### Requirement: Deletion ends every way in

Deleting a household SHALL revoke its sign-ins, share links, app passwords, access tokens and open invitations in the same transaction. This includes service accounts, sign-ins on a device that are not finished, and connected assistants. Mail and push messages that wait SHALL NOT be sent. An undo SHALL NOT make any of them valid again. Those of other households SHALL stay valid.

#### Scenario: Links after an undo

- **WHEN** H had a share link and an app password, was deleted and is restored
- **THEN** neither of them opens anything

#### Scenario: Not allowed

- **WHEN** an admin who is not an owner calls `DELETE /api/v1/household`
- **THEN** the response is 403 `urn:stube:problem:forbidden` and nothing is revoked

#### Scenario: Retried deletion

- **WHEN** the owner's request is sent again with the same `Idempotency-Key`
- **THEN** the day of the deletion does not change

### Requirement: The owner knows what will happen

Before an owner deletes a household, the web dialog SHALL say that everybody loses access at once, that the data is deleted for good after 30 days, who can undo it until then, and that backups and copies on devices are not deleted.

#### Scenario: Dialog

- **WHEN** an owner opens the dialog in English or German
- **THEN** it says all four, before the name of the household is typed

### Requirement: The log counts and names nothing

The server SHALL write one line when the deletion of a household's data starts and one when it ends, with the household's ID and counts only.

#### Scenario: Log of a deletion

- **WHEN** H is deleted for good
- **THEN** the log has both lines, and neither contains the household's name, a person, a file name or any content
