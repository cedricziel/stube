# Spec Delta

## Purpose

Protects secrets the server must store (token signing keys, idempotent replies with credentials, sealed cursors) with one instance master key, so a database dump alone reveals none of them.

## ADDED Requirements

### Requirement: The master key is created once and never silently replaced

The server SHALL read the master key from `server.master_key_file` (default `<server.data_dir>/master.key`). When the file is missing and nothing has been sealed yet, it SHALL create the file with owner-only permissions and log its path. When sealed data exists and the file is missing, it SHALL refuse to start.

#### Scenario: First start

- **WHEN** the server starts with no key file and an empty database
- **THEN** it creates the key file readable only by its owner and logs the file path, not the key

#### Scenario: Key file lost after use

- **WHEN** the key file is missing and the database records that data was sealed
- **THEN** startup fails naming `server.master_key_file` and stating that the key must be restored from backup

### Requirement: A wrong or exposed master key aborts startup

The server SHALL refuse to start when the key file does not match the key check recorded for its version, is malformed, or is readable by group or others.

#### Scenario: Key from another instance

- **WHEN** the key file holds a valid key that differs from the one recorded at first use
- **THEN** startup fails naming `server.master_key_file` without printing either key

The key check of a version SHALL be an HMAC-SHA256 tag of a fixed label under that key, recorded when the version is first used. Startup SHALL compare the check of every version in the file with its recorded one. Versions recorded but no longer in the file (retired) SHALL NOT fail startup, provided the file still holds the highest recorded version.

#### Scenario: World-readable key file

- **WHEN** the key file has mode `0644`
- **THEN** startup fails naming the file and the required mode `0600`

### Requirement: Sealed values are bound to their purpose

Sealing SHALL use authenticated encryption with the purpose and caller-supplied context as associated data. Opening with a different purpose or context, or after any byte changed, SHALL fail without revealing the plaintext.

#### Scenario: Round trip

- **WHEN** a component seals a value for purpose `stube/cursor/v1` and opens it with the same purpose and context
- **THEN** it gets the original value

#### Scenario: Purpose mismatch

- **WHEN** a value sealed for purpose `stube/cursor/v1` is opened with purpose `stube/idempotency/v1`
- **THEN** opening fails

#### Scenario: Tampered value

- **WHEN** one byte of a sealed value is changed
- **THEN** opening fails

### Requirement: Master keys rotate without re-sealing

The key file MAY hold several versioned keys. The server SHALL seal with the highest version and open values sealed with any version still in the file.

#### Scenario: Rotation

- **WHEN** a value was sealed with key version 1 and the operator adds version 2 to the file and restarts
- **THEN** new values are sealed with version 2 and the old value still opens

#### Scenario: Retired version removed

- **WHEN** version 1 is removed from the file and a value sealed with version 1 is opened
- **THEN** opening fails naming key version 1

#### Scenario: Startup after retirement

- **WHEN** versions 1 and 2 were recorded and the operator removes version 1 from the file and restarts
- **THEN** startup succeeds and only values sealed with version 1 fail to open

### Requirement: Derived keys are stable per purpose

The server SHALL derive purpose-specific keys from every master key version still in the key file, so that the same purpose, context and version always yield the same key and different ones yield unrelated keys. A derived key SHALL seal and open values like the master key and compute and verify HMAC-SHA256 tags. Sealing and new tags SHALL use the highest version; opening a sealed value or verifying a tag SHALL use the version recorded in it, as long as that version is still in the file.

#### Scenario: Same inputs

- **WHEN** a key is derived twice for purpose `stube/idempotency/v1` and context `abc`
- **THEN** both derived keys are equal, and the key for context `abd` differs

#### Scenario: Keyed hash

- **WHEN** a component computes the tag of `{"q":"x"}` with the key derived for `mcp.audit` and verifies it, then verifies it against `{"q":"y"}`
- **THEN** the first verification succeeds and the second fails, and the tag differs from one computed with the key for `stube/cursor/v1`

#### Scenario: Value sealed with a derived key

- **WHEN** a value is sealed with the key derived for `mcp/confirmation-state/v1`/`abc` and opened with the key derived for `mcp/confirmation-state/v1`/`abd`
- **THEN** opening fails

#### Scenario: Derived-key read after rotation

- **WHEN** a value was sealed with the key derived for `stube/idempotency/v1`/`abc` under master key version 1, the operator adds version 2 and restarts, and the value is opened with the key derived for the same purpose and context
- **THEN** opening returns the original value, and a value sealed now with that derived key records version 2

#### Scenario: Derived tag after rotation

- **WHEN** a tag was computed with the key derived for `mcp.audit` under version 1 and is verified after version 2 was added
- **THEN** the verification succeeds for the same data and fails for other data

#### Scenario: Derived-key read after the version is retired

- **WHEN** version 1 is removed from the key file and a value sealed with a key derived under version 1 is opened
- **THEN** opening fails naming key version 1
