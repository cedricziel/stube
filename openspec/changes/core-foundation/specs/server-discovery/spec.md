# Spec Delta

## Purpose

Lets a client that knows only a server's address learn what the server is, which modules it runs, where their APIs live and where to find further metadata, before signing in.

## ADDED Requirements

### Requirement: The discovery document describes the server

`GET /.well-known/stube` SHALL return `200` with a JSON object containing `name` (`"stube"`), `version` (the server version), `public_url` (the configured `server.public_url`), `modules` and `links`. It SHALL be served without authentication.

#### Scenario: Anonymous discovery

- **WHEN** a client without credentials sends `GET /.well-known/stube`
- **THEN** the response is `200` with `name` = `"stube"`, the server `version`, the configured `public_url`, a `modules` array and a `links` object

### Requirement: Discovery lists enabled modules with their API base

Each entry of `modules` SHALL contain the module's `id`, `version`, `api` (its API base, `/api/<id>/v1`) and `protocols` (the standard protocols it implements, e.g. `caldav`), in startup order. Modules disabled for the instance SHALL NOT be listed.

#### Scenario: One enabled and one disabled module

- **WHEN** `files` 0.1.0, declaring the protocol `webdav`, is enabled and `photos` is disabled
- **THEN** `modules` is `[{"id": "files", "version": "0.1.0", "api": "/api/files/v1", "protocols": ["webdav"]}]`

### Requirement: Discovery links and capability objects are extensible

`links` SHALL map a link name (`[a-z][a-z0-9-]*`) to an absolute URL under `public_url`. Core components MAY add `links` entries and top-level capability objects (`mcp`, `search`, `events`); they SHALL NOT change the members defined here. This change adds no entries.

#### Scenario: Core without further changes

- **WHEN** only this change is deployed
- **THEN** `links` is an empty object

### Requirement: Discovery carries no household or account data

The discovery document SHALL be the same for every caller and SHALL contain no household, account or usage data, so it can be cached for 5 minutes.

#### Scenario: Two different callers

- **WHEN** an anonymous client and a signed-in client request the document
- **THEN** both receive identical bodies and the header `Cache-Control: public, max-age=300`

### Requirement: Clients tolerate discovery additions

The shared Dart client SHALL parse `version`, `public_url`, `modules` (with `api`) and `links`, and SHALL ignore members it does not know.

#### Scenario: Unknown member

- **WHEN** the Dart client parses a discovery document containing an extra top-level member `experimental`
- **THEN** parsing succeeds and exposes the known fields

#### Scenario: Document from an older server

- **WHEN** the Dart client parses a document without `public_url`, `links` or module `api`
- **THEN** parsing succeeds with `links` empty, `public_url` absent and each module's API base derived as `/api/<id>/v1`
