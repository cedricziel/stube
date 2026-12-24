# Tasks

## 1. Isolate submission credentials

- [x] 1.1 Start with `submission_link_has_only_submit_scope`, `submission_issuer_needs_edit` and `submission_role_rejects_members`. Allow a link-only submit role, keep it out of member changes and verify live credentials. This unblocks blind uploads.

## 2a. Restrict the submission route

- [x] 2a.1 Start with `submit_scope_is_route_specific` and restrict the gateway to the dedicated submission scope.

## 2b. Accept a file

- [ ] 2b.1 Start with `two_guests_submit_without_reading` and `revocation_during_submission`. Implement bounded, create-only Files uploads with replay, denial and expiry checks. Regenerate clients and update the module skill.

## 3. Manage requests

- [ ] 3.1 Start with `creator_lists_only_own_links`, `creator_can_stop_request_after_losing_share` and `owner_link_parity`. Support paged creator review via REST and MCP and retain authenticated REST revocation. Regenerate clients.

## 4. Submit from a browser

- [ ] 4.1 Start with `guest form never fetches children`. Serve the public form, handle closed links and show acknowledgement.

## 5. Request and stop collection in Files

- [ ] 5.1 Start with `owner creates and revokes a request across folders`. Add expiry, copy and central revocation controls and document the workflow.
- [ ] 5.2 Run the two-guest proof, focused checks, make check and verify. Require green applicable CI and independent review for each PR.
