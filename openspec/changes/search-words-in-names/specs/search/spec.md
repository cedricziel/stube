# Spec Delta: search-words-in-names

## Purpose

A word of a name finds the object, whatever separates it from the rest of the name, and the full name still comes first.

## ADDED Requirements

### Requirement: Separators split words in documents and queries alike

The core SHALL treat ASCII punctuation other than the apostrophe as a word separator in the title and body of every document and in every query, in the same way: in plain text, in quoted text and in a `-word` exclusion, where a negated term holding separators excludes the phrase. A hyphen inside a word separates; one that starts a term excludes.

#### Scenario: Word of a name without its extension

- **WHEN** a member searches `Mietvertrag` and a file is named `Mietvertrag.txt`, or searches `Notiz` for `Grüße & Notiz.txt`
- **THEN** Files search and global search both return the file

#### Scenario: Words across underscore and hyphen

- **WHEN** a member searches `steuer`, `2026` or `final` and a file is named `steuer_2026-final.txt`
- **THEN** the file is returned, and `"steuer 2026"` and `"steuer_2026"` return it while `"2026 steuer"` does not

#### Scenario: Exclusion of a name

- **WHEN** a member searches `Stromrechnung -pdf.txt` and files named `Stromrechnung.pdf.txt` and `Stromrechnung.pdf` exist
- **THEN** only `Stromrechnung.pdf` is returned

### Requirement: A document titled like the query ranks first

A document whose title equals the query, ignoring case and surrounding spaces, SHALL rank before every other match, whatever the other documents' rank or age.

#### Scenario: Full name before longer names

- **WHEN** a member searches `Stromrechnung.pdf` and the newer files `Stromrechnung.pdf.txt` and `Stromrechnung.pdf.bak` also match
- **THEN** `Stromrechnung.pdf` is the first result

### Requirement: Existing documents are repaired without action

The core SHALL rewrite every document indexed before this change from its stored title and body, in the background and in batches, and SHALL match such a document as it was indexed until then. When it rewrote documents it SHALL start one reindex for that household, so that objects that never reached the index come back without a manager acting. A household with no document to rewrite SHALL get none.

#### Scenario: Old document during the rewrite

- **WHEN** a document indexed before the upgrade is not rewritten yet and a member searches its full name `Mietvertrag.txt`
- **THEN** it is returned; its word `Mietvertrag` finds it once it is rewritten

#### Scenario: Object that never reached the index

- **WHEN** a text file with NUL characters failed to index before the upgrade and the rewrite is done
- **THEN** the household's reindex indexes it, and `Kaution` or `Entwurf` finds it with no manager action

#### Scenario: Household with nothing old

- **WHEN** the refold job runs for a household whose documents were all indexed by the current code, such as a new household
- **THEN** no reindex starts, and a manager's reindex request is accepted at once
