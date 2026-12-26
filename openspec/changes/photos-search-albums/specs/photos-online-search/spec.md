# Spec Delta: photos-search-albums

## Purpose

A member finds an album by the name they, or the person who shared it, gave it.

## ADDED Requirements

### Requirement: Albums are found by title and description

Photos SHALL index each album as its own search result holding its title and description and nothing of its photos or people, found only by a caller who holds `view` on the album when the query runs. Creating, renaming, editing and deleting an album SHALL change its document in the same transaction, and albums that existed before the source SHALL be found without anyone starting a reindex.

#### Scenario: The owner and a sharee find it

- **WHEN** a member owns the album `Urlaub in Ligurien` and shares it with another member, and either searches `Urlaub`
- **THEN** both find the album, and a third member and a guest find nothing and learn no part of its title

#### Scenario: Sharing and unsharing at once

- **WHEN** the owner shares an album with a member, and later ends the share
- **THEN** the member finds it in their next search after the share and not in the next search after it ended, without any reindex

#### Scenario: Umbenennen und Löschen

- **WHEN** der Besitzer ein Album von `Skitour` in `Wanderung` umbenennt und es später löscht
- **THEN** findet die Suche nach `Wanderung` das Album, die nach `Skitour` nicht mehr, und nach dem Löschen findet keine von beiden es

#### Scenario: Albums that existed before the update

- **WHEN** a household with albums updates to the release that adds the source
- **THEN** its albums are found by their titles after the first run of the core versions job, which starts no second run

#### Scenario: An album made before the first run

- **WHEN** a household with older albums, none indexed, creates or edits one album after the update and before the versions job first runs
- **THEN** every album of the household is found after that run, and a second run starts nothing

#### Scenario: Denied variant

- **WHEN** a member without `view` on an album, a guest, or a member of another household searches for its title
- **THEN** the album is not found and no snippet, facet or total names it

### Requirement: The web launcher shows matching albums first

The web launcher SHALL ask for albums by name separately from other results, show the matching albums first under **Albums** as their title and the word "Album", and open an album from one Enter or click through its deep link. An album SHALL NOT appear twice, and a failing album request SHALL leave the other results.

#### Scenario: Urlaub

- **WHEN** a member types `Urlaub` into the launcher and an album `Urlaub in Ligurien` matches
- **THEN** it is the first result, labelled `Album`, and Enter opens it in Photos

#### Scenario: Album zuerst

- **WHEN** viele Fotos und Dateien `Urlaub` enthalten
- **THEN** steht das Album trotzdem oben unter **Albums**

