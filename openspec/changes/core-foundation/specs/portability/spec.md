# Spec Delta

## Purpose

Lets a household or an account take the data of every module that contributes an exporter or keeps its data in Records out of Stube in standard formats that other software reads without Stube.

## ADDED Requirements

### Requirement: Modules export their data in standard formats

A module SHALL be able to contribute an exporter that writes a household's or one account's data into its own folder of the archive, in standard formats (for example iCalendar RFC 5545, vCard RFC 6350, original files with XMP sidecars), and MAY contribute an importer for the same formats.

#### Scenario: Calendar export

- **WHEN** a household export runs and `calendar` contributes an exporter
- **THEN** the archive's `calendar/` folder holds one `.ics` file per event series, valid per RFC 5545

### Requirement: Records leave with the account that owns them

For a module that keeps its data in Records and contributes no exporter, the core SHALL write the collections that the account owns into the module's folder of an account export, each with a `schema.json` and a `rows.jsonl` that name its fields. This holds for modules from outside too, so their authors need no code for it. A household export SHALL hold a fixed note instead, because every collection belongs to one member.

#### Scenario: Records of an installed module

- **WHEN** a member who owns two collections of the installed module `inventory` exports their account
- **THEN** the archive has both, with every row, under `inventory/`

#### Scenario: Records of somebody else

- **WHEN** a member exports their account and can read a collection that another member owns
- **THEN** the archive does not have that collection

#### Scenario: Household export

- **WHEN** the owner exports the household
- **THEN** the folder of `inventory` holds only the note, which is the same whether or not anyone has records

### Requirement: Exports are requested and run as jobs

`POST /api/v1/exports` with `{"scope": "household" | "account"}` SHALL answer `202` with an export `id` and `status`, and build the archive in a background job. A household export requires the household owner; an account export covers the caller's own data in the current household. It SHALL accept an `Idempotency-Key`.

#### Scenario: Owner exports the household

- **WHEN** the owner of household A requests a household export
- **THEN** the response is `202` with an export id and `status` = `pending`

#### Scenario: Non-owner requests a household export

- **WHEN** an `admin` who is not an owner requests a household export
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden` and no job starts

#### Scenario: Member exports own data

- **WHEN** a `member` requests an account export
- **THEN** the response is `202` and the archive will contain only data the member owns

#### Scenario: Retried with the same key

- **WHEN** the owner retries the export request with the same `Idempotency-Key`
- **THEN** the response repeats the same export id and only one job runs

### Requirement: Export archives need no Stube to read

The archive SHALL be a ZIP file with a top-level `manifest.json` (Stube version, creation time, scope, household, and per module its folder, formats and standards) and one folder per exported module. Every installed module that is not exported SHALL be listed in the manifest with `exported: false` and a `reason`: `no-exporter` when nothing exports it, `instance-disabled` when the instance configuration disables it.

#### Scenario: Archive layout

- **WHEN** a household export with `files` and `contacts` completes and `music` has no exporter
- **THEN** the ZIP contains `manifest.json`, `files/` and `contacts/`, and the manifest lists `music` with `exported: false` and `reason` = `no-exporter`

#### Scenario: Instance-disabled module

- **WHEN** a household export completes while `calendar` is disabled in the instance configuration and `m_calendar` still holds rows of the household
- **THEN** the ZIP has no `calendar/` folder and the manifest lists `calendar` with `exported: false` and `reason` = `instance-disabled`

### Requirement: Only the requester can fetch an export

`GET /api/v1/exports/{id}` SHALL return the export status, and when it is complete a link to download the archive. Exports SHALL be readable only by the account that requested them and SHALL expire 7 days after completion.

#### Scenario: Download

- **WHEN** the requesting owner fetches a completed export
- **THEN** the response is `200` with `status` = `complete` and a download link

#### Scenario: Another member's export

- **WHEN** a different member of the household fetches that export id
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`

### Requirement: Expired exports are unreachable and removed

Expiry SHALL be enforced at request time: from 7 days after completion the status and the download link answer `404` whether or not the cleanup job has run. The cleanup job SHALL delete the stored archive (release its blob reference so blob storage removes it) and then the export row.

#### Scenario: Expired export

- **WHEN** the owner fetches the export 7 days after completion, before the cleanup job has run
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`, and the download link answers `404` too

#### Scenario: Cleanup removes the archive

- **WHEN** the cleanup job processes an export older than 7 days
- **THEN** the blob reference of the archive is released, blob storage no longer holds the archive, and the export row is deleted
