# Spec Delta

## Purpose

Provides the core-reserved `scratch` capability: a private, quota-limited temporary directory per module that is wiped on restart, so modules can keep working files and caches without touching user storage.

## ADDED Requirements

### Requirement: Scratch provider

The server SHALL provide the `scratch` capability: `ModuleCtx::scratch()` SHALL return a scratch service bound to the calling module's directory `<scratch.dir>/<module>` (mode 0700, owned by the server process user) when the module declares `scratch`, and SHALL return a capability error otherwise. A module declaring `scratch` SHALL start now that a provider exists.

#### Scenario: Declared capability

- **WHEN** `music` declares `scratch` and calls `ctx.scratch()`
- **THEN** it receives a service whose directory is `<scratch.dir>/music`

#### Scenario: Undeclared capability

- **WHEN** a module that does not declare `scratch` calls `ctx.scratch()`
- **THEN** the call fails with a capability error naming the module and `scratch`

#### Scenario: Startup with a declaring module

- **WHEN** the server starts with `music` enabled
- **THEN** startup does not fail for a missing `scratch` provider

### Requirement: Confinement

Scratch paths SHALL be relative, consist of segments matching `[A-Za-z0-9._-]+` other than `.` and `..`, total at most 255 bytes, and SHALL be opened without following symbolic links, so a module can neither leave its own directory nor reach another module's.

#### Scenario: Traversal refused

- **WHEN** a module calls `create("../photos/x")`
- **THEN** the call fails with `InvalidPath` and no file is created

#### Scenario: Symlink planted

- **WHEN** an entry inside the module's scratch directory is a symbolic link to `/etc` and the module opens a path through it
- **THEN** the call fails and nothing outside the scratch directory is read or written

### Requirement: Quota

Each module's scratch usage SHALL be limited by `[scratch] quotas.<module>` or `default_quota` (2 GiB by default); a write that would exceed the quota SHALL fail with `QuotaExceeded` and leave usage unchanged. `[scratch] quotas` naming a module that is not compiled in SHALL fail startup.

#### Scenario: Quota exceeded

- **WHEN** a module with a 1 GiB quota has written 1 GiB and writes one more byte
- **THEN** the write fails with `QuotaExceeded`

#### Scenario: Unknown module in quotas

- **WHEN** the configuration sets `[scratch] quotas = { musik = "8GiB" }`
- **THEN** startup fails naming `scratch.quotas.musik`

### Requirement: Wiped on restart

At startup the provider SHALL delete and recreate the directory of every module that declares `scratch`, and SHALL refuse to start when `[scratch] dir` is a symbolic link or not writable. Scratch content SHALL NOT be exported or backed up.

#### Scenario: Restart clears cache

- **WHEN** Music cached transcodes and the server restarts
- **THEN** `<scratch.dir>/music` is empty after startup

#### Scenario: Symlinked scratch dir

- **WHEN** `[scratch] dir` is a symbolic link
- **THEN** startup fails with an error naming `scratch.dir`
