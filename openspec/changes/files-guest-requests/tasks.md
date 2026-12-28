# Tasks

## 1. Isolate submission credentials

- [x] 1.1 Start with `submission_link_has_only_submit_scope`, `submission_issuer_needs_edit` and `submission_role_rejects_members`. Allow a link-only submit role, keep it out of member changes and verify live credentials. This unblocks blind uploads.

## 2a. Restrict the submission route

- [x] 2a.1 Start with `submit_scope_is_route_specific` and restrict the gateway to the dedicated submission scope.

## 2b. Preserve the browser-only upload contract

- [x] 2b.1 Start with `browser_only_body_has_no_empty_client_method`. Permit an explicit generator exception to omit a browser-only operation whose required bytes the Dart client cannot send. Keep strict schema checks.

## 2c. Accept a file

- [x] 2c.1 Start with `two_guests_submit_without_reading`. Implement bounded, create-only Files uploads with replay, denial and expiry checks. Regenerate clients and update the module skill.

## 2d. Prove the submission boundary

- [x] 2d.1 Exercise `revocation_during_submission`, `expiry_during_submission_rolls_back_metadata`, `expired_submission_token_cannot_publish` and `submission_only_accepts_the_exact_folder` against real credentials and storage.

## 3. Manage requests

- [x] 3.1 Start with `creator_lists_only_own_links`, `creator_can_stop_request_after_losing_share` and `owner_link_parity`. Support paged creator review via REST and MCP and retain authenticated REST revocation. Regenerate clients.
- [x] 3.2 Start with `a_request_on_an_unseen_folder_stays_listed_and_revocable` and `opening_without_a_password_is_not_a_failed_attempt`.

## 4. Submit from a browser

- [x] 4.1 Start with `guest form never fetches children`. Serve the public form, handle closed links and show acknowledgement.

## 5. Request and stop collection in Files

- [x] 5.1 Start with `owner creates and revokes a request across folders`. Add expiry, copy and central revocation controls and document the workflow.
- [x] 5.2 Run the two-guest proof, focused checks, make check and verify. Require green applicable CI and independent review for each PR.

## 6. Bound a request

- [x] 6.1 Start with `parallel_submissions_cannot_pass_the_budget`, `a_links_bytes_and_uploads_per_minute_are_bounded`, `a_refused_submission_stores_no_blob` and `each_link_has_its_own_budget_and_a_closed_one_stays_closed`. Add the per-link budget and the guest page's full and busy messages.
- [x] 6.2 Start with `a_locked_folder_refusal_is_not_replayed` and `a_submission_is_named_when_the_numbered_names_are_taken`.

## 7. A guest page anyone can use

- [x] 7.1 Start with `a guest sends several files and can add more`, `says there is no space without saying whose or how much` and `public_share_page_has_no_referrer` (which now asks for `noindex`). Give the upload page the Stube mark, one choose button, progress, a thank-you and failures that say what to do.

## 8. Photos and short videos

- [x] 8.1 Add m_files.link_uploads. Start with `permanent_delete_revokes_share_links` (now also forgetting what the link delivered) and the module purge.
- [x] 8.2 Start with the tests in `tests/sharing/streamed.rs` and `a_slow_body_goes_on_and_a_stalled_or_endless_one_ends`. Stream submissions up to 100 MiB, hold bytes on the way and recognise retries.
- [x] 8.3 Start with `waits out a busy link and carries on by itself` and `moves progress within a file, guards leaving and keeps focus`. Let the guest page send up to 100 MB.
- [x] 8.4 Start with the Hub tests. Let Hub send up to 100 MiB without holding extra copies or cutting off a slow upload, and update the guide.
