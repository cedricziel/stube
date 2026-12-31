## ADDED Requirements

### Requirement: The ledger does not block the app

The Photos app SHALL run the backup ledger's SQLite work on an isolate other than the one that opened the ledger. Each commit SHALL keep the journal and synchronous modes it had, and opening an existing ledger SHALL NOT create one.

#### Scenario: A slow statement

- **WHEN** a ledger statement takes a long time
- **THEN** the opening isolate keeps handling its own events meanwhile

### Requirement: A ledger that is done with holds nothing

Closing a ledger SHALL return only after its isolate has closed the file. A refused open SHALL leave the file closed and unchanged. When the opening isolate ends without closing, the open transaction SHALL be rolled back and the lock released.

#### Scenario: Close

- **WHEN** a ledger is closed, as at sign-out or an account switch
- **THEN** no handle on its file is left

#### Scenario: Another account's file

- **WHEN** a ledger of another account is refused
- **THEN** the refusal is the same as before and the file is closed

#### Scenario: A headless engine is destroyed mid-write

- **WHEN** the opening isolate is killed inside a transaction
- **THEN** another connection can write the ledger
