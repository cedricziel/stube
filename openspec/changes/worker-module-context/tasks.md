## 1. Worker module contexts

- [x] 1.1 Add SDK regressions `worker_context_ready_defaults_to_noop` and `worker_context_hook_is_in_the_module_wit_contract`; observe them fail before implementation.
- [x] 1.2 Add the `selected_queues_return_only_their_module_owners` regression; observe it fail before implementing the selected-owner lookup.
- [ ] 1.3 Give selected queue owners capability-bound contexts before worker runtime startup, without module lifecycle calls or worker migrations; add and pass `worker_scratch_isolated_from_server_scratch`.
- [ ] 1.4 Verify denied authorization through the shared context builder and confirm only selected owners receive contexts; run focused SDK, jobs and worker tests plus required project verification.
