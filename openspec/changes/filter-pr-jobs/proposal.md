# Proposal

## Why

Every ordinary pull request currently starts PostgreSQL, Flutter, Chromium and an image build, even for a prose edit.

## What Changes

Select jobs from the combined paths changed by each ordinary PR. Keep the required CI result and title lint available. Preserve full main, manual and release validation.

## Capabilities

This tooling change affects neither core nor modules. It adds no product capability, REST endpoint or MCP tool. GitHub Actions defines scheduling, so no interoperability standard applies.

## Impact

Only CI scheduling and its regression tests change. Local checks, publishing, branch rules and compatibility layers are outside scope.

## Spec amendments

The active distribution change owns the release-pipeline and smoke-test specs. Align their PR triggers with image inputs, including embedded web assets. Client-only PRs skip both.
