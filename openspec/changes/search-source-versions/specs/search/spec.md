# Spec Delta: search-source-versions

## Purpose

A household that upgrades finds its existing documents by the new words without starting a reindex.

## ADDED Requirements

### Requirement: A higher source version rebuilds that type once

A search source SHALL declare the version of its documents. When a household has documents of a type and has recorded a lower version, the core SHALL start one reindex of that type, requested by nobody, and record the version in the same transaction. It SHALL NOT repeat after a restart or a failed run, SHALL rebuild no other type, SHALL start none for a household without documents of the type, and search SHALL keep answering during the run.

#### Scenario: An old photo found by the German month

- **WHEN** a household has a photo document without `März` and Photos declares a higher version
- **THEN** the photo is found by `März` without anyone starting a reindex, and `March` found it all along

#### Scenario: Ein neuer Haushalt

- **WHEN** ein Haushalt noch keine Dokumente der Art hat
- **THEN** startet keine Neuindizierung, und seine ersten Dokumente schreibt der aktuelle Code

#### Scenario: Only the raised type, once

- **WHEN** two types raised their version and a third did not, and the job runs again after a restart
- **THEN** one run exists for each raised type and none for the third

#### Scenario: A failed run is not retried

- **WHEN** the automatic run of a type failed
- **THEN** no further run starts by itself; a manager can start one

#### Scenario: Another household

- **WHEN** one household's documents are rebuilt
- **THEN** another household's index, records and runs are untouched
