# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Entries describe themselves plainly

- [x] 1.1 Small entries have 32-bit central fields, no ZIP64 extra field, version needed 20, mode 0644 for files and 0755 plus the DOS directory bit for folders; prove with `tests/archive.rs::small_entries_have_plain_central_fields_and_unix_modes` (failed on the previous writer) and `::nothing_in_the_local_signatures_is_off`.
- [x] 1.2 A streamed entry says the same in the local header, the descriptor and the central entry; prove with `::a_streamed_entry_is_described_the_same_in_every_place`.

## 2. ZIP64 only where a field needs it

- [x] 2.1 Size: `::a_size_that_fits_32_bits_stays_32_bits` (4 GiB - 2), `::a_size_that_does_not_fit_32_bits_is_64_bits_where_it_is_needed` (4 GiB - 1), `::a_big_size_that_turns_out_small_is_written_as_it_is` and `::a_body_longer_than_its_small_size_stops_the_stream`.
- [x] 2.2 Offset: `::an_offset_that_fits_32_bits_stays_32_bits` and `::an_offset_that_does_not_fit_32_bits_is_64_bits_for_that_entry_only`.
- [x] 2.3 Count and directory: `::sixty_five_thousand_five_hundred_thirty_four_entries_need_no_zip64_end_record`, `::sixty_five_thousand_five_hundred_thirty_five_entries_need_a_zip64_end_record`, `::sixty_five_thousand_five_hundred_thirty_six_entries_are_counted_in_the_zip64_end_record` and, for the directory size and offset sentinels, `archive::tests::a_directory_that_fits_has_no_zip64_end_record`, `::a_directory_of_4_gib_is_the_only_field_that_says_so` and `::a_directory_that_starts_past_4_gib_says_so_in_the_offset_only`.
- [x] 2.4 Names: UTF-8 flag, empty and over-long names refused; prove with `::a_name_that_is_too_long_is_refused` and the existing unit tests.

## 3. Real unpackers

- [x] 3.1 An album-style archive (numbered names, an umlaut, a Live Photo pair, the skipped report) and a Files-style archive (nested folders, an empty folder, `Fähre (6).jpg`, an empty file) unpack with `unzip` and, on macOS, `ditto -x -k` with the same bytes and permissions; prove with `::an_album_archive_unpacks_with_the_tools_of_the_machine` and `::a_folder_archive_unpacks_with_the_tools_of_the_machine`, and `::the_archive_of_a_folder_is_read_by_a_library_that_checks_the_directory`.
- [x] 3.2 Past 4 GiB the archive is read by a parser, not extracted: the boundary tests of group 2 stream 4 GiB entries into a counting sink. Extraction of such an archive on macOS is not tested; `unzip -t` of one is a Linux or CI check.

## 4. Callers

- [x] 4.1 `stube-photos` and `stube-files` pass the length of the range they read to `write_body`; prove with the existing `download_stream::tests` of `stube-photos` and `tests/archive.rs` of `stube-files` (`archive_sizes_follow_the_blob_not_the_catalogue` replaces `archive_uses_zip64_for_large_entries`, which asserted the always-ZIP64 behaviour).
