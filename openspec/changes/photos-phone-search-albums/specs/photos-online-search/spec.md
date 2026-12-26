# Spec Delta: photos-phone-search-albums

## Purpose

A person on the phone finds an album by the name given to it, next to the photos they search for.

## ADDED Requirements

### Requirement: The phone's search shows matching albums above the photos

When discovery lists the `photos/album` source, the phone search SHALL ask for albums with every query it asks for photos and show up to three as rows in an Albums group above the photos, then `Show all albums (N)`, which expands in place. A row SHALL show cover, title on one line, and the item count and `Shared by <name>` when the album is not the person's own. A server without that source sees no albums request and no group.

#### Scenario: Albums above the photos

- **WHEN** a person types `Urlaub` and the household has the album `Urlaub in Ligurien` with 12 items and photos that match
- **THEN** an Albums group with that one row (title, `12 items`) is shown above the photos, and no `Show all albums` button

#### Scenario: More than three albums

- **WHEN** five albums match
- **THEN** three rows and `Show all albums (5)` are shown, and activating it shows all five in place

#### Scenario: A shared album names who shared it

- **WHEN** the matching album belongs to another member
- **THEN** its row reads `Shared by <their name>`, and an album of the person's own has no such line

### Requirement: Album rows follow the person's permissions

A row SHALL be shown only for an album in the person's own or shared album list. Its cover SHALL be the one that list names, loaded through the thumbnail path that checks the person's permission; without a cover, or when the load is refused, the row SHALL show the photo icon on the sunken surface.

#### Scenario: Denied variant, no cover the person may not see

- **WHEN** a matching album's cover cannot be loaded by the person, or the album is in neither of their lists
- **THEN** the row shows the photo icon instead of the cover, or is not shown at all, and nothing of the hidden photo or album appears

### Requirement: Albums open on their own page and never disturb the photos

A tap on a row SHALL open the album on a page of its own, and Back SHALL return to the results with query and scroll position kept. An answer to an older query SHALL never replace the answer to a newer one, and a failure or offline answer of the albums part SHALL NOT hide or change the photo results.

#### Scenario: Open and come back

- **WHEN** a person scrolls the photo results, opens an album from its row and presses Back
- **THEN** the results are shown with the same query and scroll position

#### Scenario: Newer query wins

- **WHEN** the answer for an older query arrives after the answer for a newer one
- **THEN** only the newer one is shown

#### Scenario: A failed albums part

- **WHEN** the albums request or the album lists fail while the photo search succeeds
- **THEN** the photo results are shown and no Albums group is
