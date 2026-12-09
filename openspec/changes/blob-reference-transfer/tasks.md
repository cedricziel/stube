## 1. Scoped blob reference transfer

- [x] 1.1 Add `job_reference_transfer_reuses_existing_reference_and_is_idempotent`, `job_reference_transfer_requires_source_reference`, `job_reference_transfer_rejects_request_and_foreign_household_scopes`, and `job_reference_transfer_rejects_foreign_module_owners`; run them and observe the expected failures before implementation.
- [x] 1.2 Add the additive Rust SDK and WIT operation, implement the same-module and job/event scope checks in the blob handle and store, then run focused Rust tests and `make check`.
- [ ] 1.3 Run OpenSpec validation and repository verification; simplify the diff, commit, and open a reviewable PR.
