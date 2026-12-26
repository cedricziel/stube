# Tasks

Two PRs in this order, commit scope `photos`. Each task names the failing test that proves it, written first. The spec amendment is the first commit of PR 1.

## 1. PR 1: data, lookup, filling

- [x] 1.1 `scripts/geodata/generate.py` and `geodata.lock.json` (sources, dates, SHA-256); prove with `scripts/tests` generator test over a fixture of eight places and the check that the file's lock matches its inputs.
- [x] 1.2 `stube-geo` loads the file once and resolves coordinates; prove with `tests::the_shipped_data_names_the_cities_regions_and_countries_in_both_languages`, `tests::the_shipped_data_names_the_big_city_at_its_edges_and_a_town_beside_it_itself`, `tests::a_big_place_covers_more_than_a_small_place_beside_it`, `tests::between_two_big_places_the_one_the_coordinate_lies_more_inside_of`, `tests::between_fifteen_and_fifty_kilometres_only_region_and_country`, `tests::a_gap_between_two_countries_gives_nothing_but_a_city_near_still_does` and `tests::fields_between_two_countries_get_the_town_and_no_country`, `tests::a_synthetic_border_names_the_town_and_no_country` and `tests::the_shipped_data_stays_small`.
- [x] 1.3 `photos.extract` stores the place with the coordinates and clears it with them; prove with `extract::tests::the_place_follows_the_location_and_is_cleared_with_it` and `place::tests::a_coordinate_gets_english_names_and_the_country_code`.
- [x] 1.4 Migration 16 (`place_geoname`, `place_version`, schema only, rollback stated) and `photos.geocode-backfill` (per household, 200 a run, resumable, idempotent, never reads a file); prove with `geocode::tests::the_backfill_fills_only_what_is_missing_and_is_resumable`, `geocode::tests::a_photo_filled_with_an_older_version_is_filled_again`, `geocode::tests::a_library_is_filled_page_by_page_and_then_left_alone` and `geocode::tests::the_backfill_runs_every_hour_for_each_household`.
- [x] 1.5 `[modules.photos.geocoding]` dropped; the status reports no dataset step; third-party notice and docs carry the GeoNames attribution; prove with `config::tests::an_old_geocoding_section_is_accepted_and_ignored`.
- [x] 1.6 The asset detail carries `country_name` beside the ISO code and both clients show it (code as fallback); prove with `assets::tests::the_place_names_its_country_for_people_and_keeps_the_code`, the web test `asset-details.test.ts` and `owner_album_contents_client_test.dart` `photo_info_shows_the_country_by_its_name_and_falls_back_to_its_code`.

## 2. PR 2: the words in search

- [ ] 2.1 The document holds the place words exactly when the asset detail shows the place; prove with `search::tests::the_document_holds_the_place_words_the_detail_shows` (replaces `no_place_location_or_source_in_document`).
- [ ] 2.2 Photos declares document version 3; a filled photo is found by its country with nobody acting, also when filled after the raise; prove with `photos_search::a_photo_filled_after_the_raise_is_found_by_its_place_without_anyone_acting`.
- [ ] 2.3 Cleared and moved locations, a member without `library`, a link visitor and a shared-album member follow the rule; prove with `photos_search::a_place_does_not_find_what_the_member_may_not_see` and `a_shared_album_member_finds_a_place_exactly_when_the_detail_shows_it`.
