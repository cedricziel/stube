# Spec Delta

## Purpose

Defines where the server reads its settings from, in which order they override each other, how secrets are supplied, and how bad settings are reported.

## ADDED Requirements

### Requirement: Settings merge defaults, file and environment

The server SHALL build its configuration from built-in defaults, overridden by the TOML configuration file, overridden by `STUBE_*` environment variables.

#### Scenario: Environment overrides file

- **WHEN** `stube.toml` sets `[server] listen = "0.0.0.0:8080"` and `STUBE_SERVER__LISTEN=127.0.0.1:9000` is set
- **THEN** the server listens on `127.0.0.1:9000`

#### Scenario: Defaults only

- **WHEN** no configuration file exists and only `STUBE_DATABASE__URL` is set
- **THEN** the server listens on `127.0.0.1:8080`

### Requirement: Configuration is sectioned by owner

The file SHALL contain only sections registered by an owner: `[server]`, `[database]`, `[observability]` (this change), `[identity]`, `[authz]`, `[blobs]`, `[jobs]`, `[search]`, `[mcp]`, the subsections `[server.cors]` and `[server.rate_limit]` (gateway), and `[modules.<id>]`. Unknown sections and keys SHALL be detected only after every owner has registered.

#### Scenario: Top-level key outside a section

- **WHEN** `stube.toml` contains a top-level `listen = "0.0.0.0:8080"`
- **THEN** startup fails naming `listen` and pointing to `server.listen`

#### Scenario: Key of a section owned by another crate

- **WHEN** `stube.toml` contains `[identity] household_creation = "admins"`
- **THEN** startup does not report it as unknown and the identity component receives the value

#### Scenario: Unknown key in an owned section

- **WHEN** `stube.toml` contains `[server] lisen = "0.0.0.0:8080"`
- **THEN** startup fails naming `server.lisen` and the file path

### Requirement: The configuration file location is explicit or conventional

The server SHALL read the file named by `--config <path>`, else by `STUBE_CONFIG`, else `./stube.toml` if it exists. A file named explicitly that does not exist SHALL abort startup.

#### Scenario: Explicit file missing

- **WHEN** the server is started with `--config /etc/stube/missing.toml`
- **THEN** startup fails with an error naming `/etc/stube/missing.toml`

#### Scenario: No file and none named

- **WHEN** no `--config`, no `STUBE_CONFIG` and no `./stube.toml` exist
- **THEN** the server starts from defaults and environment variables

### Requirement: Environment variable names mirror the file's keys

A key at path `a.b.c` SHALL be overridable by `STUBE_A__B__C`: uppercase, sections joined by double underscores. In a module id segment a single underscore SHALL stand for a hyphen. `STUBE_LISTEN` SHALL remain an alias for `server.listen`; when both `STUBE_LISTEN` and `STUBE_SERVER__LISTEN` are set, `STUBE_SERVER__LISTEN` wins and the alias is ignored.

#### Scenario: Nested key

- **WHEN** `STUBE_DATABASE__MAX_CONNECTIONS=20` is set
- **THEN** `database.max_connections` is 20

#### Scenario: Legacy listen variable

- **WHEN** `STUBE_LISTEN=127.0.0.1:9000` is set
- **THEN** `server.listen` is `127.0.0.1:9000`

#### Scenario: Alias and canonical variable both set

- **WHEN** `STUBE_LISTEN=127.0.0.1:9000` and `STUBE_SERVER__LISTEN=127.0.0.1:9100` are set
- **THEN** `server.listen` is `127.0.0.1:9100`

#### Scenario: Hyphenated module id

- **WHEN** `STUBE_MODULES__PHOTO_TAGS__ENABLED=false` is set
- **THEN** the module `photo-tags` is disabled

### Requirement: Secrets can be read from files

For every key marked secret, the server SHALL accept the environment variable with a `_FILE` suffix naming a file whose contents, without one trailing newline, become the value. Setting both the variable and its `_FILE` variant SHALL abort startup.

#### Scenario: Database URL from a file

- **WHEN** `STUBE_DATABASE__URL_FILE=/run/secrets/db` points to a file containing the URL and a newline
- **THEN** the server connects with that URL without the newline

#### Scenario: Both forms set

- **WHEN** both `STUBE_DATABASE__URL` and `STUBE_DATABASE__URL_FILE` are set
- **THEN** startup fails naming both variables

#### Scenario: Unreadable secret file

- **WHEN** `STUBE_DATABASE__URL_FILE` names a file that cannot be read
- **THEN** startup fails naming the variable and the path

### Requirement: Secret values never appear in output

Values of secret keys, including module-declared ones, SHALL NOT appear in logs, error messages, traces or any HTTP response, also when the value has the wrong type or fails validation.

#### Scenario: Numeric-looking secret

- **WHEN** `STUBE_MODULES__MUSIC__API_TOKEN=123456` is set, `api_token` is declared secret by `music`, and validation of that key fails
- **THEN** the error names `modules.music.api_token` and does not contain `123456`

#### Scenario: Invalid database URL

- **WHEN** `database.url` is `postgres://stube:hunter2@db/stube` and the database refuses the connection
- **THEN** the logged error names `database.url` and does not contain `hunter2`

### Requirement: Modules declare secrets and validate their section before listening

A module manifest SHALL list its secret keys, which get `_FILE` support and redaction like core secrets. The server SHALL run each enabled module's configuration validation before binding any listener and abort startup on failure, naming the module and the key.

#### Scenario: Module secret from a file

- **WHEN** `music` declares `api_token` secret and `STUBE_MODULES__MUSIC__API_TOKEN_FILE=/run/secrets/music` is set
- **THEN** the `music` module reads the file's contents as `api_token`

#### Scenario: Unknown module key

- **WHEN** `stube.toml` contains `[modules.files] rot = "/srv/files"` and `files` does not accept `rot`
- **THEN** startup fails naming `modules.files.rot` before any port is bound

### Requirement: Invalid configuration aborts startup before listening

The server SHALL abort startup with a non-zero exit, before binding any listener, when the configuration has an unknown key, a value of the wrong type, a missing required value, or a `[modules.<id>]` section for a module that is not compiled in. The error SHALL name the key and its source.

#### Scenario: Typo in the file

- **WHEN** `stube.toml` contains `[database] max_conections = 5`
- **THEN** startup fails naming `database.max_conections` and the file path, and no port is bound

#### Scenario: Unknown module section

- **WHEN** `stube.toml` contains `[modules.music]` and no `music` module is compiled in
- **THEN** startup fails naming `modules.music`

#### Scenario: Missing database URL

- **WHEN** no source sets `database.url`
- **THEN** startup fails naming `database.url` and `STUBE_DATABASE__URL`

### Requirement: The public URL is validated

`server.public_url` SHALL be an absolute `http` or `https` URL without path, query or fragment, and SHALL use `https` unless its host is a loopback address or `localhost`. When unset it SHALL default to `http://<server.listen>` if that is a loopback address, and be required otherwise.

#### Scenario: Plain HTTP on a public host

- **WHEN** `[server] public_url = "http://home.example.org"`
- **THEN** startup fails naming `server.public_url` and stating that `https` is required

#### Scenario: Non-loopback listener without public URL

- **WHEN** `[server] listen = "0.0.0.0:8080"` and `server.public_url` is unset
- **THEN** startup fails naming `server.public_url`

#### Scenario: Loopback default

- **WHEN** `[server] listen = "127.0.0.1:8080"` and `server.public_url` is unset
- **THEN** the public URL is `http://127.0.0.1:8080`
