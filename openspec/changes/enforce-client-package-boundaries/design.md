# Design

## Context

The Rust workspace already declares crate kinds and checks dependency directions in `scripts/check-architecture.py`. Dart has a shared Flutter workspace with reusable packages and apps; web is a pnpm workspace containing shared packages and module applications. Both have lint and type checks, but neither has an explicit package layering check.

## Goals / Non-Goals

**Goals:**

- Reject undeclared or forbidden package edges in Dart and web source imports.
- Keep allowed dependencies explicit, reviewable, and covered by negative tests.
- Run boundary checks from the normal `make check` target.

**Non-Goals:**

- Detect or automatically extract duplicated functions or UI components.
- Change runtime behavior, package APIs, or module contracts.
- Replace language linters, formatters, or type checkers.

## Decisions

- Add a dedicated Python checker and unit tests under `scripts/`, following the existing architecture-check pattern. It will inspect package manifests and statically recognizable source imports, normalize relative paths to owning packages, and report the importing package, target package, and source location.
- Maintain separate explicit dependency maps for Dart and web. Shared foundation packages may be depended on by apps and modules as appropriate; app packages cannot be dependencies of shared packages, and module packages cannot import another module's implementation. The initial maps will be grounded in current manifests and imports and will require deliberate updates when package ownership changes.
- Treat manifest dependencies and source imports as separate checks: a declared dependency may still violate layering, and an undeclared package import is also an error.
- Avoid scanning generated sources, build output, and tests for production dependency edges. Tests may use test-only dependencies without expanding production package permissions.
- Run the checker as part of `make check`; focused unit tests must prove a forbidden edge fails and an allowed edge passes before the checker is introduced.

## Risks / Trade-offs

- Static import parsing can miss dynamic or aliased imports. The checker should support the syntaxes used in this repository and fail clearly on package references it cannot resolve.
- Initial maps may expose existing violations. Resolve each by moving shared code to an existing or appropriately scoped shared package, or by recording a narrow justified exception in the map; do not silently broaden a package's access.
- The checker adds maintenance cost when package layouts change, offset by making architecture drift visible in CI.
