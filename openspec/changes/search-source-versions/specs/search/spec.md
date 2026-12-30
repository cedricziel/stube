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

### Requirement: A rebuild gives way to what people change

While documents of a reindex wait to be written, the core SHALL write the documents and removals that a change of an object queued before them, whichever came first. A waiting change SHALL keep its turn when the reindex submits the same object again.

#### Scenario: A file added during a rebuild

- **WHEN** a rebuild has queued more documents than one step writes, and a person then adds one file and removes another
- **THEN** the next step writes both changes first, and the rebuild goes on after them

#### Scenario: A rebuild reaches a file whose change still waits

- **WHEN** a person changes a file, and before the change is written the rebuild submits the same file while more than one step of its documents waits
- **THEN** the next step writes that file, and a rebuild document of a revision that is indexed already still replaces it

### Requirement: Runs of the core are its own work

The end of a run that a person started SHALL publish `dev.stube.core.reindex.completed` with the run and its type. The core SHALL NOT announce the runs it starts itself, and SHALL answer a request for the state of one as for a run that does not exist. A person SHALL be able to start a run while one of the core is active for the same scope; only another active run that a person started is a conflict.

#### Scenario: A run that the core starts

- **WHEN** the core rebuilds the types of a household whose contacts and events are private
- **THEN** no event exists, the activity and search answers of a member who manages the household stay the same, and `GET /api/v1/search/reindex/{id}` answers 404 `urn:stube:problem:not-found` for its runs

#### Scenario: A run that a manager starts

- **WHEN** a manager starts a run of one type and it ends
- **THEN** one event names the run and the type, and its state is `completed`

#### Scenario: Side by side

- **WHEN** a manager starts a run of a type while the core rebuilds that type
- **THEN** both runs complete and the current documents are found, and a second run that a person starts for the type meanwhile is refused with `reindex-in-progress`

#### Scenario: A run from before the update

- **WHEN** a person's run was queued by a server that had one kind of job for all runs
- **THEN** it completes, and it is failed only when its job ended

### Requirement: A rebuild that gave up starts again, later each time

When a run the core started for a version bump failed, or its job ended without finishing it, the core SHALL start the rebuild again once an hour has passed since it failed, doubling the wait for each failure in a row up to a day. A run a manager started SHALL be left to the manager, and runs of two types that finish together SHALL both complete.

#### Scenario: A failed run starts again, later each time

- **WHEN** the automatic run of a type failed, or its job ended without telling it
- **THEN** one new run starts an hour after it failed, two hours after a second failure in a row, and so on up to a day, and a run a manager started and that failed is left to the manager

#### Scenario: Two types rebuilt at once

- **WHEN** the runs of two types finish at the same time
- **THEN** both complete, without a lock conflict between them
