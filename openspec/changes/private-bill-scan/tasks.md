# Tasks

## 1. Review the camera scan

- [x] 1.1 Start with `test_correct_supplier_keeps_printed_phrase` and `test_cancel_or_empty_scan`. Recognize a bounded local image and review the transcript before upload.

## 2. File and find a bill in Home

- [x] 2.1 Start with `test_private_pair`, `test_shared_home_viewer_cannot_read_either_file` and `test_failed_write_stops`. Encrypt locally and save only to a new Home folder over authenticated WebDAV and report partial writes.
- [x] 2.2 Start with `test_find_in_own_home`, `test_short_read` and `test_unreadable_transcript_preserves_matches`. Match across lines without fetching images, document scan through download and demonstrate with two synthetic members.
- [x] 2.3 Run focused tests, make spec-check and the verify skill. Require applicable CI and independent review before merging.

## 3. Find and export from Files

- [x] 3.1 Start with `finds a printed phrase locally and exports the original` and `clears matches when export is denied`. Reuse Home and the Linux pair format in a consent-based dialog.
- [x] 3.2 Run focused Files checks, spec validation and verify before PR. Require CI and isolated review.

## 4. File a reviewed scan from Files

- [x] 4.1 Start with `files only the encrypted photo and confirmed transcript` and `does not upload when Home is shared`. Require an explicit action after local review.
- [x] 4.2 Run focused browser checks, spec validation and verify. Require CI and isolated review.

## 5. Recognize printed text in Files

- [x] 5.1 Start with `recognizes a printed charge only on request`. Bundle English OCR locally, with no network service.
- [x] 5.2 Verify the bundle, browser tests and specs. Require verify, CI and isolated review.

## 6. Start in the browser and export ciphertext in Hub

- [x] 6.1 Start with `requires confirmation and reselection of a generated key` and `passes only the encrypted original ID to Hub`. Keep device-local keys out of the bridge.
- [x] 6.2 Check the built bundle in the touch host, run focused checks and verify. Require CI and isolated review.

## 7. Export the original inside Hub

- [ ] 7.1 Start with `shares only the original image inside Hub` and `refuses a revoked Hub export`. Verify exact bytes, cancellation, retry and denial without a bridge or browser fallback.
- [ ] 7.2 Verify Files, the built touch host, OpenSpec and a disposable server. Require isolated review and green CI. Track system sheet evidence on #1831.
