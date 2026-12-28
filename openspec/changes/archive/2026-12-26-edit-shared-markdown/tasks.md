## 1. Edit exported directions in a loaded Files window

- [x] 1.1 Fail `edits_local_directions` and `keeps_denied_draft` in upload-window.test.ts. Open a local note and map offline, preserve the draft and upload only the edit on request. Document web and General steps.

- [x] 1.2 Fail `allows_the_same_draft_after_cancelling` and `resumes_local_note_after_revocation`. Recover the draft after cancellation and loss of folder access.

- [x] 1.3 Fail `never_uploads_maps_dropped_or_pasted_into_the_editor`. Keep device attachments out of folder uploads while editing.

## 2. Open a managed note directly

- [x] 2.1 Fail `opens_managed_note` including denied reads. Load the selected note into the editor without leaving Files.

- [x] 2.2 Fail `dismisses_note_actions_when_hub_changes_folders`. Dismiss stale touch actions so a selected note cannot be copied to another destination by navigation.

- [x] 2.3 Fail `overlapping_presses_cannot_reopen_old_note_actions`. Cancel the earlier press when another pointer lands before navigation.

## 3. Preserve concurrent edits through MCP

- [x] 3.1 Fail `write_renames_on_request` for MCP and REST collision, retry and denial. Keep fail as default and private writes protected.
- [x] 3.2 Run focused checks, verify and applicable required CI. Record cross-client and device evidence and gaps.

## 4. End stale web access to open notes

- [x] 4.1 Fail `ends_other_tab` for account-menu sign-out and household switch in Chromium. Keep the second page on failed requests. Test restored pages. Run shell checks, spec checks and verify.
- [x] 4.2 Fail `warns_before_restart`, fresh history restore and blocked-storage tests. Keep work on cancel or unchanged history. Hide the previous desktop even if navigation stalls.
- [x] 4.3 Fail `restarts a cached page after a failed marker write`. Invalidate the stored baseline even when a live broadcast is missed.

## 5. Recover a draft after closing Files

- [x] 5.1 Fail `recovers_encrypted_draft` in the Hub host after reload and `isolates_draft` in Chromium. Save a private snapshot explicitly, unlock only within its original scope, refuse stale replacement and allow confirmed removal.
- [x] 5.2 Run the focused browser, module and spec checks and verify. Keep physical iPhone and iPad proof separate from simulated touch input and require green CI.
- [x] 5.3 Fail `replaces_atomically` and extend `recovers_encrypted_draft`. Preserve the previous snapshot on failure and invalidate stale confirmation.
- [x] 5.4 Fail `retries_recovery` on a failed bundle request. Retry in place, remove stale confirmation on failed replacement and detect changes from another page.
- [x] 5.5 Extend `retries_recovery` to remove a snapshot during replacement. Preserve the warning when another window wins.
