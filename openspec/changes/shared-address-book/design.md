# Design

## Context

The gateway already authenticates protocol routes and supports well-known
claims. The core-foundation Contacts example describes a future birthday
index. This workflow needs only contacts chosen for sharing.

## Goals / Non-Goals

Support two independently authenticated members using a small shared book.
Leave personal accounts and the default destination unchanged. Private books,
whole contacts and import are in `member-address-books`, which also raises the
limit of 2,000 contacts and replaces the first-number correction below. No invitation
roles, search index, shared calendar infrastructure or background imports.

## Decisions

- Register `carddav` at `/dav/contacts/` via WellKnownClaim. Use ProtocolSpec
  and the existing DAV helper. Discover the current principal, home and
  Household collection. Use complete ETag listings and addressbook-multiget
  for refresh. This limited profile omits addressbook-query. Do not advertise incremental sync or issue sync tokens.
- Require a household-bound user and check `core/household#edit` through
  SDK authz on every operation, including discovery and reads. Guests must
  never see the book. Use the principal's transaction scope. Recheck access
  on every refresh. Existing membership changes own ACL epoch invalidation.
- Store one bounded UTF-8 vCard 3.0 per resource in `m_contacts.cards`.
  Preserve accepted bytes, including folded lines and unknown properties.
  Require a single UID, formatted name and structured name. Reject multiple
  cards per PUT. Import a selection as individual resources via the client.
  Never log payloads. Treat embedded links as data and never fetch them.
- Use forced household RLS and household-scoped uniqueness for both resource
  name and UID. Use strong ETags and atomic conditional mutations. A stale
  editor must fetch the latest copy before retrying. Protocol retries use
  HTTP conditions, independent of any Idempotency-Key header.
- Schema-only migration. Back up the database and export cards before
  rollback. Turn the module off and retain the schema for recovery, or
  restore the pre-migration backup to remove it. Standard .vcf downloads
  are readable offline. No separate file tree, CloudEvents emitted or
  consumed, SDK changes or module contract change.

## Risks / Trade-offs

Full refresh costs grow with the book. Bound requests and refuse oversized
results explicitly instead of silently omitting cards. Client support for
conditional writes and vCard versions varies. Record actual phone and client
versions in the acceptance run. Protocol tests alone cannot establish that
a phone imported the intended cards. Revocation prevents further reads but
cannot erase copies already downloaded.

## Finding and correcting a number

Reuse Book::open on both surfaces. Page by resource name with SDK cursors
and a small batch because each source can contain a 1 MiB photo. Project
only the formatted name, first telephone, resource name and revision. Use
the same mounted module in the desktop shell and Hub's authenticated in-app
view. Filter loaded names and numbers locally and discard them on refresh
failure.

Ship Contacts in the default build and image, so a household can use it without
building the server. The default generated API includes it. Like other modules
it is on until a household owner or admin turns it off.

Create only explicitly shared cards. A correction targets the first TEL,
preserves its parameters and other physical lines and requires the observed
revision. Reject ambiguous edits. Reauthorize before replaying a write.
