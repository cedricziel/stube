# Tasks

One group is one pull request, or a short stack where it says so, each at most about 500
changed lines with its tests. Generated files do not count. Each task starts with the failing
tests it names. All data is synthetic. Every group runs its focused checks and the `verify`
skill, and passes every applicable required CI check. A group that changes the API runs
`make api-client`. A group that changes the SDK updates the `stube-module` and
`stube-core-extension` skills and `tags.wit`.

Groups 1 to 4 and 6 ship in one release, so that no tag exists that nobody can see, lose or
take along. Nobody is offered an update between them.

## 1. Make a tag

Scope `core`. About 490 lines. A person or an assistant makes, lists, changes and deletes tags.

- [x] 1.1 Start with `a_private_tag_is_unknown_to_owner_admin_and_member`, `another_household_finds_no_tag` and `a_name_that_someone_has_privately_is_free`. Add the crate `stube-tags`, the migration and the service with its one access check.
- [x] 1.2 Start with `tags_rest_mcp_parity`, `retried_creation_makes_one_tag`, `a_guest_makes_private_tags_only`, `misleading_names_are_refused`, `tag_201_is_refused`, `only_maker_and_managers_change_a_household_tag` and `a_standing_approval_cannot_delete_a_tag`. Add the four routes and tools.
- [x] 1.3 Start with `private_tags_leave_no_trace`, which reads the audit log, feed, events, search index and server log. Later groups extend it.

## 2. Put tags on things and list them

Scope `core`. Two stacked pull requests: put on and read, then the list. Requires: object-tags group 1 ("Make a tag"). An assistant tags files and folders and finds them again.

- [x] 2.1 Start with `a_type_that_only_search_knows_is_checked_first` and `a_contact_has_tags_for_who_sees_its_book`. Add the function that shows what the caller can open: the resolver first, then the search summaries after an access check. The rendering of search hits stays as it is (design D3).
- [x] 2.2 Start with `view_is_enough_to_tag`, `an_object_out_of_reach_answers_like_an_unknown_one`, `a_missing_module_scope_hides_its_objects`, `a_guest_puts_no_household_tag`, `two_people_do_not_see_each_others_tags`, `a_retry_changes_nothing`, `the_limit_counts_only_my_own_items` and `assignments_rest_mcp_parity`. Add `GET` and `POST /tag-assignments` and their tools.
- [ ] 2.3 Start with `a_household_tag_tells_nothing_of_a_private_file`, `an_ended_share_ends_the_item`, `pages_and_cursors_are_the_same_with_and_without_hidden_items`, `a_foreign_cursor_is_refused` and `tagged_rest_mcp_parity`. Add `GET /tags/{id}/objects` and its tool. Record the time for a tag with 20,000 hidden items.

## 3. The same tags on a file and its photo, and after a move

Scope `sdk`. Two stacked pull requests: what is made from a file, then moves and deletions. Requires: object-tags group 2 ("Put tags on things and list them"). Tags do not get lost or split before anyone uses them on photos and contacts.

- [ ] 3.1 Start with `a_photo_and_its_file_have_the_same_tags`, `a_photo_seen_through_an_album_names_no_file`, `a_photo_is_listed_once` and `a_track_and_its_file_have_the_same_tags`. Add `TagSubject`, for Photos and Music.
- [ ] 3.2 Start with `a_trashed_file_comes_back_with_its_tags` and `a_file_deleted_for_good_leaves_no_row`. Add the subscriber for deletions.
- [ ] 3.3 Start with `a_moved_contact_keeps_its_tags`, the same for an event and a task, `a_restored_contact_has_its_tags`, `nothing_is_left_after_30_days` and `a_module_moves_only_its_own_types`. Add `Capability::Tags` and the calls in Contacts, Calendar and Tasks. Contacts that come back depend on task 2.4 of `dav-writes-without-condition`.

## 4. Leave, delete and export

Scope `core`. About 450 lines. Requires: object-tags group 3 ("The same tags on a file and its photo, and after a move"). A person takes their tags along, and nothing stays that should go.

- [ ] 4.1 Start with `tags_are_there_after_a_return`, `private_tags_go_after_30_days`, `household_tags_outlive_their_maker` and `a_deleted_account_leaves_no_private_tag`. Add the subscriber and the daily job.
- [ ] 4.2 Start with `a_modules_data_goes_with_its_tags` and `a_deleted_household_leaves_no_tags`.
- [ ] 4.3 Start with `account_export_names_tags_and_items` and `household_export_holds_no_private_tag`. Add `core/tags.json` and describe it in the export guide.

## 5. Every object of a module built outside Stube

Scope `core`. About 300 lines. Requires: object-tags group 2 ("Put tags on things and list them"). A person tags an item of the inventory example through an assistant and finds it beside their files.

- [ ] 5.1 Start with `an_inventory_item_is_tagged_and_listed`, `an_item_of_a_foreign_collection_is_not_found` and `a_record_without_text_is_named_by_its_collection`. Add the host's resolver for records and collections, run with `make example-module`.

## 6. Tags in Files on the web

Scope `ui`, then `files`. Three stacked pull requests: the shared parts, Files, and the page. Requires: object-tags group 4 ("Leave, delete and export"). A member tags files, folders and notes and opens everything with a tag.

- [ ] 6.1 Start with `tag-picker.test.ts`: "ticks a tag that only some items have as partly chosen", "makes a tag from the typed name", "private is chosen at first and household says who sees it", "a guest is not offered household tags", "focus returns to the item" and an axe check. Add `TagMark` and `TagPicker` to `@stube/ui`, both inventories and the contrast pairs.
- [ ] 6.2 Start with Files' `tags.browser.test.ts`: "tags one item and a selection from the menu and by keyboard", "shows tags in the list and in the details", "a person who may only look can tag" and "a failed change puts the old tags back and says so". Notes get them through the same menu.
- [ ] 6.3 Start with `web/system` "lists items by app and opens one", "renames, recolours and deletes" and "offers no change that the server refuses". Add the page **Tags** and the link in Files.
- [ ] 6.4 Write the guide for tags with pictures from synthetic data. It says who sees which tag, and that tags of Finder and the Files app stay on the device. Show the outcome with two synthetic members in #3727.

## 7. Tags in Hub

Scope `app-files`. About 450 lines. Requires: object-tags group 6 ("Tags in Files on the web"). A member finds and manages the same tags on iPhone, iPad and Mac.

- [ ] 7.1 Start with `tags_page_test.dart`: `lists_items_by_app_and_opens_one`, `item_denied_on_open_is_dropped`, `renames_recolours_and_deletes`, `another_household_clears_the_page` and `large_text_keeps_names_readable`. Add the page to Hub, in English and German.
- [ ] 7.2 Prove that the picker of the hosted Files page works at phone width with touch, in the compact host test. Update the Hub guide.

## 8. Photos and contacts

Scope `photos`, then `server`. Two pull requests. Requires: object-tags group 6 ("Tags in Files on the web"). One tag joins a file, a photo and a contact.

- [ ] 8.1 Start with Photos' `tags.browser.test.ts`: "tags selected photos", "shows the tags of the open photo", "tags a photo from someone else's album" and "opens the photos of a tag". The Photos app is listed in #3727 until it has the picker.
- [ ] 8.2 Start with Contacts' `tags.test.ts`: "tags a person from the menu", "shows tags on the person" and "keeps them after a move". Show the proof of the proposal with a file, a photo and a contact on the web, in Hub and through MCP.

## 9. Search by tag

Scope `core`, then `ui`. Two stacked pull requests. Requires: object-tags group 6 ("Tags in Files on the web"). A member narrows a search to a tag and opens a tag by typing its name.

- [ ] 9.1 Start with `a_tag_only_makes_an_answer_smaller`, `two_tags_mean_both`, `a_foreign_tag_answers_like_an_unknown_one`, `a_photo_is_found_by_the_tag_of_its_file`, `every_statement_on_documents_takes_the_filter` and `search_by_tag_rest_mcp_parity`.
- [ ] 9.2 Start with `launcher.test.ts` "offers my tag by its name and opens it" and `household_search_page_test.dart` `filters_by_a_tag`.

## 10. Notes with the word in their text

Scope `files`. About 350 lines. Requires: object-tags group 6 ("Tags in Files on the web"). The tag "recipe" also lists the notes that say `#recipe`.

- [ ] 10.1 Start with `a_note_with_the_word_is_listed_after_the_tagged`, `a_note_with_both_is_listed_once`, `a_foreign_note_with_the_word_is_left_out`, `a_word_makes_no_tag` and `words_rest_mcp_parity`. Add `TagWords`, and amend `notes-app`.
- [ ] 10.2 Start with "says that the word is in the text and offers no removal" on the web and in Hub. Extend the guides for notes and tags.

## 11. Events, tasks, music and tables

Scope `server`, then `music`. One pull request for each app. Requires: object-tags group 8 ("Photos and contacts"). The picker is in the menu of every item that has one.

- [ ] 11.1 Calendar: start with "tags a repeating event as a whole" and "keeps tags after a move".
- [ ] 11.2 Tasks, on the web and in Hub: start with "tags a task from the menu", and for a recurring chore "the next one has the tags".
- [ ] 11.3 Music: start with "tags a track, an album and an artist".
- [ ] 11.4 Tables: start with "tags a table".
- [ ] 11.5 Run the focused checks and the `verify` skill, and record in #3727 what each surface can do and what is missing. Open an issue for the test of tags in Finder and the Files app on real devices.
