# task-lists Specification

## Purpose

Household editors organize one-off items and weekly assignments in shared named lists.

## Requirements

### Requirement: Shared named task lists

Tasks SHALL let household editors create, page and rename lists and add and page both kinds of task in each list over REST and MCP.

#### Scenario: Mixed lists and compatibility

- **WHEN** an editor creates a list, adds both kinds, and renames it with its revision
- **THEN** another editor sees the same UUID, new name, incremented revision and isolated entries through REST and MCP
- **AND** omitting list_id retains existing Shopping and Chores data even after renaming those defaults
- **AND** retrying any write with its original Idempotency-Key returns the original result once authorized

#### Scenario: Invalid changes

- **WHEN** an editor sends a blank name, name longer than 80 Unicode code points after trimming, stale revision or foreign list ID
- **THEN** both interfaces report RFC 9457 urn:stube:problem:validation (400), urn:stube:problem:conflict (409) or urn:stube:problem:not-found (404) respectively

#### Scenario: Omitted and invalid selections

- **WHEN** an editor adds either task kind with an explicit null list_id
- **THEN** REST and MCP reject it with 400 urn:stube:problem:validation and create no entry
- **AND** omitting the field instead selects the original default

#### Scenario: Denied access

- **WHEN** a guest attempts discovery, creation, rename, task reads, writes or replay
- **THEN** REST and MCP deny access with 403 urn:stube:problem:forbidden

#### Scenario: Portable membership

- **WHEN** a household owner exports tasks
- **THEN** the JSON includes list names and task associations, with null list_id denoting the original list for that file
- **AND** account exports and other households receive none of those entries
