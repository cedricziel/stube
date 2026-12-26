# Spec Delta: search-fuzzy-titles

## Purpose

A family finds a file by a slightly wrong name or by a word inside a compound, when little else matches.

## ADDED Requirements

### Requirement: Near titles are added when little is found

For a query of at least four letters the core SHALL add titles after every word hit, counting only word hits the caller may view: a title that contains the query inside a longer word (`vertrag` in `Mietvertrag`) when there are fewer than five, and a title that is merely similar (a wrong, missing or swapped letter) only when there are none. Letters are folded as for words; titles only. A quoted phrase, an excluded word or query syntax gets none.

#### Scenario: A word inside a compound, and a slipped key

- **WHEN** a member searches `vertrag`, or `Mietvertag` with no word hit, and a file is named `Mietvertrag.pdf`
- **THEN** it is found, after any file that has the word itself in its name

#### Scenario: Eine falsch getippte Endung

- **WHEN** ein Mitglied `Rechnug` oder `Kuendigung` eingibt und Dateien `Rechnung.pdf` und `Kündigung.pdf` heißen
- **THEN** werden beide Dateien gefunden

#### Scenario: A similar title only without a word hit

- **WHEN** a member searches `mietver` and files are named `Mietvertrag.pdf` (a word hit by prefix) and `Mietspiegel.pdf`
- **THEN** only `Mietvertrag.pdf` is found

#### Scenario: Enough hits, no contained titles

- **WHEN** a query already finds five documents by their words
- **THEN** no document is added for a title that contains it

#### Scenario: Not for exact intent or short queries

- **WHEN** a member searches `"vertrag"`, `-vertrag draft`, `miet:*` or `ver`
- **THEN** no near title is added

#### Scenario: Hits the member may not see change nothing

- **WHEN** five word hits exist that the member may not see, and one visible title contains the query or is similar to it
- **THEN** the member finds that title, exactly as when the hidden documents did not exist

### Requirement: Search works without trigram support

The core SHALL create the trigram extension and the title index only when the database role may, and SHALL otherwise start and search from words alone without an error. A near-title query that fails SHALL be skipped and SHALL NOT log the query.

#### Scenario: No privilege to create the extension

- **WHEN** the role may not create `pg_trgm`
- **THEN** the migration succeeds, the server starts, and `Mietvertag` finds nothing while `Mietvertrag` still finds the file

#### Scenario: Ohne Erweiterung

- **WHEN** die Erweiterung fehlt
- **THEN** antwortet die Suche aus Wörtern ohne Fehlermeldung
