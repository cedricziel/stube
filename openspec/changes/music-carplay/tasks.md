## 1. Native Music app prerequisite

Requires: music group 11 ("Visible-track set and library REST"); music group 13 ("Original streaming and artwork delivery"); music group 18 ("Favourites, ratings, plays, now playing and queue over REST"); music group 25 ("OpenAPI and Dart client").
Requires: mobile-apps group 6 ("Identity: per-app redirects and app links (amendment A1, scope `server`)"); mobile-apps group 8 ("stube_core: token storage and refresh (scope `sdk`)"); mobile-apps group 9 ("stube_core: household switching and sign-out (scope `sdk`)").

- [ ] 1.1 Land the dedicated iOS app and native-capable phone playback session in the prerequisite change. Require `music_callback_returns_only_to_music`, `phone_playback_survives_lock`, and `phone_restores_visible_queue_paused` there. Record whether the phone supports authorized local downloads and which offline policy applies before wiring Downloads into CarPlay.

## 2. Scene, browsing, and controls

Requires: music-carplay group 1 ("Native Music app prerequisite").

- [ ] 2.1 Attach the scene to the shared phone session from either launch order. Prove with `carplay_first_uses_phone_session`, `duplicate_scene_attach_has_one_observer`, and `reconnect_preserves_queue_and_position`.
- [ ] 2.2 Show Albums and eligible Downloads with native loading, empty, unavailable, and offline states. Prove with `vehicle_limits_bound_rows_and_sections`, `album_selection_starts_at_selected_track`, and `denied_album_exposes_no_metadata`.
- [ ] 2.3 Publish Now Playing and handle supported remote commands through the shared session. Prove with `artwork_arrival_does_not_delay_audio`, `one_remote_next_advances_one_track`, `unsupported_seek_is_disabled`, and `interruption_resumes_only_eligible_playback`.

## 3. Authorization and offline

Requires: music-carplay group 2 ("Scene, browsing, and controls").

- [ ] 3.1 Bind templates, commands, and late responses to the active account and household. Prove with `denied_track_exposes_no_audio_or_artwork`, `switch_discards_prior_session_callbacks`, `revoked_access_clears_now_playing`, and `rejected_sign_in_clears_car_state`.
- [ ] 3.2 Use only complete, eligible local media during a network failure and validate cached access on recovery. Prove with `offline_plays_only_authorized_downloads`, `empty_offline_state_preserves_queue`, `network_return_removes_revoked_items`, and `source_unavailable_honours_retry_after`.

## 4. Verification and release readiness

Requires: music-carplay group 3 ("Authorization and offline").
Requires: mobile-apps group 27 ("Store readiness without release (scopes `app-photos`, `ui`)"); mobile-apps group 28 ("Device integration suites, CI and build artifacts (scope `ci`)").

- [ ] 4.1 Run the session and adapter tests on CI with a disposable Music library containing visible and denied items. Prove the ordinary phone build path with `phone_build_without_carplay_supports_playback`. Treat these tests as app evidence while entitlement approval is pending.
- [ ] 4.2 After product approval of the bundle ID, signing setup, and entitlement request, coordinate with the Fastlane owner. Require Apple approval for the intended profile and validate the signed app and profile match with `carplay_entitlement_matches_signed_music_target`. Prepare review notes and demo account access. TestFlight or App Store submission requires separate authorization.
- [ ] 4.3 On Apple's CarPlay Simulator with an entitled development build, verify `carplay_simulator_browse_and_resume`. Confirm the icon, CarPlay-first launch, album selection, artwork and time updates, and reconnect without autoplay. Exercise compact and wide layouts, light and dark appearance, and touch and rotary input.
- [ ] 4.4 On a parked vehicle or physical aftermarket head unit, verify `head_unit_controls_and_recovery`. Start from a locked, previously unlocked iPhone. Confirm audible output, supported steering-wheel buttons, call interruption and recovery, loss and restoration of the route, and wired and wireless reconnect where supported. Drop and restore server connectivity. Verify eligible offline playback or the empty offline state, and confirm denied media stays hidden. Record the app SHA, iOS version, head-unit model, connection mode, and observed results.
- [ ] 4.5 Document the device checks in the project `verify` skill and run it and `make check` in isolated CI. Record the automated results separately from entitled simulator and physical-head-unit acceptance.
