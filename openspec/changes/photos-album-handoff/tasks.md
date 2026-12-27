## 1. Make one suggestion available to the member

- [x] 1.1 Start with `album_suggestion_rest_and_mcp_match` and `album_suggestion_has_no_download_side_effect`. Exercise real gateway and MCP calls for owners and shared viewers, including an album titled like an instruction. Implement the two REST/tool pairs in Photos. Assert exact schemas, no share or download issuance and no sensitive output.
- [x] 1.2 Prove `album_suggestion_is_private_and_expires`, `album_retry_cannot_replace_or_extend` and `album_suggestion_rechecks_access` with a controlled clock, parallel writes, a full store, malformed input, missing scope or approval, link access, different accounts sharing the same album, another household and instance, and revocation before retry or read. Repeat REST with the same Idempotency-Key and MCP with the same arguments. Verify no reserved retry field is advertised.
- [x] 1.3 Regenerate via `make api-client`, run `make api-check` and update Photos contribution guidance. Run focused parity tests, strict specs, `verify` and required CI.

## 2. Open and save from web Photos

- [x] 2.1 Prove `web_review_opens_only_confirmed_album` and `web_cancel_or_revoke_stays_put` with duplicate names, keyboard cancellation, stale responses, changed account, expiry and revoked access. Add explicit review to Albums using existing controls and local routing. Assert zero download requests before Download.
- [x] 2.2 Prove `web_confirmed_album_zip_matches_selection` using distinct synthetic originals and a denied repeat. Check exact ZIP entries, original bytes and omission behavior. Update the guide, review Day and Evening, run affected web and guide tests, `verify` and required CI.

## 3. Open and save inside Apple Hub

- [x] 3.1 Prove `hub_review_binds_account_household_and_album` and `hub_review_cancel_or_switch_discards_reply`. Reuse the generated client and native Photos views. Cover same-origin accounts, a retired mount, disabled Photos and a changed suggestion. Assert no browser, sign-in switch or picker on review.
- [x] 3.2 Prove `hub_review_then_save_requires_second_action` and `hub_revoked_save_never_publishes` at iPhone, iPad and Mac sizes. Cover a shared viewer, lost access, cancelled picker and scratch cleanup. Update guidance and UI skill, review both themes and run strict analysis, visuals and guide checks.
- [x] 3.3 Record `album_handoff_cross_client_round_trip` in [#1833](https://github.com/cedricziel/stube/issues/1833#issuecomment-8109828364) with one synthetic household, a second denied account, exact duplicate-title IDs and byte comparisons through API, MCP suggestion, web and Apple Hub. Repeat after revocation. Distinguish host tests from physical Files and native Mac panel evidence. Run focused checks, `make check` for combined coverage, `verify` and required CI.
