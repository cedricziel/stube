# Saving Photos originals

## ADDED Requirements

### Requirement: Save an authorized album in Files

Stube Photos on iOS SHALL let the signed-in person export a visible nonempty album in place, using the existing authenticated archive contract and the system save picker.

#### Scenario: An album viewer saves originals
- **WHEN** a viewer confirms after reading that originals can include location
- **THEN** the app streams the ZIP, offers the completed file and reports a saved archive only after the picker confirms, explaining that the archive can list skipped items

#### Scenario: Access denied or revoked
- **WHEN** a link or unauthorized account receives 403 urn:stube:problem:forbidden or the address expires or is withheld with 404 urn:stube:problem:not-found
- **THEN** the app offers no file, clears temporary data and does not replay a stale address

#### Scenario: Interrupted or cancelled
- **WHEN** the person cancels, the session changes, storage fills or the transfer fails
- **THEN** the app releases scratch data, never claims success and never hands a partial file to the picker

### Requirement: Save selected originals in Files

Stube Photos and the native Photos tab in Hub on iOS SHALL offer the same confirmed ZIP export for 2–500 distinct items explicitly selected in the signed-in Library. Only the current accepted selection may be requested, including the original motion component of a Live Photo.

#### Scenario: Explicit selection across months
- **WHEN** a person selects two or more items and confirms the location warning
- **THEN** the request names only those asset IDs, without an album, and cancelling returns to the selection without claiming a save

#### Scenario: Selection becomes unreadable
- **WHEN** the selection changes, a selected item is no longer accepted, the session ends or the server plans fewer than the selected items
- **THEN** the app abandons the request before picker handoff and offers no stale or partial plan

#### Scenario: Single item or album contribution
- **WHEN** one item is selected or the picker is adding items to an album
- **THEN** the ZIP action stays hidden and single-original actions remain unchanged

### Requirement: Save an album inside Hub

Hub on iPhone and iPad SHALL offer the same album export in its native Photos tab, with the same authorization and cleanup rules. Android SHALL retain its existing copy action.

#### Scenario: Confirm in Hub
- **WHEN** a signed-in viewer confirms a nonempty album in Hub
- **THEN** the system picker receives the complete ZIP without opening a browser and cancellation reports no success

#### Scenario: Access changes during preparation
- **WHEN** the household or session changes or the archive returns 403 urn:stube:problem:forbidden or 404 urn:stube:problem:not-found
- **THEN** Hub offers no archive and removes staged data

### Requirement: Save Photos originals from Hub on Mac

Hub on macOS SHALL offer the same confirmed album and 2–500 item Library export through a native save panel, without a browser. The app SHALL retain its sandbox and use user-selected read/write access only for the chosen ZIP destination in this flow.

#### Scenario: Confirm one destination
- **WHEN** a signed-in viewer prepares a complete ZIP and confirms an unused ZIP filename in the save panel
- **THEN** Hub writes only that ZIP to the chosen file and retains no destination path or bookmark

#### Scenario: Cancel, denial or stale access
- **WHEN** the person cancels, the session becomes stale before publication, the destination already exists or is unsafe or the download returns 403 urn:stube:problem:forbidden or 404 urn:stube:problem:not-found
- **THEN** Hub reports no success, removes staging and leaves the destination unchanged

#### Scenario: The signed installer lacks permission to save
- **WHEN** the release lane inspects the signed Hub app inside the exported Mac installer containing this panel
- **THEN** it rejects a missing or false `com.apple.security.files.user-selected.read-write` entitlement before upload and retains the sandbox, network client, identity and debugger checks

### Requirement: Each export has its own name

Every ZIP the app offers, to Files on iPhone and iPad or to the save panel on Mac, SHALL be named after the album, or "Photos" for a selection, followed by the phone's local date and time, so that saving one export does not replace an earlier one. The title SHALL be cleared of path separators, control characters, names Windows reserves and a leading dot, and cut between characters to fit a file system; a title with nothing left SHALL give "Photos".

#### Scenario: Two exports to the same folder
- **WHEN** a person saves an album and later saves it again to the same folder
- **THEN** the two ZIPs have different names, such as `Hillside 2026-12-27 15.12.40.zip`

#### Scenario: A title that cannot be a file name
- **WHEN** an album is titled `../..` or `CON`
- **THEN** its ZIP is named `Photos` with the date and time

