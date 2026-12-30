import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/texts/backup_words_de.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => debugDefaultTargetPlatformOverride = TargetPlatform.iOS);
  tearDown(() => debugDefaultTargetPlatformOverride = null);

  test('every_hold_is_said_in_german_with_du_and_with_sie', () {
    for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
      for (final formal in [false, true]) {
        final words = GermanBackupWords(formal: formal);
        for (final hold in PhotosBackupHold.values) {
          for (final automatic in [false, true]) {
            final said = [
              hold.messageOn(platform, automatic: automatic, words: words),
              hold.itemLabelOn(platform, automatic: automatic, words: words),
            ];
            for (final text in said) {
              expect(
                text,
                isNot(
                  matches(
                    RegExp(r'\b(the|your|Back up|Paused|Waiting|Backup)\b'),
                  ),
                ),
                reason: '${hold.name} $platform',
              );
              expect(
                text,
                isNot(
                  matches(
                    formal
                        ? RegExp(r'\b([Dd]u|[Dd]ein\w*|[Tt]ippe|dich)\b')
                        : RegExp(r'\b(Sie (dann|auf)|Ihr\w*)\b'),
                  ),
                ),
                reason: '${hold.name} formal=$formal',
              );
            }
          }
        }
      }
    }
  });

  test('a_reason_under_a_headline_loses_its_german_lead', () {
    expect(
      PhotosBackupHold.roaming.reasonOn(
        TargetPlatform.iOS,
        words: const GermanBackupWords(),
      ),
      'Dein iPhone ist im Roaming',
    );
  });

  test('android_names_no_icloud', () {
    expect(
      PhotosBackupHold.unreadableOriginal.messageOn(
        TargetPlatform.android,
        words: const GermanBackupWords(),
      ),
      isNot(contains('iCloud')),
    );
  });
}
