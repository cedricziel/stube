# Tasks

## 1. Centralize core dependency declarations

- [ ] 1.1 Add failing ownership fixtures for direct external versions, target-specific declarations, internal paths, and self-dev-dependency exceptions: `test_direct_external_version_is_rejected_with_workspace_guidance`, `test_target_specific_direct_external_dependency_is_rejected`, and `test_direct_internal_path_dependency_is_rejected`.
- [ ] 1.2 Centralize external versions for `stube-authz`, `stube-blobs`, `stube-db`, and `stube-identity`; preserve aliases and consumer options. The ownership fixtures above prove the rule.
- [ ] 1.3 Run `cargo metadata --no-deps --locked` and check those crates individually.

## 2. Centralize the remaining crates

- [ ] 2.1 Add the full-workspace fixture `test_workspace_dependencies_are_centralized` and confirm it fails while member manifests still declare direct versions.
- [ ] 2.2 Centralize external versions and applicable internal paths for the remaining crates, then run `test_workspace_dependencies_are_centralized` and wire the check into the architecture script.
- [ ] 2.3 Run `cargo metadata --no-deps --locked` and check supported crates individually.

## 3. Scope and enforce feature choices

- [ ] 3.1 Add a feature fixture that accepts consumer-local SQLx and UUID features and rejects specialized workspace features: `test_consumer_features_and_self_test_dependency_pass` and `test_specialized_workspace_feature_is_rejected`.
- [ ] 3.2 Move SQLx time and UUIDv7 support from workspace scope to the SDK and direct consumers; retain SQLx backend, TLS, storage, ML, and testing features with their consumers. `test_consumer_features_and_self_test_dependency_pass` proves the local declarations are allowed.
- [ ] 3.3 Document shared baselines, deliberate exceptions, and the limits of static feature checks.
- [ ] 3.4 Run `make check` and the project `verify` skill. Review each affected crate with `cargo tree -e features -p <crate>` and a standalone build.
