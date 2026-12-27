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

The Contacts module ships in the default server build and image. It uses SDK
protocol routes, gateway app passwords, household authorization and PostgreSQL. Follow RFC 6352, RFC 6764, RFC 4918,
RFC 2426 and RFC 9110. The protocol sync exemption covers native discovery,
synchronization and vCard transfer. This change has no private books;
[`member-address-books`](../member-address-books/proposal.md) adds one for each member.

For #1828, members without a configured phone client need to find and correct
a shared number. Add GET /api/contacts/v1/cards and contacts_list_cards, then
a Contacts module window on web and in Hub. Follow with POST /cards and PUT
/cards/phone and matching contacts_create_card and contacts_update_phone
tools. Verify a second member sees the correction and loses access as a guest.
