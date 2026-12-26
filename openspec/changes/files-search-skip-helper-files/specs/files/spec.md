# Spec Delta: files-search-skip-helper-files

## Purpose

A file copied from a Mac appears once in search.

## ADDED Requirements

### Requirement: Mac helper files are not search results

Files SHALL NOT index files named `.DS_Store` or starting with `._`, SHALL remove the search document of a file renamed to such a name, and SHALL remove documents already indexed for them. The files stay stored and visible to WebDAV and the file list. Other dotfiles SHALL stay searchable.

#### Scenario: A file and its AppleDouble companion

- **WHEN** a member searches `Mietvertrag` and the folder holds `Mietvertrag.txt` and `._Mietvertrag.txt`
- **THEN** only `Mietvertrag.txt` is found, in the launcher and in Files search

#### Scenario: Eine andere Punktdatei

- **WHEN** ein Mitglied `gitignore` sucht und eine Datei `.gitignore.txt` heißt
- **THEN** wird sie gefunden, `.DS_Store` dagegen nie

#### Scenario: Already indexed

- **WHEN** a helper file was indexed before this change
- **THEN** its document is gone after the next cleanup run, and nobody else's results change
