# Design

## Context

The opt-in module already limits m_calendar.events to 2,000 resources per
household. Each payload may reach one MiB.

## Goals / Non-Goals

Find shared series and edit the supported weekly profile. Keep the original
resource as the source of truth. No schema, SDK, CloudEvent or disk changes.

## Decisions

List only ordered global IDs under Store::open with calendar:read. Fetch each
series by local UUID on REST. Reuse the same module bundle in Hub's authenticated
webview and the desktop. Expand weekly times using the embedded VTIMEZONE,
then format instants locally. Use create-only PUT and conditional replacement
with the fetched ETag. Retain the same request and key on uncertain retries.

## Risks / Trade-offs

Bound client reads and disclose incomplete results. Clear stale data on denial.
Limit creation to explicitly supported zone rules. Preserve unknown imported
resources and never silently replace a different exception. Real phone checks
remain part of #1609.
