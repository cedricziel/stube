# Tasks

## 1. Preserve a selected card

- [x] 1.1 Start with `selected_card_round_trip` and `reject_ambiguous_import`. Validate a bounded single card without losing fields or accepting an appended private card. Add the module crate and document its import boundary.

## 2. Isolate household storage

- [x] 2.1 Start with `household_card_isolation` and `guest_cannot_open_book`. Add the schema, migration and authorized transaction used by phone reads and writes.
- [x] 2.2 Start with `stale_phone_cannot_overwrite`. Protect creation, replacement and deletion against retries, missing or wildcard edit validators, UID changes, collisions and concurrent edits.

## 3. Transfer individual cards

- [x] 3.1 Start with `conditional_card_transfer` and `denied_card_transfer`. Serve GET, HEAD, PUT and DELETE through SDK protocol routes so a client can import and export a card.

## 4. Discover the shared book

- [x] 4.1 Start with `discover_household_book` and `guest_cannot_discover`. Add OPTIONS, PROPFIND, principal and home discovery and depth-one ETags. Use `capacity_preserves_export` to prevent creating a book too large to list.

## 5. Refresh a second phone

- [x] 5.1 Start with `second_member_multiget` and `revoked_member_multiget`. Return requested cards and missing statuses with bounded XML parsing and escaped output.
- [x] 5.2 Start with `default_build_ships_calendar_and_contacts`. Register the module and well-known claim in the default server build, and update module guidance.

## 6. Demonstrate the household outcome

- [x] 6.1 Start with `two_accounts_share_one_number`. Exercise authenticated import, edit, refresh, export and denied access through the gateway. Document setup and the synthetic two-phone drill, including a private sentinel and independent export inspection.
- [ ] 6.2 Record the two-phone result before closing #1610. Run focused checks, verify and applicable required CI on every PR.

## 7. Photos

- [x] 7.1 Accept cards of up to 1 MiB (migration 2 relaxes the size check) and bound multiget card data to 16 MiB; prove with `stube` `tests/contacts.rs::a_card_with_an_embedded_photo_is_kept` and `stube-contacts` `a_large_multiget_answers_what_fits_and_the_rest_on_asking_again`

## 8. Browse household contacts

- [x] 8.1 Start with `shared_directory_parity` for two members, denied refresh and a bounded REST and MCP projection of imported vCards.

## 9. Find a number on web

- [x] 9.1 Start with `finds shared numbers and clears on denial` in the mounted module. Declare navigation, search and refresh.

## 10. Maintain a number

- [x] 10.1 Start with `shared_number_parity` for creation, conditional correction, retries, export and denial via REST and MCP.

## 11. Save a shared contact

- [x] 11.1 Start with `creates and corrects a shared number` for in-place forms, conflicts and denied saves. Document cross-client verification.

## 12. Host Contacts inside Hub

- [x] 12.1 Start with `contacts_open_inside_hub` to verify the authenticated in-app view. Request Contacts scopes only on servers advertising the module.

## 13. A quieter contact page

- [x] 13.1 Keep Delete under the contact's actions; prove with the web test `asks before deleting`.
