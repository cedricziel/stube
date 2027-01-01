# Spec Delta

## Purpose

Let a member open and save Stube files from any app on iPhone, iPad and Mac, through the Files app, Finder and the system's file picker.

## ADDED Requirements

### Requirement: Stube is a place in Files and Finder

After a member turns it on in Hub, the system SHALL show one place named after the household with their Home and every shared space they can view as folders. It SHALL show the same files as Hub, the web, REST and MCP show the same member. Files of mounted folders SHALL be left out.

#### Scenario: Attach a document to a mail

- **WHEN** a member writes a mail on the iPhone, opens the file picker and chooses a document in a shared space
- **THEN** the document is downloaded and attached without opening Hub.

#### Scenario: A space of others

- **WHEN** a household has a shared space the member may not view
- **THEN** the place does not show it, and `GET /api/files/v1/spaces/{id}/changes` for it answers 404 with problem type `urn:stube:problem:not-found`.

#### Scenario: Approval on the Mac

- **WHEN** macOS keeps the place switched off until the member allows it
- **THEN** Hub says so and opens the right page of System Settings.

### Requirement: Changes appear

The place SHALL follow changes made elsewhere when the member looks at a folder and while Hub is open. When a change state is too old or what the member may see changed, it SHALL list again instead of showing old entries.

#### Scenario: Somebody adds a file

- **WHEN** another member adds a file to a shared space and the member opens that folder in Finder
- **THEN** the file appears.

#### Scenario: Space no longer shared

- **WHEN** the member loses access to a space while still in the household
- **THEN** its folder and the downloaded copies in it disappear at the next check.

#### Scenario: State too old

- **WHEN** a space answers 410 with problem type `urn:stube:problem:cannot-calculate-changes`
- **THEN** the folders are listed again and no entry is lost or doubled.

### Requirement: Saving never loses a draft

A save from any app SHALL become a new version of the file. A repeated save after a lost reply SHALL add nothing twice. When the file changed since the draft was started, the draft SHALL be saved beside it as a file of its own.

#### Scenario: Both changed it

- **WHEN** a member edits a document in Finder without a connection, another member saves the same document, and the Mac reconnects
- **THEN** the document holds the other member's version, and the draft lies beside it with a name that says where it was edited.

#### Scenario: Reply lost

- **WHEN** the reply to a save is lost and the same bytes are sent again with the same `Idempotency-Key`
- **THEN** the file has one new version.

#### Scenario: Large file interrupted

- **WHEN** the connection drops in the middle of a 2 GB upload
- **THEN** it goes on from the last part the server has.

#### Scenario: Name taken

- **WHEN** a new file has the name of another one in the folder
- **THEN** both exist under different names, and with equal bytes only one.

#### Scenario: Viewer of a space

- **WHEN** a member may only view a space
- **THEN** apps offer its files as read-only
- **AND** a write that still reaches the server answers 403 with problem type `urn:stube:problem:forbidden` and changes nothing.

#### Scenario: Permission taken away during an edit

- **WHEN** a member loses edit access before their draft is sent
- **THEN** the server refuses it, the draft stays on the device marked as not sent, and nothing in the space changes.

### Requirement: Organizing goes through the trash

A member SHALL be able to create folders, rename, move and trash. Trashing SHALL move the item to the trash of its space, where the web and Hub show it. Only an item already in the trash SHALL be deleted for good. The spaces themselves SHALL NOT be renamed, moved or trashed there.

#### Scenario: Restore a trashed file

- **WHEN** a member trashes a file in Finder and restores it on the web
- **THEN** it appears again where it was, with its versions.

#### Scenario: Trash without permission

- **WHEN** a member trashes a file in a space they may only view
- **THEN** the server answers 403 with problem type `urn:stube:problem:forbidden` and the file appears again.

#### Scenario: Renamed twice

- **WHEN** two members rename the same file at the same time
- **THEN** it has the name that reached the server first, and no content is lost.

### Requirement: More than a list

The place SHALL show previews and the trash. On a Mac whose system offers it, it SHALL also keep chosen files and folders downloaded, read only the needed parts of a large file and find files by name. On the Mac, one selected file or folder outside the trash SHALL offer **Open in Hub**, which opens it where its versions and sharing are.

#### Scenario: Keep a folder for a flight

- **WHEN** a member chooses **Keep Downloaded** for a folder on the Mac and then has no connection
- **THEN** every file in it opens, and edits are sent after reconnecting.

#### Scenario: Search

- **WHEN** a member searches the place in Finder for a word in a file name
- **THEN** the results are the files `GET /api/files/v1/search` returns to the same member, and none from spaces they may not view.

#### Scenario: Open in Hub

- **WHEN** a member chooses **Open in Hub** for a file and may no longer view it
- **THEN** Hub says that it is not available and shows nothing about it.

### Requirement: The place stays with its account

The place SHALL belong to the account and household Hub holds. Hub SHALL keep it while it holds that account, also while it asks to sign in again, and SHALL remove it once it holds none (sign-out, ended sign-in, lost token) or when it shows the signed-in screen of another person, server or household.

#### Scenario: Sign in again

- **WHEN** a member chooses **Sign in again** in Hub, then cancels, or signs in as the same person
- **THEN** the place stays.

#### Scenario: Somebody else signs in

- **WHEN** another person signs in to Hub, or the same person signs in on another server
- **THEN** the place is removed.

### Requirement: Access ends on the device

When the sign-in ends or Hub signs out, the place SHALL stop asking the server, and its downloaded copies SHALL be removed once the device learns of it. The place itself SHALL be removed unless that would delete drafts that were not sent. It SHALL NOT come back by itself.

#### Scenario: Ended from another device

- **WHEN** a member ends **Stube in Files and Finder** on the web while the iPhone is online
- **THEN** the next request answers 401 with problem type `urn:stube:problem:unauthenticated`, and the place disappears from the Files app.

#### Scenario: Draft not sent yet, on the Mac

- **WHEN** the sign-in ends while a draft waits to be sent
- **THEN** the place disappears, the draft is kept in a folder outside it, and Hub names that folder.

#### Scenario: Draft not sent yet, on the iPhone

- **WHEN** the sign-in ends while a draft waits to be sent
- **THEN** the place stays signed out with the draft in it, every unchanged copy is removed, and Hub offers to sign in again or to discard the draft.

#### Scenario: No connection to the server

- **WHEN** the server cannot be reached
- **THEN** the place stays, downloaded files open and the system tries again later.
