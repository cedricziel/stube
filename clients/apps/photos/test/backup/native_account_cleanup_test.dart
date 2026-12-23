// The system's background uploads follow the account list: a sign-out ends the account's
// sessions, and the start purges what no listed account owns, but only from a list that was really
// read.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/native_account_cleanup.dart';
import 'package:stube_core/stube_core.dart';

import 'support/fake_native_uploads.dart';

AccountRecord _record(
  String id, {
  String server = 'https://home.example.org',
}) => AccountRecord(server: Uri.parse(server), accountId: id);

void main() {
  late Directory dir;
  late FakeNativeUploads uploads;
  late NativeAccountCleanup cleanup;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('cleanup');
    uploads = FakeNativeUploads(dir);
    cleanup = NativeAccountCleanup(uploads);
  });
  tearDown(() => dir.deleteSync(recursive: true));

  test('a_sign_out_purges_the_account_by_its_key', () async {
    await cleanup.signedOut(_record('ada'));

    expect(uploads.purged, ['https://home.example.org|ada']);
  });

  test('a_channel_that_fails_never_stops_a_sign_out', () async {
    uploads.failing['purge'] = StateError('no channel');

    await cleanup.signedOut(_record('ada'));

    expect(uploads.purged, isEmpty);
  });

  test(
    'a_list_that_was_read_names_who_is_kept_including_who_is_only_unavailable',
    () {
      final kept = NativeAccountCleanup.keptBy(
        RestoreResult(
          unavailable: [
            UnavailableAccount(
              _record('locked'),
              UnavailableReason.serverNotConfigured,
            ),
          ],
        ),
      );

      expect(kept, {'https://home.example.org|locked'});
    },
  );

  test('an_empty_list_that_was_read_as_empty_keeps_no_one', () {
    expect(NativeAccountCleanup.keptBy(const RestoreResult()), isEmpty);
  });

  for (final storage in [RestoreStorage.busy, RestoreStorage.unreadable]) {
    test('a_list_that_could_not_be_read_(${storage.name})_is_no_list', () {
      expect(
        NativeAccountCleanup.keptBy(RestoreResult(storage: storage)),
        isNull,
      );
    });
  }

  test('a_list_with_an_entry_that_could_not_be_understood_is_no_list', () {
    expect(
      NativeAccountCleanup.keptBy(const RestoreResult(unreadableEntries: 1)),
      isNull,
    );
  });

  test('retain_with_no_list_purges_nothing', () async {
    await cleanup.retain(null);

    expect(uploads.retained, isEmpty);
  });

  test(
    'retain_with_an_empty_list_that_was_read_purges_every_account',
    () async {
      await cleanup.retain(const {});

      expect(uploads.retained, [<String>[]]);
    },
  );

  test('retain_hands_over_the_kept_accounts', () async {
    await cleanup.retain({'a|1', 'b|2'});

    expect(uploads.retained.single, unorderedEquals(['a|1', 'b|2']));
  });

  test('a_channel_that_fails_never_stops_the_start', () async {
    uploads.failing['retain'] = StateError('no channel');

    await cleanup.retain({'a|1'});

    expect(uploads.retained, isEmpty);
  });
}
