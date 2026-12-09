# Spec Delta

## Purpose

Checks that Stube's database migrations and stored database records remain usable across supported PostgreSQL major versions before a deployed database default changes.

## ADDED Requirements

### Requirement: CI covers PostgreSQL 16 and 19

CI SHALL run the Rust database test suite on digest-pinned pgvector 0.8.7 images for PostgreSQL 16 and PostgreSQL 19. PostgreSQL 17 remains the deployed default.

#### Scenario: Both database majors pass

- **WHEN** a pull request runs the Rust database checks
- **THEN** the checks run on PostgreSQL 16 and PostgreSQL 19, and the PostgreSQL 19 image provides pgvector 0.8.7

### Requirement: A seeded PostgreSQL 17 database restores to PostgreSQL 19

The compatibility check SHALL apply the current Stube migrations to a disposable PostgreSQL 17 database, seed representative database records, and logically dump and restore it to a disposable PostgreSQL 19 database.

#### Scenario: Restore preserves Stube state and migration checksums

- **WHEN** the seeded database is restored to PostgreSQL 19
- **THEN** the application starts with the matching test key, the migration checksum rows remain unchanged, and the seeded blob references, search documents and vectors, and job rows remain readable

#### Scenario: Restore preserves household isolation

- **WHEN** the actual non-superuser application role queries restored tenant rows under either of the two household contexts
- **THEN** it reads that household's rows and cannot read the other household's rows

### Requirement: The compatibility check leaves no database resources

The compatibility check SHALL use disposable databases and remove the containers, network, and temporary files it creates after success, failure, or interruption.

#### Scenario: Cleanup follows a failed restore

- **WHEN** a dump, restore, or data assertion fails
- **THEN** the check exits nonzero and removes only resources created for that run
