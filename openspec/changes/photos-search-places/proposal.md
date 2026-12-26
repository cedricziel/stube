# Proposal

## Why

A family searches `Italien`, `Rom`, `Munich` or `Bayern` for the photos of a trip and finds nothing, although the phone wrote the coordinates into every file. Photos keeps the columns `place_city`, `place_region` and `place_country` and its design (D10) names an offline reverse geocoder, but no code fills them and no search document holds a place: on a test instance every photo has coordinates and no place name. The design's fetch step for the dataset (distribution 12.4) does not exist, and a feature that needs an operator step or a download at run time would not reach a household after a normal update.

## What Changes

Two PRs, commit scope `photos`.

**PR 1: the data, the lookup and filling places.**

- A helper crate `stube-geo` ships the data inside the server: one compressed file of every GeoNames place with at least 1 000 inhabitants (`cities1000`), its region and its country, with the English and the German name of each where they differ. A checked-in generator `scripts/geodata/generate.py` builds it from GeoNames `cities1000`, `admin1CodesASCII`, `countryInfo` and `alternateNamesV2`; it is run by us, never at build or run time. The sources' URLs, retrieval dates and SHA-256 sit beside the file in `geodata.lock.json`. GeoNames is CC BY 4.0: the attribution is added to the third-party notices and the Photos docs. No download, no configuration, no operator step; `[modules.photos.geocoding] dataset` is dropped.
- Lookup: the nearest place within 15 km gives city, region and country. Between 15 and 50 km it gives region and country only when every place within 50 km lies in one country; otherwise, and beyond 50 km (at sea, polar, far from any town), nothing, never a wrong city. Lookup is offline; no coordinate leaves the server.
- New photos get their place in `photos.extract`, with the coordinates, and lose it when the member clears the location. Existing photos get it from the coordinates already stored in `assets.latitude/longitude`, without reading a file: the recurring job `photos.geocode-backfill` (per household, 200 photos a run, ordered by id, a stored `place_version` makes it resumable and idempotent, nothing but an idle server is asked for). Migration 16 adds `place_geoname integer` and `place_version smallint` (schema only).

**PR 2: the place in search.**

- A photo document names the place the asset detail shows: city, region and country, each in German and English (`München Munich Bayern Bavaria Deutschland Germany`). A photo without a place, or whose location was cleared, has no place words.
- The backfill and every change of coordinates settle the photo's document in the same transaction (`search::sync`), so a photo filled later is found without anyone acting. Photos also declares document version 3 (`search-source-versions`) so photos filled by PR 1 before PR 2 reaches a household get their words.
- Visibility is the asset detail's rule: the place is shown to every principal except a link visitor, and link visitors never search. Searching needs `library` on the photo, a subset of those who see the place, so a member who finds a photo by its place may also read that place there. Members of a shared album see the place as the detail shows it; a member who cannot view the photo finds nothing by place.

## Why the earlier decision no longer holds

`no_place_location_or_source_in_document` pinned the first Photos search source (`photos-online-search`, commit ba82ba4ea), which was "built only from metadata that has already shipped". Place names were not shipped then (photos group 9) and the change names them as a later extension (design: "16.1 later extends the source… place names"). The reason was scope, not privacy; coordinates, paths, people and `source` stay out of the document. The test is replaced by one that pins the new contract.

## Capabilities

### Modified Capabilities

- `photos-online-search`: ADDED three requirements (the place of a photo is searchable, places are looked up from shipped data, existing photos are filled by themselves); the in-flight change's "Documents hold only shipped, readable metadata" no longer excludes place names and its place scenario is narrowed, amended in PR 2.
- `photos` design D10 (in flight): "English names, dataset from an operator step" becomes "English and German, data shipped with the server, no step".

## Impact

- **Who benefits:** a household searching its photos by where they were taken, in the launcher and the app.
- **Smallest outcome:** `Italien`, `Italy`, `Rom`, `Munich` and `München` each find a photo taken in Rome or Munich.
- **Owner:** `photos` module and one new helper crate; no core change.
- **Cost:** a data file in the repo and the binary (size and memory in the PR; `cities5000` if the file is over about 5 MB), loaded once on first use.

## Non-goals

- Place suggestions, a map, search by coordinates, a "near here" filter, albums as search results, people.
- Languages other than German and English, boundaries (a place near a border shows the nearest place's country).
- Places for photos without coordinates.
