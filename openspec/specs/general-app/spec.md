# general-app Specification

## Purpose

Stube Hub lets household members find and open shared files, folders and photos in one app using their current household access.

## Requirements

### Requirement: Search the household in Hub

Hub SHALL offer one search in Settings for hosted Files and native Photos, preserving the relative order of supported hits from the current household's core search. Hub SHALL open them in the app and discard stale replies and results on refresh.

#### Scenario: Open a trip

- **WHEN** a member searches for Marienplatz and opens the itinerary, then returns to Search household
- **THEN** Hub repeats the query without retyping and the member can open the matching photo in Photos
- **AND** the same account sees the authorized order from REST and MCP core_search in both the web Launcher and Hub

#### Scenario: Access changes

- **WHEN** a file no longer resolves or a photo read returns 404 urn:stube:problem:not-found
- **THEN** the viewer cannot show the revoked content and fresh REST, MCP, web Launcher and Hub searches omit the withdrawn share

#### Scenario: Retry without stale results

- **WHEN** the search returns 403 urn:stube:problem:forbidden or the network fails
- **THEN** no previous rows remain and the person can repeat the read

#### Scenario: Another page covers search

- **WHEN** a folder, file or photo loses access while another page covers search
- **THEN** returning reloads the query before showing rows, including any remaining accessible folders in rank order
