# Tasks

## 1. Host-minted event scope in the SDK

- [x] 1.1 Add a borrowed household-scope accessor to `DeliveryTx`, keep its constructor host-only, and preserve `None` for instance delivery; first add and run the named failing integration test `household_delivery_exposes_the_scope_used_for_its_transaction`, with an assertion that the event actor scope is the same one used by the delivery lane.
- [x] 1.2 Pass the already-minted live-lane scope and snapshot-page scope into the trusted delivery context; first add and run `snapshot_delivery_exposes_the_page_transaction_scope` and verify the snapshot actor is `snapshot:<source-prefix>` while all records in that page share the same transaction scope.
- [x] 1.3 Add the opaque borrowed `tx-scope` to the WIT event-handler mapping, bump the Rust and WIT module contract from 1.1.0 to 1.2.0, and update `.claude/skills/stube-module/SKILL.md`; first extend and run `wit::tests::event_handler_wit_carries_opaque_delivery_scope` so it fails before the WIT mapping and version update.
- [x] 1.4 Carry optional `subject_version` from `SnapshotRecord` through Files and Jobs to `EventEnvelope.subject_version`, without adding it to event data; prove provider metadata and delivery propagation with regression tests.
- [x] 1.5 Run `make check` and the project verify skill; resolve any failures before opening the SDK PR.

## Workflow follow-up

- Once Group 5 lands, base the SDK implementation PR on current main, where the parent contract can be reviewed and validated independently. After its API is stable, stack the Photos group on the SDK head, use the delivery accessor in Photos, rerun the standalone module architecture check and focused lifecycle tests, and retarget the Photos PR to main after the SDK parent merges.
