# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes
are estimates without generated files. Each group runs its focused checks and the
`verify` skill, and passes every applicable required CI check. A group that changes
the API runs `make api-client`.

## 1. Read a whole contact

About 480 lines. An assistant can answer "what is her address?". Unblocks group 2.

Requires: member-calendars group 1 ("Accept ordinary events from a phone")

- [x] 1.1 Start with `reads_every_field_of_phone_cards`, over synthetic samples in the shape of common phones, and `keeps_group_cards_out_of_the_list`. Add the helper crate `stube-vcard` on `stube-content-lines`, and move the parser there.
- [x] 1.2 Start with `card_details_parity`, `guest_gets_no_details` and `foreign_household_card_is_not_found`. Add `GET /cards/{name}` and `contacts_get_card`.
- [x] 1.3 Start with `lists_older_cards_before_they_have_a_summary`, `finds_a_second_number_and_an_email` and `list_does_not_read_photos`. Add the `summary` column, which the first list fills for older cards, `q`, larger pages and room for 10,000 contacts.

## 2. See the whole contact

About 380 lines. A person sees on web and in Hub everything a phone saved.

- [x] 2.1 Start with "shows every field of a contact", "finds a contact by email" and "clears details on denial", at 360 pixels and with an axe check. Add the contact page.
- [x] 2.2 Start with the Hub test "shows a whole contact inside Hub". Let a number and an address leave Hub for the app that calls or writes. Update `docs/household-contacts.md` and the `stube-ui` skill.

## 3. Show the photo

About 220 lines. People recognize a contact.

- [x] 3.1 Start with `photo_is_served_with_safe_headers`, `photo_address_is_never_fetched` and `guest_gets_no_photo`. Add the photo route with its documented parity exemption, and show it.

## 4. Create, change and delete on the server

About 500 lines. An assistant can correct any field. Unblocks group 5.

- [x] 4.1 Start with `change_keeps_every_other_line` and `removes_an_entry_with_its_label`. Edit the content lines in `stube-vcard`.
- [x] 4.2 Start with `update_card_parity`, `stale_change_keeps_newer_card`, `denied_change_and_replay` and `retried_delete_answers_once`. Add `PATCH`, `DELETE` and their tools, extend creation, and mark the phone-only route and tool deprecated.

## 5. Edit every field

About 480 lines. A person can keep whole contacts without a phone.

- [x] 5.1 Start with "adds and removes numbers, emails and addresses", "keeps a value it cannot read", "shows the newer contact after a conflict" and "retries the same save". Replace the two-field form.
- [x] 5.2 Start with "asks before deleting" and the Hub test "corrects an address inside Hub".

## 6. Choose a photo

About 280 lines. A person can add a face to a contact.

- [x] 6.1 Start with `photo_change_keeps_every_other_line` and `large_photo_is_refused`. Take a photo in `PATCH` and `contacts_update_card`.
- [x] 6.2 Start with "scales a chosen picture". Allow Contacts' file choice in Hub on Android.

## 7. Share the private collection code

About 330 lines. Unblocks the private address book of group 8. The people who use Calendar notice nothing.

Requires: member-calendars group 10 ("A private calendar for each member"); member-calendars group 11 ("Keep the private calendar safe when someone leaves")

- [x] 7.1 Start with `a_role_never_opens_a_private_collection` and `two_first_requests_make_one_collection` in the SDK's tests with a fake module. Move Calendar's `collections.rs` to `stube_sdk::collections`, raise the minor contract version and switch Calendar to it. Calendar's tests pass unchanged. Run `make semver`.
- [x] 7.2 Update the `stube-module` and `stube-core-extension` skills.

## 8. A private book for each member

About 480 lines. A member can keep a contact that nobody else can find, over REST and MCP.

- [x] 8.1 Start with `owner_and_admin_find_no_private_contact`, which tries every route, tool, CardDAV address, list, export and error text, `shared_uid_is_free_in_a_private_book`, `audit_is_unchanged_when_a_member_starts_using_contacts` and `existing_cards_stay_shared_with_their_etags`. Add the `books` table, `book_id`, `GET /books` and its tool, and take every query through the collection.
- [x] 8.2 Start with `create_needs_a_book`. Require `book` on creation, and send it from the form.
- [x] 8.3 Start with `private_write_leaves_no_event_or_activity_and_one_search_document`, `household_export_leaves_private_out_with_a_fixed_note` and `account_export_holds_only_my_private_book`.

## 9. Both books on the phone, and safe when someone leaves

About 420 lines. A private contact made on the phone stays private. Ships in the same release as group 8.

- [x] 9.1 Start with `phone_finds_both_books`, `same_address_shows_each_member_their_own` and `household_book_keeps_its_address`. Add `/dav/contacts/private/` and refuse other versions with `supported-address-data`.
- [x] 9.2 Start with `removed_member_and_owner_get_nothing`, `returning_member_finds_their_contacts`, `private_book_is_deleted_after_30_days` and `guest_keeps_their_private_book_only`. Register the SDK's handler and daily job.
- [x] 9.3 Update the setup steps, including the default account of a phone.

## 10. Choose and change the book of a contact

About 480 lines. A person decides who sees a contact, and can change their mind.

- [x] 10.1 Start with `move_card_parity`, `moved_card_has_no_old_name`, `move_into_a_foreign_book_is_not_found` and `retried_move_makes_one_contact`. Add the route and the tool with `always_confirm`, with `mcp_confirm` coverage.
- [x] 10.2 Start with "starts in Private and names the audience", "shows both books together or one" and "says who gains and who loses sight on a move".

## 11. Read a complete export file

About 490 lines. Unblocks the import screen; an assistant can already import small files.

- [x] 11.1 Start with `converts_other_versions_and_keeps_every_property`, line by line in `stube-vcard`, `fills_a_missing_name_and_says_so`, `card_without_uid_is_imported_once` and `bounds_cards_lines_and_time`.
- [x] 11.2 Start with `import_parity`, `dry_run_stores_nothing`, `import_is_all_or_nothing`, `foreign_book_is_refused_before_reading` and `standing_approval_cannot_import`. Add the route and the tool with `always_confirm`, with `mcp_confirm` coverage.

## 12. Move an address book in and out

About 480 lines. A person moves their contacts in without help and can leave with everything.

- [x] 12.1 Start with "shows counts and reasons before importing", "asks what to do with different contacts" and "retries the same import".
- [x] 12.2 Start with `one_file_round_trips_every_card` and `foreign_book_cannot_be_saved`. Add the export route with its `ParityExemption`, the `ObjectResolver` and Save on web, and `saves_an_address_book_file` in `object_saver_test.dart` for Hub.
- [x] 12.3 Write the guide for moving contacts in and out.

## 13. Show that a person can switch

About 120 lines of guide and results.

- [ ] 13.1 With synthetic data on two phones, web and Hub: import, correct a number, add a photo, keep one contact private, move one, remove a member, export and open the file in another program. Record versions and results in #1828.
- [ ] 13.2 Run `make check`, the `verify` skill and applicable CI.
