# Tasks

Two PRs in this order, commit scope `photos`. Each task names the failing test that proves it, written first. The spec amendment is the first commit of PR 1.

## 1. PR 1: data, lookup, filling

- [ ] 1.1 `scripts/geodata/generate.py` and `geodata.lock.json` (sources, dates, SHA-256); prove with `scripts/tests` generator test over a fixture of eight places and the check that the file's lock matches its inputs.
- [ ] 1.2 `stube-geo` loads the file once and resolves coordinates; prove with `gazetteer::tests::resolves_munich_cologne_vienna_rome_in_both_languages`, `a_village_gets_region_and_country_only`, `the_sea_and_a_border_gap_get_nothing` and `loading_takes_the_memory_the_pr_states`.
- [ ] 1.3 `photos.extract` stores the place with the coordinates and clears it with them; prove with `extract::tests::place_follows_the_location_and_is_cleared_with_it`.
- [ ] 1.4 Migration 16 (`place_geoname`, `place_version`, schema only, rollback stated) and `photos.geocode-backfill` (per household, 200 a run, resumable, idempotent, never reads a file); prove with `geocode::tests::the_backfill_fills_only_what_is_missing_and_is_resumable`.
- [ ] 1.5 `[modules.photos.geocoding]` dropped; the status reports no dataset step; third-party notice and docs carry the GeoNames attribution; prove with `config::tests::geocoding_is_not_configurable` and the notices check.

## 2. PR 2: the words in search

- [ ] 2.1 The document holds the place words exactly when the asset detail shows the place; prove with `search::tests::the_document_holds_the_place_words_the_detail_shows` (replaces `no_place_location_or_source_in_document`).
- [ ] 2.2 Photos declares document version 3; a filled photo is found by its country with nobody acting, also when filled after the raise; prove with `photos_search::a_photo_filled_after_the_raise_is_found_by_its_place_without_anyone_acting`.
- [ ] 2.3 Cleared and moved locations, a member without `library`, a link visitor and a shared-album member follow the rule; prove with `photos_search::a_place_does_not_find_what_the_member_may_not_see` and `a_shared_album_member_finds_a_place_exactly_when_the_detail_shows_it`.
