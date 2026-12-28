# Spec Delta

## Purpose

Defines how modules are declared, ordered, migrated, started and stopped, and what they may contribute to the core, so every module plugs into the server the same way.

## ADDED Requirements

### Requirement: Module identifiers are validated at registration

The server SHALL accept a module only if its id matches `[a-z][a-z0-9-]*`, is at most 32 characters, is not already registered, does not match `v[0-9]+`, and is not reserved for the core: `core`, `identity`, `authz`, `jobs`, `events`, `blobs`, `search`, `mcp`, `admin`, `api`. A rejected module SHALL abort startup with an error naming the id.

#### Scenario: Duplicate module id

- **WHEN** two modules with id `files` are registered
- **THEN** startup fails with an error naming `files` and no listener accepts API requests

#### Scenario: Reserved or malformed id

- **WHEN** a module declares the id `core`, `search` or `Files`
- **THEN** startup fails with an error naming the offending id

### Requirement: Modules declare a compatible contract version

The core SHALL publish a semantic module contract version, and every module manifest SHALL declare the contract range it was built for. The server SHALL refuse to start a module whose range does not include the core's contract version.

#### Scenario: Compatible module

- **WHEN** the core's contract version is `1.3.0` and module `notes` declares `^1`
- **THEN** `notes` is accepted

#### Scenario: Module built for a newer major version

- **WHEN** the core's contract version is `1.3.0` and module `notes` declares `^2`
- **THEN** startup fails with an error naming `notes`, its range `^2` and the core version `1.3.0`

#### Scenario: Module needing a newer minor version

- **WHEN** the core's contract version is `1.3.0` and module `notes` declares `^1.4`
- **THEN** startup fails naming `notes` and `^1.4`

### Requirement: Modules declare the core services they use

A manifest SHALL list the core capabilities the module uses, from `db`, `blobs`, `search`, `activity`, `jobs`, `events`, `mcp`, `authz`, `http_outbound` (with a host allowlist or `any`), `notify`, `mail` and `scratch`. Using an undeclared capability SHALL fail with an error; declaring one the server does not provide SHALL abort startup.

#### Scenario: Undeclared capability used

- **WHEN** module `notes` declares only `db` and calls the blob service through its context
- **THEN** the call fails with an error naming `notes` and `blobs`, and a warning is logged

#### Scenario: Declared capability not provided

- **WHEN** module `calendar` declares `notify` and the server has no notification service
- **THEN** startup fails naming `calendar` and `notify`

#### Scenario: Unknown capability name

- **WHEN** a module declares the capability `telepathy`
- **THEN** startup fails naming the module and `telepathy`

### Requirement: Only the core pseudo-module holds the id core

The built-in core pseudo-module SHALL be the only holder of the id `core`: the server registers it itself and it is exempt from the reserved-id rule. Any other module declaring a reserved id, `core` included, SHALL be rejected.

#### Scenario: External module named core

- **WHEN** a module other than the built-in core pseudo-module declares the id `core`
- **THEN** startup fails naming the id `core`

### Requirement: Core crates contribute through the core pseudo-module

The core crates SHALL contribute routes, types, jobs, events and tools through one built-in module with id `core` that has a context and contributions like any module and passes the same validation.

#### Scenario: Core contribution validated

- **WHEN** two core crates both contribute a route at `/.well-known/openid-configuration`
- **THEN** startup fails naming `core` and `/.well-known/openid-configuration`

### Requirement: Startup order follows declared module requirements

A module MAY declare the ids of modules it requires, for startup and migration ordering only. The server SHALL migrate and start modules in an order where every module comes after the modules it requires, after the core, breaking ties by module id so the order is deterministic.

#### Scenario: Required module starts first

- **WHEN** `photos` requires `files` and both are enabled
- **THEN** the `files` schema is migrated and `files` is started before `photos`

#### Scenario: Independent modules

- **WHEN** `photos` and `files` are enabled and neither requires the other
- **THEN** `files` is migrated and started before `photos`

### Requirement: Missing or cyclic requirements abort startup

The server SHALL refuse to start when an enabled module requires a module that is not compiled in or is disabled, or when requirements form a cycle. The error SHALL name the modules involved.

#### Scenario: Required module disabled

- **WHEN** `photos` requires `files` and configuration sets `modules.files.enabled = false`
- **THEN** startup fails with an error naming `photos` and `files`

#### Scenario: Requirement cycle

- **WHEN** module `a` requires `b` and `b` requires `a`
- **THEN** startup fails with an error naming the cycle `a -> b -> a`

### Requirement: Disabled modules are inert

A compiled-in module whose instance configuration sets `enabled = false` SHALL not be migrated, started, listed in discovery or routed to, and its contributions SHALL not be collected. Its existing schema and data SHALL be left untouched.

#### Scenario: Requests to a disabled module

- **WHEN** `files` is disabled and a client sends `GET /api/files/v1/anything`
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Data survives disabling

- **WHEN** `files` is disabled and later re-enabled
- **THEN** the rows in schema `m_files` are unchanged and no migration is re-applied

### Requirement: A failed module start rolls back startup

If a module's start fails, the server SHALL stop the modules it already started in reverse start order and exit with a non-zero status, without serving API requests.

#### Scenario: Second module fails to start

- **WHEN** `files` starts successfully and `photos` returns an error from start
- **THEN** `files` is stopped, the error is logged with the module id, and the process exits non-zero

### Requirement: Graceful shutdown stops modules in reverse order

On SIGTERM or SIGINT the server SHALL stop accepting connections, let in-flight requests finish for up to the configured shutdown timeout, then stop modules in reverse start order and close the database pool.

#### Scenario: In-flight request during shutdown

- **WHEN** a request is in progress and the server receives SIGTERM
- **THEN** the request completes, new connections are refused, and modules are stopped afterwards in reverse start order

#### Scenario: Shutdown timeout exceeded

- **WHEN** an in-flight request is still running after the shutdown timeout
- **THEN** the server aborts it, stops the modules and exits

### Requirement: Migrations are applied per schema before modules start

The server SHALL apply embedded migrations at startup: the `core` schema first, then one `m_<module>` schema per enabled module in startup order (hyphens in the id become underscores). Each migration SHALL run in its own transaction and be recorded with its source (core component or module), version and checksum.

#### Scenario: Fresh database

- **WHEN** the server starts against an empty database with the `files` module enabled
- **THEN** schemas `core` and `m_files` exist, every embedded migration is recorded as applied, and only then is `files` started

#### Scenario: Restart with nothing pending

- **WHEN** the server restarts and every embedded migration is already recorded
- **THEN** no migration SQL is executed

#### Scenario: Failing migration

- **WHEN** a migration's SQL fails
- **THEN** its changes are rolled back, it is not recorded, and startup fails naming the schema and version

### Requirement: Migrations change schema only

Migrations SHALL contain only schema statements on their own schema. The server SHALL refuse a migration with a top-level `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `COPY`, `TRUNCATE` or `DO`, a data-modifying statement (`INSERT`, `UPDATE`, `DELETE` or `MERGE`) inside a `WITH` clause, dollar-quoted code outside a function or procedure definition, references to other schemas except the core isolation helpers, or row-level security and policy statements.

#### Scenario: Backfill in a migration

- **WHEN** a `files` migration contains `UPDATE items SET size_bytes = 0`
- **THEN** startup fails naming `m_files`, the migration version and the statement kind, and nothing of that migration is applied

#### Scenario: Data-modifying CTE

- **WHEN** a migration contains `WITH removed AS (DELETE FROM core.schema_migrations RETURNING source) SELECT count(*) FROM removed`
- **THEN** startup fails naming the migration and `DELETE`, and nothing of that migration is applied

#### Scenario: Anonymous code block

- **WHEN** a migration contains `DO $$ BEGIN UPDATE items SET size_bytes = 0; END $$`
- **THEN** startup fails naming the migration and `DO`

#### Scenario: Reference to another schema

- **WHEN** a `files` migration creates a view over `m_photos.albums` or `core.memberships`
- **THEN** startup fails naming the migration and the foreign schema

#### Scenario: Policy statement

- **WHEN** a migration contains `CREATE POLICY` or `ALTER TABLE items DISABLE ROW LEVEL SECURITY`
- **THEN** startup fails naming the migration and the statement kind

#### Scenario: Isolation helper call

- **WHEN** a `files` migration runs `SELECT core.enable_tenant_isolation('items')`
- **THEN** the migration is applied

#### Scenario: DML inside a function body

- **WHEN** a migration creates a trigger function whose body contains `UPDATE`
- **THEN** the migration is applied

### Requirement: Migrations cannot create code that changes the household binding

Tenant policies read the household from the setting `stube.household_id`, so migration code SHALL have no path to a setting. The server SHALL refuse a migration that, function bodies included, calls `set_config`, uses `SET` or `RESET`, declares `SECURITY DEFINER`, runs dynamic SQL or uses a language but `sql` or `plpgsql`. Besides migration 1, the one exception is `core/db` 10, matched by source, version and exact text, so that the backup login stays read-only.

#### Scenario: Function that switches the household

- **WHEN** a `files` migration creates a function whose body runs `SELECT set_config('stube.household_id', other, true)`
- **THEN** startup fails naming `m_files`, the migration version and `set_config`, and nothing of that migration is applied

#### Scenario: Function with a setting clause

- **WHEN** a migration creates a function with `SET stube.household_id = '…'` in its definition
- **THEN** startup fails naming the migration and the `SET` clause

#### Scenario: Dynamic SQL in a function body

- **WHEN** a migration creates a function whose body runs `EXECUTE format('SELECT set_config(%L, %L, true)', …)` or calls `query_to_xml('SELECT set_config(…)', true, false, '')`
- **THEN** startup fails naming the migration and `EXECUTE` or `query_to_xml`

#### Scenario: Security definer function

- **WHEN** a migration creates a function declared `SECURITY DEFINER`
- **THEN** startup fails naming the migration and `SECURITY DEFINER`

#### Scenario: Any change to the excepted migration

- **WHEN** the text of `core/db` 10 differs in one character, or it appears under another source or version
- **THEN** startup fails like for any other migration that declares `SECURITY DEFINER`

#### Scenario: Trigger function without settings or dynamic SQL

- **WHEN** a migration creates a `plpgsql` trigger function that updates a column of its own table
- **THEN** the migration is applied

### Requirement: Applied migrations are immutable

The server SHALL refuse to start when the checksum of an embedded migration differs from the checksum recorded when it was applied.

#### Scenario: Edited migration

- **WHEN** migration `m_files` version 2 was applied and its embedded SQL has since changed
- **THEN** startup fails naming `m_files` version 2 and no further migrations run

### Requirement: A binary older than the database refuses to start

The server SHALL refuse to start when a schema has a recorded migration version that the binary does not embed.

#### Scenario: Downgrade attempt

- **WHEN** the database records `m_files` version 5 and the binary embeds `m_files` versions 1 to 4
- **THEN** startup fails with an error naming `m_files` version 5

### Requirement: Concurrent instances migrate one at a time

When several server processes start against the same database, the server SHALL ensure only one applies migrations at a time and the others see the result.

#### Scenario: Two processes start together

- **WHEN** two server processes start at the same moment against an empty database
- **THEN** each migration is applied exactly once and both processes become ready

### Requirement: Snapshot sources make backfill possible

A module MAY contribute one snapshot source per event type prefix, which pages through the household's current objects as records of type `<prefix>.snapshot`. An event subscriber MAY declare `backfill: true` only for a prefix that an enabled module serves with a snapshot source; otherwise startup SHALL fail.

#### Scenario: Backfill with a source

- **WHEN** `contacts` contributes a snapshot source for `dev.stube.contacts.contact` and `calendar` declares a backfill subscriber for it
- **THEN** startup succeeds and snapshot records have type `dev.stube.contacts.contact.snapshot`

#### Scenario: Backfill without a source

- **WHEN** `calendar` declares a backfill subscriber for `dev.stube.contacts.contact` and `contacts` is disabled for the instance
- **THEN** startup fails naming `calendar` and `dev.stube.contacts.contact`

#### Scenario: Two sources for one prefix

- **WHEN** two modules contribute a snapshot source for the same prefix
- **THEN** startup fails naming both modules and the prefix

### Requirement: Contributions are validated before listeners bind

Every contribution a module or the core makes SHALL be checked by the validator its kind registers, before any listener binds. A failure SHALL abort startup naming the module, the contribution kind and the item. Contributions of a kind no compiled-in component handles SHALL abort startup.

#### Scenario: Invalid contribution

- **WHEN** module `notes` contributes an object resolver for type `Note`
- **THEN** startup fails naming `notes`, `object-resolver` and `Note`, and no port is bound

#### Scenario: Duplicate keyed contribution

- **WHEN** module `notes` contributes two object resolvers for type `note`
- **THEN** startup fails naming `notes` and `note`

### Requirement: Well-known names are claimed once

A module MAY claim a `/.well-known/<name>` entry that redirects to its protocol mount. The server SHALL refuse a name claimed twice or owned by the core (`stube`, `openid-configuration`, `security.txt` and every name starting with `oauth-`). The core serves its own well-known names as routes contributed through the `core` pseudo-module, never as claims, so the refusal applies to every claim whatever its owner.

#### Scenario: Valid claim

- **WHEN** module `calendar` claims `caldav` with target `/dav/calendar/`
- **THEN** startup succeeds and the claim is registered for serving

#### Scenario: Duplicate claim

- **WHEN** modules `calendar` and `tasks` both claim `caldav`
- **THEN** startup fails naming `caldav`, `calendar` and `tasks`

#### Scenario: Core-owned name

- **WHEN** a module claims `oauth-authorization-server`
- **THEN** startup fails naming the module and `oauth-authorization-server`

### Requirement: Modules receive only their own configuration section

The server SHALL give each module the contents of `[modules.<id>]` from the configuration, without the `enabled` key, and no other section.

#### Scenario: Module reads its settings

- **WHEN** the configuration contains `[modules.files] root = "/srv/files"` and a database URL
- **THEN** the `files` module can read `root` and cannot read the database URL through its context

### Requirement: Modules depend only on the public SDK

Every workspace crate SHALL declare its kind, and `make check` SHALL fail when a module crate depends on a workspace crate other than `stube-sdk` or a helper crate, or enables the host-only `core-mint` feature. First-party modules SHALL follow the same rule.

#### Scenario: Module crate depends on a core crate

- **WHEN** a crate declared `kind = "module"` lists `stube-db` as a dependency
- **THEN** the architecture check fails and names both crates and the violated rule

#### Scenario: Module crate depends on the SDK and a helper crate

- **WHEN** a crate declared `kind = "module"` depends only on `stube-sdk` and a crate declared `kind = "helper"`
- **THEN** the architecture check passes

#### Scenario: Module crate enables core-mint

- **WHEN** a crate declared `kind = "module"` enables the `stube-sdk/core-mint` feature
- **THEN** the architecture check fails

#### Scenario: Crate without a declared kind

- **WHEN** a workspace crate has no `[package.metadata.stube] kind`
- **THEN** the architecture check fails and names the crate
