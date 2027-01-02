# Spec Delta

## Purpose

Recover a private camera scan from a printed phrase without changing the image or sending it to an OCR service.

## ADDED Requirements

### Requirement: Review one scan locally

The client SHALL recognize one English JPEG or PNG locally and ask the member to accept or replace the first nonempty line as supplier before contacting Stube.

#### Scenario: Correct a supplier

- **WHEN** a member replaces a misread name and confirms
- **THEN** the UTF-8 transcript contains the corrected supplier and printed text and the original bytes are unchanged

#### Scenario: No permission or no usable text

- **WHEN** the image is unreadable, recognition fails or the member cancels
- **THEN** nothing is sent or saved

### Requirement: File a private pair

The client SHALL encrypt both files locally using a personal age identity, create a fresh opaque bill folder directly under the authenticated member's WebDAV Home over HTTPS and write the image before the transcript, both with create-only conditions.

#### Scenario: Save and export

- **WHEN** both writes succeed
- **THEN** the member sees the folder name and downloading and decrypting its original yields identical bytes

#### Scenario: Denial or retry

- **WHEN** authentication fails (401), writes are denied (403), folder creation collides (409) or a conditional write fails (412)
- **THEN** the client stops without overwriting, identifies any possibly incomplete folder and never retries into it
- **AND** WebDAV status codes apply, without RFC 9457 bodies or Idempotency-Key replay

### Requirement: Find the scan by printed words

The client SHALL match a nonempty phrase across line breaks and case in Home bill transcripts after local decryption and show the matching folder and supplier without downloading images.

#### Scenario: Find a charge

- **WHEN** the member searches for “meter service charge” split over two lines
- **THEN** the matching folder is identified even though its name contains none of those words

#### Scenario: A viewer of an already shared Home

- **WHEN** another account can read the parent folder before upload
- **THEN** only opaque filenames, sizes, timestamps and ciphertext are exposed and its own age identity cannot recover the supplier, printed words or original

#### Scenario: Another account without a share

- **WHEN** another member searches their Home or requests the same relative paths
- **THEN** no private hit, transcript or original is returned and missing WebDAV paths return 404

#### Scenario: An unreadable transcript alongside a match

- **WHEN** another transcript cannot be decrypted
- **THEN** the client preserves readable matches and warns that results are incomplete, while an authorization failure still stops the search

### Requirement: Retrieve encrypted bills in Files

Files SHALL require explicit local key selection and search confirmation and keep phrases, decrypted bytes and identities on the device.

#### Scenario: Search and export

- **WHEN** a member searches their Home with the matching identity and selects a result
- **THEN** Files decrypts the matching original only on export and offers the unchanged image

#### Scenario: Denied after search

- **WHEN** content access is revoked before export (Files 403 or concealed 404)
- **THEN** Files clears results and offers no download

### Requirement: Import a locally recognized scan in Files

Files SHALL accept a JPEG or PNG and text from the device's offline text recognition, suggest a supplier from the first line and require review and explicit confirmation before uploading either encrypted file.

#### Scenario: Confirm the corrected text

- **WHEN** a member imports an image, enters the recognized words, corrects the supplier and confirms
- **THEN** Files encrypts the unchanged image and corrected transcript locally for the chosen age identity and stores the pair under a fresh opaque Home folder

#### Scenario: Cancel or deny filing

- **WHEN** the member leaves before confirmation or the Home privacy guard is unavailable or denied (403 urn:stube:problem:forbidden)
- **THEN** Files sends no scan bytes

#### Scenario: A write fails after confirmation

- **WHEN** a guarded write fails or access is revoked
- **THEN** Files stops and identifies the potentially incomplete folder
- **AND** when the server answered `insufficient-storage`, Files says which storage is full, in the words of an upload
- **AND** a replay with the same Idempotency-Key uses Files replay and a fresh attempt creates a new folder without overwriting the first

### Requirement: Recognize the selected image on this device

Files SHALL start English OCR only on explicit request and present editable results before saving.

#### Scenario: Consent and review

- **WHEN** a member selects a clear English image and requests local recognition
- **THEN** the recognized words are editable before supplier review, with no scan upload

#### Scenario: Recognition is unavailable or cancelled

- **WHEN** local recognition fails or the dialog closes
- **THEN** no image or text is uploaded and recognition stops

### Requirement: Start without a terminal and save safely in Hub

Files SHALL offer explicit local key generation in a browser and label native ciphertext exports accurately.

#### Scenario: Make a dedicated key

- **WHEN** a browser member accepts the download warning
- **THEN** a fresh age identity downloads locally and no key is selected until the member chooses it

#### Scenario: Save an encrypted original in Hub

- **WHEN** a Hub member requests the encrypted original after local search
- **THEN** the host receives only the original's global ID and opens its native save dialog after authorizing the read

#### Scenario: Native save refused

- **WHEN** the host rejects access after a match
- **THEN** Files clears results and offers no decrypted fallback

### Requirement: Export a decrypted original inside Hub

On a Hub mount with system file sharing, Files SHALL offer an explicit decrypted export alongside encrypted save. It SHALL warn about location metadata and the destination, authorize a fresh read on each attempt and keep the key and plaintext off the network and the host bridge.

#### Scenario: Choose a destination

- **WHEN** a member requests a decrypted original after finding a bill
- **THEN** the system sheet receives only the locally decrypted original image with its exact bytes and the member chooses a destination without leaving Hub for a browser

#### Scenario: Cancel or lose access

- **WHEN** the person cancels, access is revoked, or the mount ends before handoff
- **THEN** Files reports no success, retains no prepared image for retry and never falls back to another export
- **AND** a refused read clears the matches without opening a sheet
