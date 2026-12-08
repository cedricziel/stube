## 1. Direct Files previews
- [x] 1.1 Add large_video_seeks_via_partial_content and unauthorized_media_returns_no_bytes. Wire native audio/video to the authenticated content route through the shell SDK. Preserve link restrictions, photo preview and download fallback.
- [ ] 1.2 Browser verification follow-up (owner: Codex/T3 maintaining PR #415). Add browser coverage for `photo_before_ingestion` and `mp3_before_indexing`. On a disposable authenticated instance, upload a valid synthetic MP3 through Files with Music enabled and an empty library; verify actual playback advances `currentTime`, seeking changes position through the streaming Range/206 path, and Music remains unindexed. Record the tested app SHA and browser/environment.

## 2. Receiver authorization
- [ ] 2.1 Add grant_rechecks_source_access, grant_is_household_and_item_scoped and expired_grant_denies_range. Implement expiring grant storage, receiver reads, redaction and revocation.
- [ ] 2.2 Add issue_retry_is_idempotent, grant_issuance_has_rest_only_exemption, mcp_exposes_no_receiver_credentials and revoke_mcp_matches_rest. Update OpenAPI, generated Dart client and SDK guidance.

## 3. Client handoff
- [ ] 3.1 Add cast_handoff_preserves_position and cast_disconnect_resumes_locally. Integrate Cast sender controls and verify an image, song and video on a reachable receiver.
- [ ] 3.2 Add airplay_picker_when_supported and airplay_stop_ends_grant. Integrate supported Apple clients and verify on an actual receiver.
- [ ] 3.3 Add library_handoff_respects_shared_object_access when connecting Photos and Music. Verify denied cross-household reads on both adapters.
- [ ] 3.4 Run make check and the repository verify workflow; record device, codec and network coverage.
