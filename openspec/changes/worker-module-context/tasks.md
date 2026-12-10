## 1. Worker module contexts

- [x] 1.1 Add SDK regressions `worker_context_ready_defaults_to_noop` and `worker_context_hook_is_in_the_module_wit_contract`; observe them fail before implementation.
- [x] 1.2 Add the `selected_queues_return_only_their_module_owners` regression; observe it fail before implementing the selected-owner lookup.
- [x] 1.3 Give selected queue owners capability-bound contexts before worker runtime startup, without module lifecycle calls or worker migrations; add `worker_scratch_isolated_from_server_scratch`.
- [x] 1.4 Verify denied authorization through the shared context builder and confirm only selected owners receive contexts; run focused SDK, jobs and worker tests plus required project verification.
  - `module_ctx_authz_is_bound_to_the_calling_module` gets `Forbidden` when a Notes job writes a Files tuple. `module_ctx_exposes_authz_that_checks_builtin_types` denies household management to a member. Both use the same `module_ctx` builder as worker startup.
  - `selected_queues_return_only_their_module_owners` excludes Photos when only the Files queue is selected. Worker startup applies that set before constructing the context or invoking the hook. `worker_prepares_named_scratch_and_propagates_hook_rejection` exercises the selected owner's hook through worker startup.
