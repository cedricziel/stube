# Spec Delta: search-storable-text

## Purpose

An object is found by its name even when its text holds a character the database cannot store.

## ADDED Requirements

### Requirement: A document is indexed whatever characters its text holds

The core SHALL drop NUL (U+0000) from a document's title, body and facet values before it queues the document, and from a query's text and facet filter values before it runs. An object whose text held NUL stays findable by its name and its other words, and such a document SHALL NOT fail an indexing job or a reindex run.

#### Scenario: English file with NUL characters

- **WHEN** a member saves `Contract Rent.txt` whose text has a NUL after every letter (UTF-16 read as UTF-8) and searches `contract` or `deposit`
- **THEN** Files search and global search both return the file

#### Scenario: German file with NUL characters

- **WHEN** a member saves `Entwurf Mietvertrag.txt` whose text is "K\0a\0u\0t\0i\0o\0n" and searches `entwurf` or `kaution`
- **THEN** Files search and global search both return the file

#### Scenario: Reindex with such a document

- **WHEN** a reindex run pages one document whose body holds NUL and one without
- **THEN** the run completes and both documents are in the index

#### Scenario: Query with NUL

- **WHEN** a member searches `entwurf` followed by a NUL character
- **THEN** the response is a normal result page, the same as for `entwurf`
