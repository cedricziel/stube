# Tasks

Two PRs, commit scope `photos`. Each task names the failing test that proves it, written first.

## 1. Geocoding (PR 1)

- [ ] 1.1 A coordinate resolves to nearest city within 50 km, region and ISO country from the dataset; none beyond 50 km; prove with `geocode::tests::resolves_the_nearest_city_within_fifty_kilometres`.
- [ ] 1.2 `photos.extract` stores the place with the coordinates and clears it with them when the member cleared the location; prove with `extract::tests::place_follows_the_location_and_is_cleared_with_it`.
- [ ] 1.3 Without the dataset nothing is stored and `GET /status` reports geocoding off; prove with `status::tests::geocoding_is_off_without_the_dataset`.
- [ ] 1.4 `photos.geocode-backfill` fills photos with coordinates and no place, bounded per run, and never overwrites; prove with `geocode::tests::the_backfill_fills_only_what_is_missing`.

## 2. Search (PR 2)

- [ ] 2.1 The ISO table names every country in German and English; prove with `places::tests::every_country_has_both_names`.
- [ ] 2.2 The document holds the place words exactly when the asset detail shows the place; prove with `search::tests::the_document_holds_the_place_words_the_detail_shows` (replaces `no_place_location_or_source_in_document`).
- [ ] 2.3 Photos declares document version 3; an old photo with a place is found by its country with nobody acting; prove with `photos_search::an_old_photo_is_found_by_its_country_without_anyone_acting`.
- [ ] 2.4 A cleared location and a member without `library` do not find the photo by place; prove with `photos_search::a_place_does_not_find_what_the_member_may_not_see`.
