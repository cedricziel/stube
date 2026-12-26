# Proposal

## Why

A family searches `Italien`, `Rom` or `Bayern` for the photos of a trip and finds nothing, although the phone wrote the coordinates into every file. Photos keeps the columns `place_city`, `place_region` and `place_country` and the design (photos D10) names an offline reverse geocoder, but no code fills them and no search document holds a place: on a test instance every photo has coordinates and no place name.

## What Changes

- Photos looks up the place of a photo from its coordinates with an offline GeoNames extract (`cities1000`, `admin1CodesASCII`, `countryInfo`) in the directory `[modules.photos.geocoding] dataset`. `photos.extract` stores nearest city within 50 km, region and ISO country code; the recurring `photos.geocode-backfill` fills photos that have coordinates and no place once the dataset is present. Without the dataset nothing changes and `GET /status` says geocoding is off. Nothing leaves the server.
- A photo with a place has the place in its search document: city, region and country, the country in German and in English (a small checked-in ISO table), the city and region as the dataset names them (English, plus the ASCII form). A photo without a place, or whose location the member cleared, has no place words.
- Photos declares document version 3 (`search-source-versions`): existing photos get the place words without anyone acting once their places are filled.
- The visibility rule is the one that shows the place in the asset detail: the place is part of the document exactly when the asset detail would show it to a member who may view the photo. Link principals never reach search and never see places; a member who may not view the photo finds nothing by place.

## Capabilities

### Modified Capabilities

- `photos-online-search`: ADDED two requirements (the place in the document, and geocoding); the in-flight change's "Documents hold only shipped, readable metadata" no longer excludes place names and its place scenario is narrowed, amended in this PR.

## Impact

- **Who benefits:** a household searching its photos by where they were taken, in the launcher and the app.
- **Smallest outcome:** `Italien`, `Italy` and `Rom` each find a photo taken in Rome.
- **Owner:** `photos` module only; no core change.
- **Needs:** the GeoNames files in `<data_dir>/photos/geonames/`. Until distribution task 12.4 (`stube data fetch`) lands an operator puts them there; without them no household sees a change.
- **Cost:** about 40 bytes of body per photo with a place; an in-memory index of about 25 MB when geocoding is on.

## Non-goals

- Place names in other languages than German and English, and German names of cities and regions (the dataset names them in English; `München` does not find a photo whose place is `Munich`). A later change may add GeoNames' alternate names.
- Place suggestions, a map search, searching by coordinates, albums as search results, people.
- The download step (distribution task 12.4).
