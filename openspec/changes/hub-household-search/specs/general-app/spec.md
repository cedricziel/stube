## ADDED Requirements

### Requirement: Search the household in Hub

Hub SHALL offer one search in Settings for hosted Files and native Photos, preserving the relative order of supported hits from the current household's core search. Hub SHALL open them in the app and discard stale replies and results on refresh.

#### Scenario: Open a trip

- **WHEN** a member searches for Marienplatz and opens the itinerary, then returns to Search household
- **THEN** Hub repeats the query without retyping and the member can open the matching photo in Photos
- **AND** the same account sees the authorized order from REST and MCP core_search

#### Scenario: Access changes

- **WHEN** a file no longer resolves or a photo read returns 404 urn:stube:problem:not-found
- **THEN** the viewer cannot show the revoked content and a fresh search omits the withdrawn share

#### Scenario: Retry without stale results

- **WHEN** the search returns 403 urn:stube:problem:forbidden or the network fails
- **THEN** no previous rows remain and the person can repeat the read
