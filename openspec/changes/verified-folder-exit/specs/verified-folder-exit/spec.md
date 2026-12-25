# Spec Delta

## Purpose

Let a household member take a checked copy of trial files and uploaded phone originals away from Stube.

## ADDED Requirements

### Requirement: Verified local folder copy

Files web SHALL let a signed-in member in a supporting browser copy a managed folder's visible current files to a fresh local directory, preserving relative paths and existing copies. It SHALL compare each saved file with its listed BLAKE3, report the verified count and identify omissions or uncertain results without writing to Stube or contacting Nextcloud.

#### Scenario: Leave with edits and phone photos

- **WHEN** a member exports a trial tree containing a changed document, a new file and a phone original and repeats the export
- **THEN** both runs and any older destination copy survive and the verified files open independently with the expected bytes

#### Scenario: Lost access

- **WHEN** a folder listing or content read returns HTTP 404 with type `urn:stube:problem:not-found`
- **THEN** the known path is reported as incomplete, no denied bytes are copied and no hidden names are inferred

#### Scenario: Partial copy

- **WHEN** an external entry, occupied local path, changed listing, interrupted read, unavailable hash or mismatching saved file prevents verification
- **THEN** the member sees the affected path or scope and cannot mistake the result for a fully verified copy

#### Scenario: Display settings hide readable items

- **WHEN** a member exports a folder with readable dotfiles hidden in the Files view
- **THEN** the dialog warns before destination selection that hidden files and folders are included, and the same access checks apply to them

#### Scenario: Folder access changes during copying

- **WHEN** a refreshed listing returns HTTP 404 with type `urn:stube:problem:not-found` while the export is active
- **THEN** the dialog remains available to stop the copy or inspect its result, and subsequent denied reads cannot count as verified
