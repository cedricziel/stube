# Spec Delta: photos-search-month-names

## Purpose

A member finds the photos of a month by its German or its English name.

## ADDED Requirements

### Requirement: The capture month is searchable in German and English

A photo document SHALL name the month of its local capture time in German and in English, once where the two are the same, followed by the year, and SHALL hold no month words for a photo without a capture time. This replaces the English-only month words of "Documents hold only shipped, readable metadata".

#### Scenario: Either language

- **WHEN** a member searches `Juli`, `July` or `Juli 2026` and a photo of theirs was taken in July 2026
- **THEN** the photo is found

#### Scenario: Ein Monat mit Umlaut

- **WHEN** ein Mitglied `März` oder `March` eingibt und ein Foto im März aufgenommen wurde
- **THEN** wird das Foto gefunden, und ein Foto vom Juli nicht

#### Scenario: Denied variant

- **WHEN** another member without `library` on the photo searches `Juli`
- **THEN** the photo is not found
