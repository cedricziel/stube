# Design

## Context

Branch protection requires the aggregate ci job. Workflow-level filters could leave it pending.

## Goals / Non-Goals

Skip unrelated jobs before runner allocation. Keep the existing job bodies, release database conditions and title checks.

## Decisions

A read-only selector uses Git's NUL-delimited diff with rename detection disabled so moves cover both paths. Compare the PR merge commit to its first parent to measure the effect on the tested tree with a depth-two checkout. Emit a JSON list for job conditions. Require selector success in the aggregate. Use full selection for shared CI inputs and unclassified paths.

## Risks / Trade-offs

Path rules must track cross-workspace dependencies. Exercise representative inputs in Python tests. No database schema, tables, events, household data, SDK or persistent formats change. Reverting the workflow and selector restores unconditional scheduling.
