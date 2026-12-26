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

### Requirement: Save an album inside Hub

Hub on iPhone and iPad SHALL offer the same album export in its native Photos tab, with the same authorization and cleanup rules. Android SHALL retain its existing copy action.

#### Scenario: Confirm in Hub
- **WHEN** a signed-in viewer confirms a nonempty album in Hub
- **THEN** the system picker receives the complete ZIP without opening a browser and cancellation reports no success

#### Scenario: Access changes during preparation
- **WHEN** the household or session changes or the archive returns 403 urn:stube:problem:forbidden or 404 urn:stube:problem:not-found
- **THEN** Hub offers no archive and removes staged data
