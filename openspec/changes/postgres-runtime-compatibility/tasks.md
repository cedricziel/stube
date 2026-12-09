# Tasks

## 1. PostgreSQL compatibility coverage

- [x] 1.1 Add regression tests `scripts/tests/test_postgres_compatibility.py::test_ci_pins_multiarch_pg16_and_pg19_images` and `::test_seed_fixture_covers_two_households_and_database_records`; run them red before adding the CI pins or fixture.
- [ ] 1.2 Add the reusable seeded SQL fixture and disposable PostgreSQL 17 to 19 logical restore check; prove `pg17_to_pg19_preserves_migration_checksums_and_seeded_state` with the actual application role, and prove `restore_failure_cleans_run_resources` with an injected restore failure.
- [ ] 1.3 Add `make postgres-compatibility-check`, the PostgreSQL 16 and 19 Rust test matrix, and the dedicated restore CI job; prove both CI jobs invoke the pinned images and the restore scenario passes in PR CI.
- [ ] 1.4 Run `make check` and the project `verify` skill when the shared local slot is released; use PR CI for the PostgreSQL 17 to 19 restore and record its observed restore and cleanup results before marking this task complete.

## Workflow follow-up

- Distribution group 19.5 remains unchecked and owns the later nightly end-to-end smoke integration. Reuse this group's fixture and command after that group is ready.
- Keep the deployed PostgreSQL 17 default unchanged until a separate reviewed change.
