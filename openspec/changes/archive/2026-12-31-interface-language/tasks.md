# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Where a
group says so, it is several. Each group runs its focused checks and the `verify` skill,
and passes every applicable required CI check. The word list in the
`stube-ui` skill settles the wording. Groups 1 and 2 come before new onboarding screens, so that nobody
writes those texts twice.

## 1. Join in German

A person with a German phone reads the invitation, the account form, the recovery codes
and **Continue as** in German.

- [x] 1.1 Start with `language_lookup_prefers_the_closest_match`, with `de-AT`, a list with weights, `fr`, a broken header and no header. Add the lookup and `Texts` for English and German to `stube-identity`.
- [x] 1.2 Start with `invitation_is_german_for_a_german_browser` and `invitation_stays_english_for_others`. Move the texts of the pages for joining and recovery codes and of **Continue as** into `Texts`, with `lang` and `Vary`. Include the texts that `webauthn.js` shows.
- [x] 1.3 Start with `sign_in_is_german_for_a_german_browser`. Do the same for signing in, recovery links and the general error pages. A second pull request.
- [x] 1.5 Start with `account_security_is_german_for_a_german_browser`. Do the same for **Account security**, setup and linking a sign-in, then for the pages that list what an app may do and for setting up a device. Two pull requests.
- [x] 1.4 Let `guide-pictures-live.test.ts` join once more with a German browser. Add the word list to the `stube-ui` skill.
- [x] 1.6 Start with `a_refusal_names_the_choice_in_the_persons_language`. The refusal that `/mcp` gives for a delete or overwrite names the choice as the person's consent page shows it.
- [x] 1.7 Show the MCP tool titles, and the clause that says when a tool always asks, in German on the consent page. Failing tests: `consent_words.rs`, `every_bundled_tool_has_german_words_for_the_consent_page`, and `a_module_names_its_tools_in_the_language_of_the_reader`.

## 2. Choose the language

Two pull requests: the account and its API, then the web. A person chooses "du", "Sie" or
English in Settings, and the desktop follows.

- [x] 2.1 Start with `language_parity`, `unknown_language_is_refused`, `stale_language_change_is_refused`, `retried_language_change_applies_once` and `a_service_account_sets_no_language`. Add the column, `GET` and `PATCH /me`, `/me/session` with `core_whoami`, `core_set_language` and the data export. Run `make api-client`.
- [x] 2.2 Start with `account_choice_beats_the_browser` for **Continue as**, which knows the account. Add the texts with "Sie".
- [x] 2.3 Start with "follows the browser without a choice", "uses the account's choice" and "keeps the page when a window refuses to close". Give the shell its language and pass it on as `session.locale`.
- [x] 2.4 Start with "offers four languages and saves the choice". Add **Settings → Language** with the shared `RadioGroup`, and the sentence that most of Stube is still in English.

## 3. Shell and Settings in German

Several pull requests: the texts of the shell in one catalogue, those of `@stube/ui` in
another, then both in German, then Settings, then Admin. German starts only when the whole
desktop has it. A person finds their way around the desktop in German.

- [x] 3.1 Start with a failing case for `no-literal-text` in `web/tools/lint`. Add the rule and turn it on for each package as its texts move into a catalogue. The desktop is the first.
- [x] 3.1a Start with "speaks the language its window provides". Give the texts of `@stube/ui` a catalogue in English and German, used by a window that provides it. The sharing panel follows in 8.1f, and the list and grid with the first app that shows them.
- [x] 3.2 Start with "opens the launcher in German". Translate the shell, provide the texts of `@stube/ui` in it, and load German on demand. "Shows the translated name of a module" belongs here: the desktop picks a German name once its own texts are German.
- [x] 3.3 Start with `translated_name_is_published`. Add the names to `NavEntry` and its TypeScript type, and German names to each module. The Dart type follows in 4.1, where the apps can use it. Update the `stube-module` skill.
- [x] 3.3a Start with `admin_sees_disabled_without_surface`. Publish the names of an app that is switched off too, so that Admin can list it in German.
- [x] 3.4a Give the general screens of Settings a catalogue in English, with `no-literal-text` turned on for them. Nothing a person sees changes.
- [x] 3.4b The same for app passwords, tokens and connecting a phone.
- [x] 3.4c The same for Security.
- [x] 3.4d Start with "shows a known and an unknown problem in German". Translate Settings. The desktop tells it the names of the apps.
- [x] 3.4e Give the household screens of Admin a catalogue of their own, in English, so that Admin stays in one language until all of it is translated.
- [x] 3.4f The same for sign-in providers, search, storage and backups.
- [x] 3.4 Start with "names an app that is off, and deletes its data by that name". Move the texts of the server folders too, then translate Admin.

## 4. Connect the apps in German

One pull request for each task. A person connects Hub or Photos, signs in and allows photo access in
German.

- [x] 4.1a Start with `follows the phone's language`. Add the catalogue and the locale to `stube_ui` and Hub, and translate Hub's pages before signing in: the welcome, finding the server, an invitation and signing in.
- [x] 4.1b Start with `follows the phone's language` in Photos. Translate the same pages there, the pages after signing out, and the sign-in a signed-in person renews.
- [x] 4.1c Start with `uses the account's choice after sign-in` and `starts offline in the chosen language`. The apps read the choice after signing in and at each start, keep it until signing out, and ask in it before signing out.
- [x] 4.1d Start with `the account menu is in German and switches from there`. Translate the account menu of Photos.
- [x] 4.1e Start with `the account page is in German and Home stays in English`. Translate the account page of Hub, with the backup report.
- [x] 4.1f Start with `home_and_the_navigation_are_in_german`. Add the names of `NavEntry` to its Dart type and show them, together with the other names in the navigation of Hub and with Home, which is on screen with them.
- [x] 4.2a Start with `offers four languages and saves the choice` in both apps. Add **Language** to the account page of Hub and, as a group of its own between Account and About, to the Settings page of Photos.
- [x] 4.2b Start with `files_tab_opens_in_the_chosen_language`. Pass the choice to the web pages in Hub as `session.locale`.
- [x] 4.3a Start with `info_plist_reasons_are_all_in_german_too`. Give the reasons that Hub and Photos bring for the permissions on iPhone in German. Android words its questions itself.
- [x] 4.3b Start with `phone_reports_are_in_german`. Translate "Phone backups", and word the notice of an overdue backup in the language of the page it is on: German on the Backup screen, English on the library until 5.1.
- [x] 4.3c Start with `the_first_setup_opens_in_german` and `the_form_is_in_german`. Translate the first setup of the backup, from the question for access to the start, with a saved setup and an earlier backup that is continued.
- [x] 4.3d Start with `the_card_follows_the_language` and `NoticeWordsTest`. Translate Android's notifications, with the names of their channels, and the running backup that iPhone shows on the lock screen. The app tells the phone the language chosen for the account, and Android keeps it for the runs without the app. In Hub, confirm a change of household in German with `the_switch_is_confirmed_in_german`.

## 5. The rest of the apps in German

Several pull requests, one for each area. Start each with a widget test that opens the
screen in German.

- [x] 5.1a Start with `the_shared_photos_page_is_in_german` and `the_removal_is_asked_and_answered_in_german`. Translate "Shared photos" in Photos, with its files and questions, and the removal of unfinished imports.
- [x] 5.1b Start with `the_sheet_for_several_photos_is_in_german`. Translate the sheet that shares several photos, in Photos and Hub.
- [x] 5.1c Start with `the_viewer_is_in_german`. Translate the photo viewer with its details, the video page, and the panel that saves or sends a copy. Beside the library's grid the viewer keeps the language of the grid, and "Add to album" stays in English until 5.1d.
- [x] 5.1d Start with `the_library_is_in_german`, `an_empty_library_is_in_german` and `the_library_is_in_german_inside_hub`. Translate the Library in Photos and Hub: its list, filters, months, selection and why it shows no photos. The album picker and saving a ZIP stay in English until 5.1e and 5.1f.
- [x] 5.1e Start with `the_bar_around_the_library_is_in_german` and `saving_a_zip_is_in_german`. Translate the bar around the Library in Photos, the state of the backup in it, the notices about the account, and saving photos as a ZIP. Saving a file is "speichern"; "sichern" stays for the backup of the phone. The albums inside the bar stay in English until 5.1f.
- [x] 5.1f Start with `the_albums_are_in_german` and `adding_to_an_album_is_in_german`. Translate the list of albums in Photos and Hub: its order and search, making, changing and deleting an album, the albums of people who left, and adding photos to an album from the Library, the viewer or an album.
- [x] 5.1h Start with `an_album_is_in_german`, `leaving_an_album_is_in_german` and `the_suggestion_of_an_album_is_in_german`. Translate the page of one album in Photos and Hub, with choosing and removing photos, its cover, leaving it, and the suggestion of the assistant. The photo grid, the bars of a selection and the "More" menu of a bar follow the language of the screen. Sharing the album stays in English until 5.1i, and an album opened from the search until 5.1g.
- [x] 5.1i Start with `sharing_an_album_is_in_german` and `a_change_that_did_not_go_through_is_in_german`. Translate sharing an album: who sees it and what they may do, giving, changing and ending access, and what the backup adds to it.
- [x] 5.1g Start with `the_search_is_in_german`, `an_album_opened_from_the_search_is_in_german` and `the_search_is_in_german_inside_hub`. Translate the search for photos in Photos and Hub, with the albums among its results, an album opened from them, and why there is nothing to show.
- [x] 5.2a Start with `the_list_of_apps_is_in_german` and `a_page_that_cannot_open_says_so_in_german`. Translate the list of apps in Hub and the pages that show an app loading, failing or opening in the browser.
- [x] 5.2b Start with `the_list_is_in_german` and `the_search_is_in_german`. Translate Hub's notifications, search and the page when the apps cannot be read, and the shared view of a problem. What a notification says comes from the server and stays in English.
- [x] 5.2c Start with `the_page_for_a_link_is_in_german`. Translate opening a link in Hub, also when it comes from a notification or another app.
- [x] 5.2d Start with `the_members_page_is_in_german`. Translate the members of a household and the invitations in Hub.
- [x] 5.2e Start with `the_tasks_are_in_german`. Translate the tasks in Hub.
- [x] 5.2f Start with `connecting_a_phone_is_in_german`, `the_setup_is_in_german` and `the_sign_ins_are_in_german`. Translate connecting a phone, setting up this device and the list of sign-ins in Hub, with the words of the web settings.
- [x] 5.2g Start with `sending_as_a_guest_is_in_german`, `the_checked_copy_is_in_german` and `the_review_is_in_german`. Translate the guest page, the checked copy of a folder and files shared into Hub.
- [x] 5.2h `only_the_own_space_of_the_caller_is_marked`, `a_shared_space_named_home_is_not_the_own_space`, `names_the_own_space_in_the_language_of_the_person`, `the_trash_names_the_own_space_in_german` and `recent_files_name_the_own_space_in_german`: the server says when a path starts in the own space of the person asking, and Home, the search and the trash on the web, and Home in Hub, call that space "Eigene Dateien".
- [x] 5.3a Keep every text of the offline folder in Hub on the Mac, of sending an edit from it and of stopping it from another device, in one catalogue. The existing tests show that no word changed.
- [x] 5.3b `the_offline_folder_is_in_german`, `sending_an_edit_is_in_german`, `stopping_from_another_device_is_in_german`, `the_german_offline_folder_fits_large_text` and `a_message_follows_a_new_language`: the offline folder in Hub on the Mac speaks the language of the person.
- [x] 5.3c `the_checked_copy_is_in_german`, `the_note_beside_an_unreadable_edit_is_in_german` and `every_other_text_of_the_bar_and_the_zip_is_in_german`: what the save windows of the Mac say for Hub, and the note beside a change that Hub could not read, are in the language of the person.

## 6. Files in German

- [x] 6.1a "a note and its versions speak the language of their window", "a refused save is told in the language of the window": each window of Files and Notes hands its texts to what is inside it. The page of a note and its versions have German texts; no window uses them yet.
- [x] 6.1b "the editor speaks the language of its window", "an upload fails in the language of the window that added it": writing in a note, the pictures on their way into it, uploads, and the dialogs for a name and for a folder have German texts.
- [x] 6.1c "opens notes in german", "notes speak with sie", "files stays in english beside german notes": the window of Notes has German texts and speaks the language of the person. Files, the other window of the bundle, stays in English until its own texts are translated.
- [x] 6.1d "lists files in german", "names the places in german", "says in german that nothing was found": the lists, the places, the search and the actions on a file have German texts.
- [x] 6.1e "opens a folder of the files window in german", "says in german where items went": the toolbar, the menus, the dialogs and the messages of the window of Files have German texts.
- [x] 6.1f "moves items in german", "shows the details of an item in german", "says in german who else sees an item": moving, the details with their link and activity, downloading a folder, and who else sees an item have German texts.
- [x] 6.1g "restores from the trash in german", "tells in german what was not restored", "saves shared files in german", "opens a shared link in german": restoring from the trash, saving what another app shared, and the window of a shared link have German texts.
- [x] 6.1h "opens a file in german", "shows a document and a table in german", "speaks german in a german window", "a table keeps its name and its buttons on a small phone in german": the page of a file, a PDF, an office document and a table have German texts.
- [x] 6.1i "writes a new note in german", "locks and unlocks a copy on this device in german": the dialog that edits one note in Files, and the locked copy it keeps on the device, have German texts.
- [x] 6.1j "adds a letter in german", "notes sender, date and amount in german": adding a letter from photos or as a PDF, and its sender, date and amount in the details, have German texts.
- [x] 6.1k "lists paperwork in german", "adds details one letter after the other in german", "turns reading scans off in german": the list of paperwork, its download, adding details one letter after the other, and the switch for reading scans have German texts.
- [x] 6.1l "asks for files in german", "finds and imports a private bill in german": links with which other people send files, and private bills with their key and the import of a scan, have German texts.
- [x] 6.1m "manages the folders of the server in german", "says in german what to do about a folder": folders on the server's disks, attaching and detaching them, and the banner above their files have German texts.
- [x] 6.1n "tells_in_german_which_macs_sync_a_folder", "exports_a_folder_in_german": the sync of a folder with a computer, and copying a folder to a chosen place, have German texts.
- [x] 6.1o "previews_and_copies_a_folder_in_german", "keeps the words of saved progress": the preview of a folder of another service, and its copy, have German texts.
- [x] 6.1 Start with `opens_files_in_german`, `a_file_without_an_answer_is_told_in_german` and `a_note_without_an_answer_is_told_in_german`. Files on the web shows German. What Files and Notes say without an answer from the server is in the language of the window. Hub calls a person's own files "Eigene Dateien", as Files does. Settings no longer says that the apps are in English.

## 7. Photos and Music on the web in German

Photos comes in parts, and no window shows German until 7.1g, so that none mixes two languages.

- [x] 7.1a Start with `names_the_places_in_the_sidebar_as_the_phone_does`. The catalogue of Photos, its sidebar, tabs and empty views.
- [x] 7.1b Start with `opens_the_timeline_in_german`. The timeline, selection and downloads.
- [x] 7.1c Start with `opens_a_photo_in_german`. The viewer and the details of a photo.
- [x] 7.1d Start with `names_the_lists_and_what_each_album_holds`. The list of albums, its new album dialog and albums left behind.
- [x] 7.1d2 Start with `says_what_the_album_holds`. The page of one album and its edit, share and leave dialogs.
- [x] 7.1d3 Start with `names_the_grid_and_how_to_select`. The photos of an album: selecting, menus, removing and the cover. Adding to an album is 7.1d4.
- [x] 7.1d4 Start with `names_the_dialog_for_adding_photos`. Adding to an album, who will see the photos, and the album an assistant suggests.
- [x] 7.1e Start with `lists_the_shared_links_and_ends_one`. The link window and Shared links.
- [x] 7.1f Start with `says_how_the_phones_are_and_what_each_one_reported`. Phone backups: the line and its list.
- [x] 7.1f2 Start with `asks_for_the_export_and_says_what_it_will_do`. The dialog that imports an exported library.
- [x] 7.1f2b Start with `says_every_note_in_german`. What the import finds about single files, its stops and its receipt.
- [x] 7.1f2c Start with `says_every_upload_note_in_german`. Adding photos by upload.
- [x] 7.1f3 Start with `says_how_far_the_mounted_folders_are_read`. Mounted folders.
- [x] 7.1g Start with "opens the timeline in German". Switch German on in Photos.
- [x] 7.1h Start with `the_albums_title_line_is_one_row_at_390px`. Narrow windows with the longer German words: tidy header rows, the viewer's album actions behind More, the import dialog's buttons.
- [x] 7.2a Keep every text of Music in one catalogue, with `no-literal-text` turned on. The existing tests show that no word changed. It comes before 7.2, because a window never mixes two languages.
- [x] 7.2 Start with "plays an album in German". Translate Music.
- [x] 7.3 Start with `opens_in_english_after_ten_seconds_and_stays_english`. A translated window on the web whose German fails or takes more than ten seconds opens in English.

## 8. Calendar, Contacts, Tasks and Tables in German

- [x] 8.1a Keep the texts of the Calendar page, its day, week and month views, its list of calendars and its menus in one catalogue. The existing tests show that no word changed. German comes with 8.1c, because a window never mixes two languages.
- [x] 8.1b The same for the questions and dialogs about an event or a calendar: deleting, moving, sharing, naming, leaving, taking over and restoring.
- [x] 8.1e The same for the event form, the details of an event and importing a file, with `no-literal-text` turned on for Calendar. It comes before 8.1c.
- [x] 8.1f Start with `share-panel-german.test.ts`. Show the sharing panel in German in a window that provides German, with view links, albums, lists and files. It comes before Calendar, which opens it. An app whose window is English keeps it in English.
- [x] 8.1c Start with "opens the month in German". Show Calendar in German, on the web and in Hub, with the names of the household's and the own calendar. The helpers of a German window move from Settings to `@stube/ui`. A refusal that only Calendar gives is quoted in the server's English.

- [x] 8.1g Keep every text of Contacts in one catalogue, with `no-literal-text` turned on. The existing tests show that no word changed. It comes before 8.1d, because a window never mixes two languages.
- [x] 8.1d Start with "opens a person in German". Show Contacts in German, on the web and in Hub, with the names of the household's and the own address book. A refusal that only Contacts gives is quoted in the server's English.

- [x] 8.2 Start with "names birthdays in German": the entry is called "Geburtstage", and a birthday says "Geburtstag" and the age in German, on web and in Hub. The calendar page keeps these phrases in one file and chooses them by the field `birthdays` (`calendar-birthdays`, design decision 8).

- [x] 8.3a Keep every text of Tables in one catalogue, with `no-literal-text` turned on. The existing tests show that no word changed. It comes before 8.3, because a window never mixes two languages.
- [x] 8.3 Start with "opens a table in German". Show Tables in German on the web.
- [x] 8.3b Start with "shows numbers and dates the German way and keeps every digit". Tables in German shows and reads numbers with a decimal comma and shows dates as "02.11.2026". A number with a point for thousands is refused at the field. What is stored and exported stays the same.
- [x] 8.3c Start with `hub_tables_speak_with_sie` and `every_sentence_with_du_has_one_with_sie`. Tables in Hub, which has pages of its own, speaks with "Sie" too and uses the words of Tables on the web.
- [x] 8.3d Start with `hub_values_are_german`, `hub_yes_no_filter_is_a_choice` and `hub_a_typed_number_keeps_its_value_in_a_new_language`. Tables in Hub shows and reads numbers and dates in German as Tables on the web does, and a date is typed as "20.12.2026" too. The filter of a yes-or-no column offers "Ja" and "Nein" instead of asking for "true" or "false".
- [x] 8.3e Start with `hub_the_bar_holds_what_is_done_with_a_table` and `hub_a_name_keeps_its_quotes_with_large_text`. An open table in Hub has the bar of the other pages, with what is done with the whole table behind "Weitere Aktionen", and one row of chips that name the column they filter or sort by. With large text the name of a table in a dialog's title stays together with its quotes. `hub_numbers_get_a_keyboard_with_signs`: on an iPhone minus, comma and point can be typed for a number in any region, in a row and in the filter.
- [x] 8.3f Start with `german_knows_every_core_problem`, `hub_a_wrong_value_is_told_at_its_field`, `hub_a_name_is_refused_at_its_field` and `hub_a_list_that_did_not_load_is_not_empty`. Hub says every refusal that all parts of the server share in German, without the server's words. Tables in Hub tells at the field which value or name is wrong, and a list that did not load is not called empty.
- [x] 8.3g Start with `problem_view_counts_down_in_german` and `hub_notices_follow_language`. Hub, Photos and their shared parts use the same German words for trying again, loading again, signing in again and removing a filter.
- [x] 8.3h Start with `a_dialog_speaks_german_to_a_screen_reader` and `a_backup_status_that_did_not_load_says_so_german`. Dialogs, sheets and menus tell a screen reader what they are in the language of their screen. Hub says what failed when the backup status does not load, in both languages. Its questions about signing out, its phone page and its household names read like German.

- [x] 8.4a Keep every text of Tasks in one catalogue, with `no-literal-text` turned on. The existing tests show that no word changed. It comes before 8.4, because a window never mixes two languages.
- [x] 8.4 Start with "opens a task list in German". Show Tasks in German on the web.

## 9. Guides in German

- [x] 9.1 Publish German versions of the guides for joining, permissions and the first backup, with pictures from the same tests in German.
- [x] 9.2 Run the proof from the proposal with `verify` and record it here.

  Run on 2026-12-31 against a server built from `main` (5576d4824). `verify` passed, without its two checks of the photo model worker. `interface-language-live.test.ts`: a person with a German browser joins, finds Stube and Settings in German with "du", chooses **Deutsch (Sie)**, reads the same screens with "Sie", then chooses English and reads them in English. `interface_language_live_test.dart`: Hub on a German phone does the same on its account page. Hub ran as a Flutter test on Linux, not on a phone, and signed in as the household's owner, not as the person who joined. Photos was not part of the proof; its widget tests cover its language choice. The joining guides now show how to choose the language.

## 10. Notices in German

- [x] 10.1 Start with `notices_and_switches_are_read_in_the_readers_language`. Translate the titles and categories of notifications when they are read.
- [x] 10.2 Start with `the_notices_are_asked_for_in_the_language_of_the_phone`. Hub sends the language it is shown in, and loads the list again when it changes.

## 11. Search results in German

- [x] 11.1 Start with `the_parts_of_a_line_say_what_the_english_line_says` and `the_parts_of_a_line_reach_only_people_with_access`. Calendar and Contacts send the parts of a result's line beside the English one.
- [x] 11.2 Start with `the_line_of_a_result_is_in_german`. Show the line of an event and of a contact in Hub's search in the reader's language, and the English line from an older server.
- [x] 11.3 Do the same in the search on the web.
