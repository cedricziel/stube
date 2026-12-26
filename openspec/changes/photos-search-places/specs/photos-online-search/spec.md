# Spec Delta: photos-search-places

## Purpose

A member finds the photos of a place by its name, in German or English, without anyone setting anything up.

## ADDED Requirements

### Requirement: The place of a photo is searchable by its names

A photo document SHALL hold the city, region and country of the place the asset detail shows to a member who may view the photo, each in German and in English, and SHALL hold no place words for a photo without a place or whose location was cleared. Changing or clearing the coordinates SHALL change the words in the same transaction.

#### Scenario: Both languages

- **WHEN** a member searches `München`, `Munich`, `Bayern`, `Bavaria`, `Deutschland` or `Germany` and a photo of theirs was taken in Munich
- **THEN** the photo is found, and a photo taken in Rome is not

#### Scenario: Italien, Rom, Köln, Wien

- **WHEN** ein Mitglied `Italien`, `Rom`, `Köln` oder `Wien` sucht
- **THEN** werden die Fotos aus Italien, Rom, Köln und Wien gefunden, und die Suche nach `Cologne` oder `Vienna` findet dieselben

#### Scenario: Cleared or moved location

- **WHEN** a member clears the location of a photo or changes it to another city
- **THEN** a search for the former place no longer finds it and one for the new place does

#### Scenario: Denied variant

- **WHEN** another member without `library` on the photo, or a link visitor, searches for its city
- **THEN** the photo is not found

#### Scenario: A shared album

- **WHEN** a member views an album another member shared and searches for a city of a photo in it that they hold `library` on
- **THEN** they find it exactly when the asset detail shows them that place

### Requirement: Places are looked up from data shipped with the server

Photos SHALL resolve stored coordinates, with data compiled into the server, to the place they lie most inside the cover of (a cover grows with a place's inhabitants, 3 to 25 km), else to the nearest place within 15 km, without region and country when places of two countries lie within 15 km, else to region and country alone when all places within 50 km lie in one country. It SHALL send no coordinate anywhere, store nothing where none qualifies, and need no setting, download or operator step.

#### Scenario: The edge of a big city, a town beside it

- **WHEN** a photo was taken at Spandau, Schwabing or Kreuzberg, and others in Dachau, Potsdam or Kreuzlingen
- **THEN** the places are Berlin, Munich and Berlin, and Dachau, Potsdam and Kreuzlingen themselves, not the nearest smaller place or the big city beside them

#### Scenario: Am Rand einer Großstadt

- **WHEN** ein Foto in Spandau aufgenommen wurde
- **THEN** ist der Ort Berlin und nicht das nähere Falkensee

#### Scenario: A city, a village near it, the open sea

- **WHEN** coordinates lie in Munich, 30 km from it in the country, and 200 km out at sea
- **THEN** the places are Munich, Bavaria, Germany; Bavaria, Germany; and none

#### Scenario: Ein Grenzgebiet

- **WHEN** Koordinaten 30 km von der nächsten Stadt liegen und Orte zweier Länder im Umkreis von 50 km liegen
- **THEN** speichert Photos keinen Ort

#### Scenario: Fields beside a border

- **WHEN** a photo was taken in open country 6 km from Konstanz and from Kreuzlingen
- **THEN** its place is the nearest town without region and country, since a wrong country is worse than none

### Requirement: Existing photos get their places by themselves

Photos SHALL fill the place of a photo with stored coordinates when it has none from the current version of the place data and rules, from those coordinates alone, without reading its file, in bounded batches that a restart resumes, and SHALL refresh each filled photo's search document. It SHALL store with each photo the version it was filled with, so that a photo is not looked up again, and a later version fills it again.

#### Scenario: After an update

- **WHEN** a household with 1 000 photos with coordinates updates, and nobody does anything
- **THEN** within some runs of the job every photo with a qualifying place has it, is found by it, and the job then does nothing

#### Scenario: A later version

- **WHEN** a release raises the version of the place data or rules
- **THEN** the photos filled with an older version are filled again, in batches, and the others are not touched

#### Scenario: Nach einem Neustart

- **WHEN** der Server während der Auffüllung neu startet
- **THEN** setzt der Job bei den noch nicht bearbeiteten Fotos fort, und bearbeitete werden nicht erneut geprüft

### Requirement: The asset detail names the country

The asset detail SHALL give a place's country as its ISO code and, as `country_name`, its English name from the shipped data, and the clients SHALL show the name and the code only where the server sent no name. A photo without a country has no country name.

#### Scenario: Germany, not DE

- **WHEN** a member opens a photo taken in Munich
- **THEN** the detail shows "Munich, Bavaria, Germany" in the web and the Flutter clients, and "Munich, Bavaria, DE" when the server sent no name

#### Scenario: Ein Foto an der Grenze

- **WHEN** ein Foto an der Grenze nur eine Stadt und kein Land hat
- **THEN** zeigt die Detailansicht nur die Stadt
