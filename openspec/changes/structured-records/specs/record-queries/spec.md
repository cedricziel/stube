# Filter and page authorized records

## Purpose

Records will support typed equality, one sort field and deterministic continuation within a collection.

## ADDED Requirements

### Requirement: Filter and page authorized records

Records SHALL support typed equality, one sort field and deterministic continuation within a collection.

#### Scenario: Page equal values
- **WHEN** a reader filters by location and pages an unchanged set by ascending price
- **THEN** matching records appear once in numeric order with ties ordered by ID and blanks last

#### Scenario: Bound the request
- **WHEN** a reader requests over 100 rows, supplies an unknown field or changes the filter under a cursor
- **THEN** 400 urn:stube:problem:validation returns no rows

#### Scenario: Denied access
- **WHEN** a revoked member requests a first or subsequent page
- **THEN** the operation fails with 403 urn:stube:problem:forbidden and releases no protected data or changes
