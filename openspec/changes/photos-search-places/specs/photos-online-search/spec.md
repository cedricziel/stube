# Spec Delta: photos-search-places

## Purpose

A member finds the photos of a place by its name.

## ADDED Requirements

### Requirement: The place of a photo is searchable by its names

A photo document SHALL hold the photo's city, region and country when the asset detail would show that place to a member who may view the photo, with the country in German and in English, and SHALL hold no place words otherwise. Link principals SHALL NOT be affected: they never search.

#### Scenario: Country, region or city

- **WHEN** a member searches `Italien`, `Italy` or `Rom` and a photo of theirs has the place Rome, Lazio, Italy
- **THEN** the photo is found, and a photo of Munich is not

#### Scenario: Ein Land auf Deutsch und Englisch

- **WHEN** ein Mitglied `Deutschland` oder `Germany` eingibt und ein Foto den Ort München, Bayern, Deutschland hat
- **THEN** wird das Foto gefunden

#### Scenario: Cleared location

- **WHEN** a member cleared the location of a photo
- **THEN** a search for its former city, region or country does not find it

#### Scenario: Denied variant

- **WHEN** another member without `library` on the photo searches for its city
- **THEN** the photo is not found

### Requirement: Places are looked up offline

Photos SHALL look up the nearest city within 50 km, its region and its country from stored coordinates with a local dataset, SHALL fill places for existing photos in the background once the dataset is present, and SHALL send no coordinate anywhere. Without the dataset it SHALL store no place and report geocoding as off.

#### Scenario: Photos with coordinates

- **WHEN** the dataset is present and a photo with coordinates in Rome becomes ready or the backfill reaches it
- **THEN** its place is Rome, Lazio, IT, and the next search finds it by those words

#### Scenario: Ohne Datensatz

- **WHEN** der Datensatz fehlt
- **THEN** speichert Photos keinen Ort, `GET /status` meldet die Ortssuche als aus, und die Suche verhält sich wie bisher
