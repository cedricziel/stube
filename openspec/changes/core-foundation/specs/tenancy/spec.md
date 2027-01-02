# Spec Delta

## Purpose

Isolates each household's data inside one shared PostgreSQL database, so a bug in a query or a module cannot read or write another household's rows.

## ADDED Requirements

### Requirement: Households are instance-level records

The core SHALL store each household as an instance-level record with a UUIDv7 id, a display name, a creation time and an optional deletion time. Accounts and memberships are not part of this capability; they belong to identity, which creates household records.

#### Scenario: Household created

- **WHEN** core code creates a household named "Ziel"
- **THEN** a household record exists with a UUIDv7 id whose global ID form is `stube:core:household:<uuid>`

#### Scenario: Empty name rejected

- **WHEN** core code creates a household with an empty or whitespace-only name
- **THEN** creation fails with a validation error and no record is written

### Requirement: Household deletion is a soft delete

Deleting a household SHALL set its deletion time and keep the record, so that it can be restored until its data is purged (`household-deletion`). A deleted household SHALL still accept household transactions for that purge.

#### Scenario: Household deleted

- **WHEN** core code deletes household A
- **THEN** A's record has a deletion time, is excluded from the list of active households, and a household transaction for A can still delete A's rows

#### Scenario: Deleting twice

- **WHEN** core code deletes household A again
- **THEN** the deletion time is unchanged

### Requirement: Tenant-scoped reads see only the current household

Every tenant-scoped table SHALL carry a `household_id` (non-null, except instance rows of the core job tables), and a transaction opened for household A SHALL see only rows whose `household_id` is A, whatever the query's own filters say.

#### Scenario: Reading own rows

- **WHEN** household A has 3 rows in `m_files.items` and a transaction for A selects all rows
- **THEN** it returns those 3 rows

#### Scenario: Reading another household's rows is denied

- **WHEN** a transaction for household B selects from `m_files.items` with `WHERE household_id = <A>`
- **THEN** it returns no rows

### Requirement: Tenant-scoped writes cannot target another household

The database SHALL reject inserts and updates in a household transaction that would leave a row with a different `household_id`, and SHALL make rows of other households invisible to updates and deletes.

#### Scenario: Insert for the current household

- **WHEN** a transaction for household A inserts a row with `household_id = A`
- **THEN** the insert succeeds

#### Scenario: Insert for another household is denied

- **WHEN** a transaction for household A inserts a row with `household_id = B`
- **THEN** the statement fails with a row-level security violation and the transaction is rolled back

#### Scenario: Delete of another household's row is denied

- **WHEN** a transaction for household B deletes a row that belongs to household A by its id
- **THEN** zero rows are affected and the row still exists

### Requirement: Without a household no tenant rows are visible

A database session without a household setting SHALL see no rows in tenant-scoped tables and SHALL be unable to insert into them, unless the table declares an instance-scope policy and the session is in instance scope.

#### Scenario: Instance transaction queries tenant table

- **WHEN** an instance transaction selects from `m_files.items`, which declares no instance-scope policy
- **THEN** it returns no rows

#### Scenario: Plain session

- **WHEN** a session with neither a household nor instance scope selects from `core.households`
- **THEN** it returns no rows

### Requirement: Cross-household access goes only through instance-scope policies

No database connection SHALL bypass row-level security. Work spanning households SHALL use an instance transaction, which sees exactly the rows that a table's explicit instance-scope policy admits.

#### Scenario: Instance transaction lists households

- **WHEN** an instance transaction selects from `core.households`
- **THEN** it returns every household, including deleted ones

#### Scenario: Household transaction lists households

- **WHEN** a transaction for household A selects from `core.households`
- **THEN** it returns only household A's record

#### Scenario: Household transaction writes households

- **WHEN** a transaction for household A updates the name of household A in `core.households`
- **THEN** zero rows are affected and the name is unchanged

### Requirement: No state survives a transaction on a pooled connection

Every transaction SHALL set both the household and the scope setting, leaving the unused one empty. A connection returned to the pool SHALL carry no session settings or temporary tables from the previous transaction, and the server role SHALL be unable to create temporary tables.

#### Scenario: Connection reuse

- **WHEN** a transaction for household A commits and the pool hands the same connection to a transaction opened without a household
- **THEN** that transaction sees no rows of household A

#### Scenario: Session-level scope left behind

- **WHEN** code in a household transaction for A runs `SET stube.scope = 'instance'` (session level) and the connection is reused for a transaction for household B
- **THEN** the transaction for B sees only household B's rows in tables with an instance-scope policy

#### Scenario: Scope changed inside the transaction

- **WHEN** code in a household transaction for A runs `SET LOCAL stube.scope = 'instance'` or `SELECT set_config('stube.household_id', '<B>', true)` and then reaches `commit`
- **THEN** the transaction is rolled back and the caller receives the `internal` problem, so no row admitted by the changed setting is read or written as committed work

#### Scenario: Temporary table

- **WHEN** code in a household transaction runs `CREATE TEMP TABLE scratch AS SELECT * FROM items`
- **THEN** the statement fails with a permission error

#### Scenario: Role allowed to create temporary tables

- **WHEN** the server role has the `TEMP` privilege on the database
- **THEN** startup fails with an error naming the privilege and the `REVOKE` statement that removes it

### Requirement: Startup refuses unprotected tenant tables

After migrations, the server SHALL verify that every table in `core` (except migration bookkeeping) and module schemas has forced row-level security whose permissive policies are exactly those created by the core helpers, that module tables have a non-null `household_id` and the isolation policy, and that no other non-system schema holds relations. Otherwise it SHALL refuse to start.

#### Scenario: Module table without isolation

- **WHEN** a `files` migration creates `m_files.items` with `household_id` but does not enable the isolation policy
- **THEN** startup fails naming `m_files.items`

#### Scenario: Module table without household column

- **WHEN** a `files` migration creates `m_files.settings` without a `household_id` column
- **THEN** startup fails naming `m_files.settings`

#### Scenario: Core table without row-level security

- **WHEN** a core migration creates `core.memberships` without enabling and forcing row-level security
- **THEN** startup fails naming `core.memberships`

#### Scenario: Extra permissive policy

- **WHEN** a `files` migration adds `CREATE POLICY share_read ON items USING (true)`
- **THEN** startup fails naming `m_files.items` and `share_read`

#### Scenario: Altered helper policy

- **WHEN** a migration replaces the expression of `stube_tenant_isolation` on `m_files.items` with `household_id IS NOT NULL`
- **THEN** startup fails naming `m_files.items` and `stube_tenant_isolation`

#### Scenario: Relation outside the managed schemas

- **WHEN** a migration creates a table `public.cache` or a materialized view `m_files.stats`
- **THEN** startup fails naming the relation

#### Scenario: Replaced isolation helper

- **WHEN** a migration or an operator replaces the body of `core.current_household()` or adds an overload of it
- **THEN** startup fails naming the helper function

#### Scenario: Nullable household in a job table

- **WHEN** `core.jobs` has a nullable `household_id` and only the helper policies
- **THEN** startup succeeds, and the same shape on any other table fails

### Requirement: Startup refuses database roles that bypass row-level security

The server SHALL refuse to start when its database role is a superuser, has the `BYPASSRLS` attribute, or is a member of a role that is, because such a role can ignore household isolation.

#### Scenario: Superuser connection

- **WHEN** `database.url` connects as a PostgreSQL superuser
- **THEN** startup fails with an error explaining that a non-superuser role without `BYPASSRLS` is required

#### Scenario: Inherited superuser membership

- **WHEN** the server role is a member of `postgres` through `GRANT postgres TO stube`
- **THEN** startup fails naming the role `postgres`

### Requirement: Modules open transactions only from core-minted scopes

The module context SHALL open a transaction only for a scope the core minted from an authenticated principal, a claimed job or a delivered event, with the module's schema first on the search path. A module SHALL have no way to name an arbitrary household or open an instance transaction.

#### Scenario: Module transaction

- **WHEN** the `files` module opens a transaction from the scope of a request authenticated for household A and runs `SELECT * FROM items`
- **THEN** the query reads `m_files.items` restricted to household A

#### Scenario: Principal without household

- **WHEN** a handler asks for a scope from an instance-admin principal that has no household
- **THEN** it fails with `403` and problem type `urn:stube:problem:household-required`

#### Scenario: Household ID from a request body is not a scope

- **WHEN** a handler for household A has a household ID B taken from the request body
- **THEN** it cannot open a transaction for B, because a scope can only be obtained from A's principal
