# Spec Delta

## Purpose

Publishes one OpenAPI 3.1 document, generated from the server code, that describes the core API and every enabled module's API, so clients and the Dart client generator always match the running server.

## ADDED Requirements

### Requirement: The server serves its OpenAPI document

The server SHALL serve an OpenAPI 3.1 document at `GET /api/openapi.json` with `Content-Type: application/json`, without authentication. Its `info.version` SHALL equal the server version.

#### Scenario: Fetching the document anonymously

- **WHEN** a client without a token sends `GET /api/openapi.json`
- **THEN** the response is 200 with a JSON document whose `openapi` field starts with `3.1.` and whose `info.version` equals the version in `/.well-known/stube`

### Requirement: The served document covers core and instance-enabled modules

The served document SHALL describe every core operation under `/api/v1/`, `GET /.well-known/stube`, and every REST operation of each module enabled on the instance under its mounted path, tagged with the module id. It SHALL NOT describe modules that are not installed or disabled instance-wide, nor any protocol route under `/dav/`.

#### Scenario: Module enabled

- **WHEN** the `files` module is installed and enabled
- **THEN** every `files` operation appears under a path starting with `/api/files/v1/` with tag `files`

#### Scenario: Module disabled in configuration

- **WHEN** the `photos` module is compiled in but disabled instance-wide in configuration
- **THEN** the served document contains no path starting with `/api/photos/` and no `photos` tag

#### Scenario: Protocol routes are not documented

- **WHEN** the calendar module mounts protocol routes under `/dav/calendar/`
- **THEN** the document contains no path starting with `/dav/`

#### Scenario: Every registered REST route is documented

- **WHEN** the gateway's route table is compared with the document's paths and methods at startup
- **THEN** every REST route under `/api/` except `/api/openapi.json` has a matching operation and every operation has a route, or startup fails listing the differences

### Requirement: Component names are unique across modules

Server startup SHALL fail when two contributors (core or modules) define a component schema, response or parameter with the same name but different content.

#### Scenario: Two modules define the same schema name

- **WHEN** modules `files` and `photos` both define a schema named `Item` with different fields
- **THEN** startup fails with an error naming `Item`, `files` and `photos`

### Requirement: The document states the shared API conventions

The document SHALL declare an `openIdConnect` security scheme pointing at `/.well-known/openid-configuration` with each protected operation listing its required scopes; an `Idempotency-Key` header parameter on every `POST`, `PUT`, `PATCH` and `DELETE` operation; a `Problem` schema used as `application/problem+json` for every documented error response; and `deprecated: true` on deprecated operations.

#### Scenario: Mutation documents idempotency and errors

- **WHEN** a module defines a `POST` operation
- **THEN** its entry lists the `Idempotency-Key` header parameter, a security requirement with the module's `write` scope, and 401, 403, 422 and 429 responses referencing the `Problem` schema

#### Scenario: Deprecated operation is flagged

- **WHEN** an operation is marked deprecated in code
- **THEN** its document entry has `deprecated: true`

### Requirement: Document generation is deterministic

For the same source and enabled modules, the generated document SHALL be byte-identical across runs and machines, with object keys in a stable order and a trailing newline.

#### Scenario: Two generations compared

- **WHEN** the document is generated twice from the same build
- **THEN** both outputs are byte-identical

### Requirement: The document can be generated offline

The `stube openapi` command SHALL print the document for every compiled-in module, with `info.version` set to `0.0.0-dev`, and exit without reading configuration, connecting to the database or binding a port. It SHALL differ from the served document only in `info.version` and in modules disabled by configuration.

#### Scenario: Generating in CI without a database

- **WHEN** `stube openapi` runs on a machine with no PostgreSQL and no `stube.toml`
- **THEN** it exits 0 and prints a document whose `info.version` is `0.0.0-dev`

#### Scenario: Offline and served documents agree

- **WHEN** every compiled-in module is enabled and the served document's `info.version` is replaced by `0.0.0-dev`
- **THEN** it is byte-identical to the output of `stube openapi`

### Requirement: The committed document matches the code

The repository SHALL contain the output of `stube openapi` for the default feature set at `server/openapi.json`. `make openapi` SHALL rewrite it, and `make api-check` and CI SHALL fail when the committed file differs from freshly generated output. A release version bump alone SHALL NOT change the file.

#### Scenario: Handler changed without regenerating

- **WHEN** a pull request changes an operation's parameters but not `server/openapi.json`
- **THEN** the CI `api` job fails and prints the difference

#### Scenario: Release pull request

- **WHEN** a release pull request bumps the crate version and nothing else
- **THEN** the CI `api` job passes

