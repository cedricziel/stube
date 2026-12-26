# Spec Delta: search-fuzzy-titles

## Purpose

A family finds a file by a slightly wrong name or by a word inside a compound, when little else matches.

## ADDED Requirements

### Requirement: Near titles are added when little is found

When a query of at least four letters finds fewer than five documents, the core SHALL add documents whose title nearly matches it, ranked after every word hit and a title equal to the query: a word with one wrong, missing or swapped letter, or a word inside a longer one, letters folded as for words. Titles only. A query with a quoted phrase or an excluded word SHALL get none. A search that finds five or more SHALL add none.

#### Scenario: A slipped key and the middle of a compound

- **WHEN** a member searches `Mietvertag` or `vertrag` and a file is named `Mietvertrag.pdf`
- **THEN** it is found, after any file that has the word itself in its name

#### Scenario: Eine falsch getippte Endung

- **WHEN** ein Mitglied `Rechnug` oder `Kuendigung` eingibt und Dateien `Rechnung.pdf` und `Kündigung.pdf` heißen
- **THEN** werden beide Dateien gefunden

#### Scenario: Enough hits, no near titles

- **WHEN** a query already finds five documents by their words
- **THEN** no document is added for a near title

#### Scenario: Not for exact intent or short queries

- **WHEN** a member searches `"vertrag"`, `-vertrag draft` or `ver`
- **THEN** no near title is added

#### Scenario: Not someone else's file

- **WHEN** the only near title belongs to a file the member may not see
- **THEN** the search finds nothing, as for any other hit

### Requirement: Search works without trigram support

The core SHALL create the trigram extension and the title index only when the database role may, and SHALL otherwise start and search from words alone without an error. A near-title query that fails SHALL be skipped and SHALL NOT log the query.

#### Scenario: No privilege to create the extension

- **WHEN** the role may not create `pg_trgm`
- **THEN** the migration succeeds, the server starts, and `Mietvertag` finds nothing while `Mietvertrag` still finds the file

#### Scenario: Ohne Erweiterung

- **WHEN** die Erweiterung fehlt
- **THEN** antwortet die Suche aus Wörtern ohne Fehlermeldung
