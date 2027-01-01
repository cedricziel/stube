# Design

## Context

The core-foundation Calendar walkthrough describes a much larger application.
Use its well-known claim, app passwords and protocol routes. Declare only
capabilities in use. No SDK or module contract change is needed.

## Goals / Non-Goals

One household collection, with the same rights for every current non-guest
member. This change has no personal collection; `member-calendars` adds one beside
it. Never scan device calendars or copy a mixed calendar into the household. Start with one weekly series per file.
Support multiple independent resources so importing never replaces a neighbour.

## Decisions

1. Preserve the submitted UTF-8 VCALENDAR bytes, including VTIMEZONE, UID,
   RRULE and detached VEVENTs keyed by the original RECURRENCE-ID. Reject
   unsupported or ambiguous input before committing. Limit a resource to
   1 MiB. Never dereference embedded URLs. Let phones render local times.
   A synthetic portable file pair exercises import before server integration.
2. Calendar owns schema `m_calendar`. Store `events` with household_id,
   UUIDv7 id, DAV name, UID, original bytes and strong ETag. Uniqueness of
   id, DAV name and UID is household-local. Use a schema-only migration
   with forced RLS. Restore the pre-upgrade backup and previous binary for
   rollback. Export the original .ics bytes to disk on request. No CloudEvents
   emitted or consumed in this scope.
3. One service opens a household transaction from the principal, checks
   current member permission via SDK authz and enforces calendar:read or
   calendar:write. Refuse guests and unbound credentials. Check before
   lookup, conditionals and replay. Atomically enforce create-only or matching
   revision and commit idempotency completion with a REST mutation. Use
   UUIDs on REST and global ids for authz. Treat returned text as untrusted.
4. Claim /.well-known/caldav for /dav/calendar/. Use ProtocolSpec and
   stube-dav for OPTIONS, PROPFIND, calendar-query, calendar-multiget,
   GET, HEAD, conditional PUT, and PUT or DELETE without a condition that create, replace or
   delete what is there and keep the version before. DAV uses native statuses and XML errors.
   Document a ParityExemption for transport discovery and sync. Content
   operations share the REST/MCP service. Recheck access on every request.
   Start with full refresh and ETags. Limit new series to 20,000 for each calendar
   so a full listing always fits (raised from 2,000 for a household by `member-calendars`). Do not advertise incremental sync.
   A visibility change advances the core ACL epoch and forces resync.

## Risks / Trade-offs

Phones differ in discovery, filters, recurrence encoding and conditional
writes. Ship the module in the default build and image, but keep it off for each
household until an owner or admin turns it on, at least until the two-phone
drill succeeds.
Reject unsupported filters explicitly. Exercise the supported clients'
actual requests before claiming compatibility. A member can keep an already
downloaded copy after leaving. Revocation prevents future access.

## Initial file profile

This profile is replaced by `member-calendars` group 1, which accepts the events
that calendar programs write. The rest of this section describes the first version.

The local check and import reader share the pure stube-ical helper. Start
with the two drill files' explicit VTIMEZONE, zoned start and end, uppercase
properties, weekly COUNT up to 520 (ten years of weekly occurrences) and at
most one exception. Reject additional properties, including CLASS and alarms,
rather than passing hidden data to another member. The local check reads
stdin and never logs fields. It checks structure, not the accuracy of supplied
zone rules or the sensitivity of text. Revisit the profile against actual
phone exports before enabling CalDAV.
