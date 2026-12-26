# Tasks

## 1. Preserve existing tasks and list associations in household exports

- [x] 1.1 Extend shopping_json_preserves_state and shopping_isolated_by_household to prove the migration preserves old rows, isolates names and exports membership before enabling mixed lists.
- [x] 1.2 Run focused database tests and verify, then trigger required CI on the storage PR.

## 2. Share mixed lists across household accounts

- [x] 2.1 Prove discovery, rename, retry, authorization and mixed membership with shared_task_lists and revoked_replay_denied, then implement REST/MCP services.
- [x] 2.2 Regenerate OpenAPI and clients for make api-check and verify existing app calls remain valid.
- [x] 2.3 Run focused tests and verify, then trigger required CI on the API PR.
