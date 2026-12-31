// What people read about backup names their device and what the item is.

import 'dart:ui';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/device_name.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/device_word.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_controller.dart';
import 'package:photos/photos_pending_continue.dart';
import 'package:photos/texts/backup_setup_words.dart';
import 'package:photos/texts/backup_words.dart';

import 'support/setup_words.dart';

void main() {
  testWidgets('the_device_is_named_by_its_kind_and_size', (tester) async {
    debugTablet = null;
    addTearDown(() => debugTablet = false);
    addTearDown(tester.view.display.reset);
    tester.view.display.devicePixelRatio = 1;

    tester.view.display.size = const Size(390, 844);
    expect(deviceWord(TargetPlatform.iOS), 'iPhone');
    expect(deviceWord(TargetPlatform.android), 'phone');
    tester.view.display.size = const Size(1024, 600);
    expect(deviceWord(TargetPlatform.iOS), 'iPad');
    expect(deviceWord(TargetPlatform.android), 'tablet');
  });

  test('an_android_phone_is_not_sent_to_apples_photos_app', () {
    expect(
      photosBackupFailureReason(
        'read-failed',
        resource: 'video',
        platform: TargetPlatform.android,
      ),
      'Your phone couldn’t read this video. Check that it opens on your phone, '
      'then retry.',
    );
  });

  test('a_row_left_for_the_next_run_speaks_of_itself_alone', () {
    const hold = PhotosBackupHold.systemFull;
    expect(hold.itemLabel, 'Goes with the next backup');
    expect(hold.message, 'More items go with the next backup');
  });

  test('a_failed_item_says_what_happened_to_its_kind', () {
    String reason(String? code, String resource) => photosBackupFailureReason(
      code,
      resource: resource,
      platform: TargetPlatform.iOS,
    );
    expect(
      reason('read-failed', 'video'),
      'Your iPhone couldn’t read this video. Open it once in Photos, then retry.',
    );
    expect(
      reason('source-changed', 'paired_video'),
      'This Live Photo changed while it was being sent.',
    );
    expect(
      reason('digest-mismatch', 'photo'),
      'This photo arrived damaged, so Stube did not keep it.',
    );
    expect(
      reason('claim-lost', 'alternate'),
      'Stube couldn’t finish saving this photo.',
    );
    expect(reason(null, 'video'), 'This video couldn’t be backed up.');
  });

  test('no_hold_says_server_or_this_phone_on_an_iPad', () {
    debugTablet = true;
    addTearDown(() => debugTablet = false);
    for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
      for (final hold in PhotosBackupHold.values) {
        for (final automatic in [false, true]) {
          final words = [
            hold.messageOn(platform, automatic: automatic),
            hold.itemLabelOn(platform, automatic: automatic),
          ].join(' ');
          // The approved refused sign-in words name the server: whoever runs it has to look.
          final barred = hold == PhotosBackupHold.signInRefused
              ? '[Pp]hone(?![a-z])'
              : 'server|[Pp]hone(?![a-z])';
          expect(words, isNot(matches(RegExp(barred))));
          expect(words, isNot(contains('{')), reason: hold.code);
        }
      }
    }
    expect(
      PhotosBackupHold.batterySaver.messageOn(TargetPlatform.iOS),
      'Paused: Low Power Mode is on',
    );
    expect(
      PhotosBackupHold.batterySaver.messageOn(TargetPlatform.android),
      'Paused: Battery Saver is on',
    );
  });

  test('a_new_folder_is_suggested_by_the_kind_of_device', () {
    addTearDown(() => debugTablet = false);
    const words = EnglishBackupSetupWords();
    String suggested(TargetPlatform platform) =>
        suggestedDeviceName(platform: platform);
    debugTablet = false;
    expect(suggested(TargetPlatform.iOS), 'iPhone');
    expect(suggested(TargetPlatform.android), 'Android phone');
    expect(words.nameLabel(deviceWord(TargetPlatform.iOS)), 'iPhone name');
    expect(words.nameLabel(deviceWord(TargetPlatform.android)), 'Phone name');
    debugTablet = true;
    expect(suggested(TargetPlatform.iOS), 'iPad');
    expect(suggested(TargetPlatform.android), 'Android tablet');
    expect(words.nameLabel(deviceWord(TargetPlatform.android)), 'Tablet name');
  });

  test('the_access_summary_names_photos_and_videos_and_the_device', () {
    const selected = BackupAccess(
      media: LibraryAccess.limited,
      location: false,
      selectedCount: 3,
    );
    expect(
      selected.summary,
      'Allowed to read 3 selected photos and videos; allow access to all of '
      'them to include everything. Photos wait until you allow access to their '
      'location; videos don’t.',
    );
    expect(
      const BackupAccess(
        media: LibraryAccess.limited,
        location: true,
        selectedCount: 1,
      ).summary,
      startsWith('Allowed to read 1 selected photo or video; '),
    );
    expect(
      const BackupAccess(media: LibraryAccess.full, location: true).summary,
      'Allowed to read all photos and videos. Photos keep their location.',
    );
    expect(
      const BackupAccess(
        media: LibraryAccess.restricted,
        location: true,
      ).summary,
      'Restrictions on your phone block access to photos and videos, so they '
      'can’t be backed up.',
    );
  });

  test('a_saved_setup_names_the_battery_setting_as_the_system_does', () {
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    String battery(TargetPlatform platform) {
      debugDefaultTargetPlatformOverride = platform;
      return pendingContinueLines(
        const EnglishBackupWords(),
        const BackupPolicy(),
        null,
      )[1];
    }

    expect(battery(TargetPlatform.iOS), 'Pause in Low Power Mode: yes');
    expect(
      battery(TargetPlatform.android),
      'Pause when Battery Saver is on: yes',
    );
  });
}
