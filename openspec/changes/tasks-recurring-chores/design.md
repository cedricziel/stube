# Design

## Context

Shopping supplies the Tasks module and mobile entry point. A chore has a due date and responsible person. It never needs a Calendar object.

## Goals / Non-Goals

Keep a weekly commitment visible across two sessions. Completion is explicit. No history, timers or schedule engine.

## Decisions

- A schema-only migration adds m_tasks.chores with household_id, UUIDv7 id, trimmed title (1–200 characters), due_on DATE and assignee account ID. Use a composite household and id key and forced RLS via core.enable_tenant_isolation. Roll back with the pre-upgrade backup and previous binary.
- Use the shopping service's account, household edit and scope checks in every interactive operation. Register tasks/chore for authorization and resolution. A phone uses the existing authorized household member list for names and selection. Never store names or emails. In the principal's transaction verify the selected account against Authz.list_subjects for household edit. Assignment grants no permissions.
- Suppress departed or ineligible assignees on read and export, displaying Unassigned. Recheck on completion. When unassigned, require the completing member to explicitly take responsibility for the next occurrence. A late submission for a formerly assigned chore must first refresh.
- Atomically update by household, local chore id and expected due date. Add seven calendar days to that date. Reject stale dates and advances outside the four-digit year range. Use gateway replay for both mutations and the same service for MCP.
- Include UTF-8 chores.json with title, stable ID, due date, weekly frequency and eligible assignee ID in owner-authorized household export under the host job scope, omit chores from all account exports and include the table in tenant purge. No ordinary filesystem writes. No CloudEvents emitted or consumed.

## Risks / Trade-offs

A chore more than a week late may still be overdue after completion. Display the resulting date without silently skipping missed weeks. Render date components directly so a phone's time zone cannot shift the day.
