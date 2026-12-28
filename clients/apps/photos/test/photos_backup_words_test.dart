// What people read about backup names their device and what the item is.

import 'dart:ui';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/device_word.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_controller.dart';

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
          expect(words, isNot(matches(RegExp('server|[Pp]hone(?![a-z])'))));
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
}
