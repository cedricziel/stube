# Design

## Context

See proposal.md for the motivation. In the current implementation `stube-jobs` mints an event `TxScope` before opening a household transaction, but `DeliveryTx::household` receives only the transaction. Household handlers therefore cannot pass the same trusted scope to the SDK's `Authz::write_scoped` and `remove_object_scoped` methods. The event lane owns an event-id scope; snapshot backfill owns a `snapshot:<source-prefix>` event scope for the transaction it shares across one page. Instance delivery has no household transaction.

## Goals / Non-Goals

**Goals:**

- Keep the transaction and its host-minted scope together for the lifetime of a household `DeliveryTx`.
- Let module code borrow that exact scope from the delivery context without adding a scope constructor to the module-facing SDK.
- Preserve the absence of a household scope in instance deliveries.
- Keep the Rust contract, WIT mapping, and author guidance consistent.
- Preserve optional snapshot subject versions as envelope metadata from provider through delivery.

**Non-Goals:**

- Changing event identity, retry/cursor behavior, or snapshot IDs.
- Adding authorization permissions, event types, REST endpoints, MCP tools, persistence, or a database migration.
- Letting a module mint or select a different event scope.
- Implementing the Photos consumer in this parent change; Photos will use the accessor in its dependent change once the SDK contract is stable.

## Decisions

### Keep the host-minted scope in `DeliveryTx`

Change the household delivery variant to own both `HouseholdTx` and the `TxScope` the host used to open it. Its host-only constructor accepts both values. Add a module-facing `household_scope()` accessor that returns `Some(&TxScope)` for a household delivery and `None` for an instance delivery. Keep `household_tx()`, `conn()`, and transaction extraction behavior unchanged. The accessor borrows the scope from the delivery, so the handler cannot replace it through the API.

This keeps the invariant at the transaction boundary instead of asking the handler to reconstruct the scope from `EventEnvelope` fields. `stube-jobs::lanes` will pass the event-id scope it already minted. Snapshot backfill will pass the snapshot scope it already used to begin the page transaction; individual synthetic envelopes in that page do not change that transaction actor. Instance delivery continues to use its existing constructor and stores no household scope.

Alternative considered: add a public `TxScope::for_event` constructor. Rejected because it would allow any module to turn a payload household and event id into system authority. Enabling `core-mint` in Photos is also rejected because modules may not depend on host-only constructors.

### Keep event scopes opaque and pair them with the transaction

Do not add fields to `EventEnvelope` or serialize the scope into CloudEvents. The Rust delivery context exposes a borrow of the host-created `TxScope`; fields remain private and the module-facing constructor stays unavailable. Existing scoped authorization continues to enforce that the scope actor is an event or job in the transaction's household and that writes name only the calling module's object types.

In WIT, keep `tx-scope` as a host-owned opaque resource. The event-handler import receives a borrowed scope alongside the household transaction; the host passes the same resource it used to begin that transaction. The guest cannot create a resource. The authorization host import uses the delivery call context and applies the same module-owned-object checks as the Rust implementation. No callback or Rust-only type crosses the WIT boundary.

### Preserve snapshot subject versions as metadata

Add an optional `subject_version` to `SnapshotRecord`, defaulting to `None` for sources without a version. The Files provider copies its row version into that field, and Jobs transfers it to `EventEnvelope.subject_version` for synthetic snapshot events. Keep the value out of the event `data`; it is envelope metadata used by consumers for subject ordering. Do not change the subject ID or synthesize a version when the provider has none.

### Version the additive module contract

Adding `DeliveryTx::household_scope()` is additive. Bump `MODULE_CONTRACT_VERSION` and the WIT package from `1.1.0` to `1.2.0`; there is no web or Dart contract change. Update the `stube-module` skill so module authors know that event handlers borrow the scope from their delivery context and must keep `core-mint` disabled.

### Persistence, events, and portability

The change owns no database schema or tables and needs no migration or rollback. It emits and consumes no new CloudEvents; it changes only the in-process context for existing deliveries. It writes no files and changes no user-data format or portability behavior. REST endpoints and MCP tools/resources are unchanged.

## Risks / Trade-offs

- **A scope could be paired with the wrong transaction** → Keep construction host-only; update both live and snapshot host call sites; test that the delivered household scope equals the one used to begin the transaction and that instance delivery has none.
- **Modules could misuse event authority** → The accessor returns only the current delivery's borrowed host scope; authorization continues to reject another household and foreign object types. Document that the scope is for scoped system writes, not a principal or general read permission.
- **WIT and Rust could drift** → Update the WIT handler mapping and package version in the same commit, with a contract-version consistency test.
- **Snapshot subject versions could be lost or duplicated in event data** → Test the Files provider metadata and the delivered envelope separately; preserve `None` for unversioned providers and keep the field in envelope metadata.

## Migration Plan

There is no data migration. Deploy the additive SDK and host changes together so every household delivery constructor supplies its scope. Roll back by reverting the SDK and host commit; the database and stored CloudEvents are unchanged. The Photos child change remains dependent on this parent until it is merged.

## Open Questions

None. The host scope must be obtained from the delivery transaction context rather than recreated from the event payload.
