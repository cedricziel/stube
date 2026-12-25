# Proposal

## Why

When the plumber changes numbers, everyone has to correct a separate copy.
For [#1610](https://github.com/cedricziel/stube/issues/1610), two members should
be able to import selected contacts into one Household book, edit a number on
phone A, sync phone B and export the corrected card there. A personal contact
on A must remain absent from both the shared book and B's export.

## What Changes

Add one CardDAV address book per household. Members keep using their phones'
existing personal accounts alongside it. They explicitly choose Household as
the destination for a shared card. Never scan, merge or upload other accounts.

## Capabilities

### New Capabilities

- `contacts` serves selected vCards to household members through CardDAV.

### Modified Capabilities

None.

## Impact

A feature-gated Contacts module uses SDK protocol routes, gateway app passwords,
household authorization and PostgreSQL. Follow RFC 6352, RFC 6764, RFC 4918,
RFC 2426 and RFC 9110. This slice adds no REST operations or MCP tools.
The protocol sync exemption covers native client discovery, synchronization
and vCard transfer. No general contact management API, private cloud book,
calendar integration, vendor compatibility layer or new client UI.
