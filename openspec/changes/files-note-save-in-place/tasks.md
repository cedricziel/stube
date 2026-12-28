## 1. Report the version a replace wrote

- [x] 1.1 Fail `replace_reports_its_version`: the PUT answers the `ETag` of its write, a replay repeats it, identical bytes keep the version, and stale, viewer and outsider calls change nothing.

## 2. Replace through MCP

- [ ] 2.1 Fail `replace_rest_mcp_parity`. Add `content_etag` to `files_read`, add `files_replace`, and cover replay, stale, missing version, viewer and outsider. Regenerate with `make api-client` if it changes.

## 3. Save in place in Files

- [ ] 3.1 Fail `saves_the_same_note_twice`, `keeps_both_after_a_concurrent_edit`, `keeps_the_draft_when_refused`, `retries_a_lost_reply` and `saves_a_copy_on_purpose`. Add Save note and Save a copy.

## 4. Keep the version with the draft

- [ ] 4.1 Fail `restores_the_base_version` and `continues_from_a_new_note`. Store the version in the locked copy and continue a new or copied note in place.
- [ ] 4.2 Update the guide, run focused web, Hub host and spec checks, and `verify`.
