# Spec Delta: search-source-versions

## Purpose

A household that upgrades finds its existing documents by the new words without starting a reindex.

## ADDED Requirements

### Requirement: A higher source version rebuilds that type once

A search source SHALL declare the version of its documents. When a household has documents of a type and has recorded a lower version, or has neither while the source pages at least one document, the core SHALL start one reindex of that type, requested by nobody, and record the version in the same transaction. It SHALL NOT repeat after a restart, SHALL rebuild no other type, SHALL start none for a household whose source pages none, and search SHALL keep answering during the run.

#### Scenario: An old photo found by the German month

- **WHEN** a household has a photo document without `März` and Photos declares a higher version
- **THEN** the photo is found by `März` without anyone starting a reindex, and `March` found it all along

#### Scenario: Ein neuer Haushalt

- **WHEN** ein Haushalt noch keine Dokumente der Art hat und seine Quelle nichts liefert
- **THEN** startet keine Neuindizierung, und seine ersten Dokumente schreibt der aktuelle Code

#### Scenario: A type added by an upgrade

- **WHEN** an upgrade adds a type and a household already has objects of it, none indexed and no version recorded
- **THEN** one run of that type starts without anyone acting and records the version, and a second run of the job starts none

#### Scenario: A source that fails

- **WHEN** the source of one type fails to page while another type raised its version
- **THEN** the other type is rebuilt, the failing type stays unrecorded, and the next poll asks its source again

#### Scenario: Only the raised type, once

- **WHEN** two types raised their version and a third did not, and the job runs again after a restart
- **THEN** one run exists for each raised type and none for the third

#### Scenario: Another household

- **WHEN** one household's documents are rebuilt
- **THEN** another household's index, records and runs are untouched

### Requirement: A rebuild that gave up starts again, later each time

When a run the core started for a version bump failed, or its job ended without finishing it, the core SHALL start the rebuild again once an hour has passed since it failed, doubling the wait for each failure in a row up to a day. A run a manager started SHALL be left to the manager, and runs of two types that finish together SHALL both complete.

#### Scenario: A failed run starts again, later each time

- **WHEN** the automatic run of a type failed, or its job ended without telling it
- **THEN** one new run starts an hour after it failed, two hours after a second failure in a row, and so on up to a day, and a run a manager started and that failed is left to the manager

#### Scenario: Two types rebuilt at once

- **WHEN** the runs of two types finish at the same time
- **THEN** both complete, without a lock conflict between them
