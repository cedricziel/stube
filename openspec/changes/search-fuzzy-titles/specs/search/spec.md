# Spec Delta: search-fuzzy-titles

## Purpose

A family finds a file by a slightly wrong name or by a word inside a compound, when little else matches.

## ADDED Requirements

### Requirement: Near titles are added when little is found

For a query of at least four letters the core SHALL add titles after the word hits, counting only hits the caller may view: a title containing the query inside a longer word (`vertrag` in `Mietvertrag`) when there are fewer than five word hits, and a merely similar title (one wrong, missing or swapped letter; from six letters) only when there is neither a word hit nor a containing title. Letters are folded; titles only. A quoted phrase, an excluded word, `OR` or query syntax gets none.

#### Scenario: A word inside a compound, and a slipped key

- **WHEN** a member searches `vertrag`, or `Mietvertag` with no word hit, and a file is named `Mietvertrag.pdf`
- **THEN** it is found, after any file that has the word itself in its name

#### Scenario: Eine falsch getippte Endung

- **WHEN** ein Mitglied `Rechnug` oder `Kuendigung` eingibt und Dateien `Rechnung.pdf` und `Kündigung.pdf` heißen
- **THEN** werden beide Dateien gefunden

#### Scenario: A similar title only without a word hit or a containing title

- **WHEN** a member searches `mietver` or `mietver ` and files are named `Mietvertrag.pdf` and `Mietspiegel.pdf`
- **THEN** only `Mietvertrag.pdf` is found

#### Scenario: A containing title, not a similar one

- **WHEN** a member searches `vertrag` and files are named `Mietvertrag.pdf` and `Vortrag.pdf`
- **THEN** only `Mietvertrag.pdf` is found

#### Scenario: Enough hits, no contained titles

- **WHEN** a query already finds five documents by their words
- **THEN** no document is added for a title that contains it

#### Scenario: Not for exact intent or short queries

- **WHEN** a member searches `"vertrag"`, `-vertrag draft`, `miet:*` or `ver`
- **THEN** no near title is added

#### Scenario: A short word is no misspelling

- **WHEN** a member searches `März` and a file is named `Marienplatz.jpg`
- **THEN** it is not found, while `Märzbericht.pdf` is

#### Scenario: Kurzes Wort, kein Tippfehler

- **WHEN** ein Mitglied `März` sucht und eine Datei `Marienplatz.jpg` heißt
- **THEN** wird sie nicht gefunden

#### Scenario: OR is query syntax

- **WHEN** a member searches `food OR bar` and a file is named `Seafood or Barbecue.pdf`
- **THEN** no near title is added

#### Scenario: Hits the member may not see change nothing

- **WHEN** five word hits, or more than fifty titles that contain the query, exist that the member may not see, and one visible title contains the query or is similar to it
- **THEN** the member finds that title, exactly as when the hidden documents did not exist

#### Scenario: Ein enthaltener Titel statt eines ähnlichen

- **WHEN** ein Mitglied `vertrag` sucht und die Dateien `Mietvertrag.pdf` und `Vortrag.pdf` heißen
- **THEN** wird nur `Mietvertrag.pdf` gefunden

### Requirement: Search works without trigram support

The core SHALL create the trigram extension and the title index only when the database role may, and SHALL otherwise start and search from words alone without an error. A near-title query that fails SHALL be skipped and SHALL NOT log the query.

#### Scenario: No privilege to create the extension

- **WHEN** the role may not create `pg_trgm`
- **THEN** the migration succeeds, the server starts, and `Mietvertag` finds nothing while `Mietvertrag` still finds the file

#### Scenario: Ohne Erweiterung

- **WHEN** die Erweiterung fehlt
- **THEN** antwortet die Suche aus Wörtern ohne Fehlermeldung

### Requirement: A backup restores with or without trigram support

A restore SHALL leave the trigram title index out of the dump, needing no extension, and the server SHALL build the extension and index at every start where the role may, and SHALL otherwise start without them. A backup from before the index SHALL restore unchanged. `backup verify --deep` SHALL pass for both.

#### Scenario: Restore onto a clean install

- **WHEN** a backup from a server with trigram support is restored onto an empty install, with or without a role that may create `pg_trgm`
- **THEN** the restore and `backup verify --deep` succeed, the server starts, and near titles work wherever the extension can be created

#### Scenario: Wiederherstellung ohne Erweiterung

- **WHEN** die Sicherung eines Servers mit Trigramm-Unterstützung auf einem System wiederhergestellt wird, auf dem `pg_trgm` nicht angelegt werden darf
- **THEN** startet der Server und die Suche antwortet aus Wörtern, und sobald die Erweiterung erlaubt ist, kommen ähnliche Titel beim nächsten Start von selbst zurück

#### Scenario: A backup from before this change

- **WHEN** a backup without the trigram index is restored into this version
- **THEN** it restores and the next start builds the index
