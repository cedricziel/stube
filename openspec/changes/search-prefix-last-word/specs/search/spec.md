# Spec Delta: search-prefix-last-word

## Purpose

A person who has typed the beginning of a name finds it, in the results and in the facet counts alike.

## ADDED Requirements

### Requirement: The last word of a query also matches as a prefix

The core SHALL match the last word of a query, from three characters, as a prefix as well as a whole word, in results, facet counts and snippets alike. It SHALL NOT where the query ends with a space or a closing quote, the word is quoted, follows `or` or is excluded. Whole-word matches SHALL rank before prefix-only ones; any input SHALL be a query, never an error.

#### Scenario: Beginning of a name

- **WHEN** a member types `mietver` or `txt mietver` and a file is named `Mietvertrag.txt`
- **THEN** Files search, Files search below its folder and global search return it, and the facet counts include it

#### Scenario: Anfang eines Namens

- **WHEN** ein Mitglied `Mietver` oder `steuer 202` eingibt und Dateien `Mietvertrag.txt` und `steuer_2026-final.txt` heißen
- **THEN** liefern Dateisuche und globale Suche die jeweilige Datei

#### Scenario: Finished or excluded word

- **WHEN** a member searches `mietver ` (trailing space), `"mietver"` or `txt -miet`
- **THEN** no prefix is applied, and `txt -miet` excludes only the word `miet`, not `Mietvertrag.txt`

#### Scenario: Whole word before prefix

- **WHEN** a member searches `miet` and files `Miet.txt` and the newer `Mietvertrag.txt` exist
- **THEN** `Miet.txt` is returned first

#### Scenario: Eingabe mit Sonderzeichen

- **WHEN** ein Mitglied `miet:*`, `miet & | ! \ ' "` oder nur Satzzeichen eingibt
- **THEN** antwortet die Suche mit einer Trefferliste, auch leer, und nie mit einem Fehler
