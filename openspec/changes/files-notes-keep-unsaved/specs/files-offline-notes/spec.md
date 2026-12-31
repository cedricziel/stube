## MODIFIED Requirements

### Requirement: Recover a private draft after closing Files

Web Files and Hub SHALL offer explicit encrypted device storage for a Markdown
snapshot. No passphrase, plaintext note, attachment or credentials SHALL be
persisted by this feature. Recovery SHALL never start a transfer. The only text
kept without a passphrase is unsaved text of Notes, under "Keep unsaved text on
the device".

#### Scenario: Recover directions after closing the window

- **WHEN** a signed-in traveler saves a locked draft, closes Files and returns to the same folder
- **THEN** the correct passphrase restores the saved name and text in the editor without uploading
- **AND** an incorrect passphrase, another account, household or folder cannot recover it
- **AND** a later explicit upload still checks current access and an unreadable folder returns HTTP 404 `urn:stube:problem:not-found`

#### Scenario: Protect an earlier save

- **WHEN** a different window has already saved a snapshot for the same folder
- **THEN** the editor cannot silently replace or delete that snapshot
- **AND** the member can explicitly confirm removal of the current device copy

#### Scenario: Update a locked snapshot safely

- **WHEN** a member explicitly confirms replacing the locked copy
- **THEN** a failed write preserves the previous snapshot
- **AND** later edits or another tab changing the copy invalidate the save confirmation

## ADDED Requirements

### Requirement: Keep unsaved text on the device

Notes SHALL keep text that the server has not confirmed on the device,
encrypted with a key that the browser does not give out, and SHALL delete it
once the server confirms exactly this text. It SHALL keep no saved note. Each
record SHALL belong to one server, account, household and draft. No text, title
or key SHALL appear in logs or error reports. The guide SHALL say that this does
not protect against someone who controls the browser or copies its data.

#### Scenario: The tab closes without a connection

- **WHEN** a person types without a connection, the page reloads or closes, and they open Notes again
- **THEN** the text is in the note, marked as not saved, and saves once there is a connection
- **AND** nothing of it stays on the device after that

#### Scenario: Typing goes on during a save

- **WHEN** the server confirms a text while the person has already typed more
- **THEN** the newer text stays on the device until it is confirmed too

#### Scenario: A new note that was never saved

- **WHEN** a new note has text but its creation was not confirmed
- **THEN** it comes back and is created once, also when the first request had reached the server

#### Scenario: Two tabs with the same note

- **WHEN** two tabs hold different unsaved text of one note
- **THEN** neither replaces or deletes the text of the other

#### Scenario: Somebody else changed the note

- **WHEN** text comes back and the note has a newer version
- **THEN** both changes are joined or both texts are kept, as in any save, and nothing is overwritten silently

#### Scenario: Another person signs in

- **WHEN** a different account or household is used in the same browser
- **THEN** Notes shows neither the text nor that there is any
- **AND** it is there again when the first person signs in to the same household

#### Scenario: A page that is not from Stube

- **WHEN** a stored file, or a page that a person or an assistant made, is opened in the browser
- **THEN** it can neither read the kept text nor use the key

#### Scenario: Access to the note ended

- **WHEN** the server answers HTTP 403 or 404 for the note of a kept text
- **THEN** the writer sees their own text and can copy it or save it as a new note where they may write
- **AND** it is deleted from the device once it is saved, or when the writer chooses to delete it and confirms
- **AND** nothing newer from the note is shown

#### Scenario: The browser refuses storage

- **WHEN** the browser does not store the text
- **THEN** the note can be written and saved as before
- **AND** Notes says that unsaved text is not kept on this device

### Requirement: Settle a save without an answer

Notes SHALL store a save on the device before sending it. Beside newer unsaved
text it MAY keep the text of one such save, and only until that save is
confirmed or refused.

#### Scenario: The page closes while a save is on its way

- **WHEN** the page closes after a save was sent and before its answer, and the person had typed more
- **THEN** the sent text is settled first with the same `Idempotency-Key`, and then the newer text is saved
- **AND** no second note appears and nothing of the sent text stays on the device after that

### Requirement: Ask before signing out with unsaved text

The web shell and Hub SHALL ask before a sign-out while the signed-in person has
unsaved text on the device, and SHALL offer to save it first. The question SHALL
say how many notes are affected, without titles, and the focus SHALL be on
Cancel. A session that
ended by itself SHALL delete nothing.

#### Scenario: Sign out and delete

- **WHEN** the person confirms the sign-out
- **THEN** their unsaved text of all their households is deleted from the device, and that of another person is not

#### Scenario: The sign-out fails

- **WHEN** the server does not confirm the sign-out, as without a network
- **THEN** the text stays and the person is told that they are still signed in

#### Scenario: Save first

- **WHEN** the person chooses to save first
- **THEN** Notes opens and sends the text, and they stay signed in

#### Scenario: The session expired

- **WHEN** the session ends without a sign-out by the person
- **THEN** the text stays and comes back after the same person signs in
