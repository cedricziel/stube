import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/texts/backup_rules_words_de.dart';
import 'package:photos/texts/backup_words.dart';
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

  test('a_refused_sign_in_says_that_nothing_is_lost_and_what_to_do', () {
    const hold = PhotosBackupHold.signInRefused;

    expect(
      hold.messageOn(TargetPlatform.android),
      "The server didn't accept this phone's sign-in. Nothing is lost, and "
      'the next backup tries again. If this keeps happening, ask whoever runs '
      'your server to check its date and time. If those are right, sign out '
      'and sign in again.',
    );
    expect(
      hold.messageOn(TargetPlatform.iOS, words: const GermanBackupWords()),
      'Der Server hat die Anmeldung dieses iPhones nicht angenommen. Es geht '
      'nichts verloren, und die nächste Sicherung versucht es noch einmal. '
      'Wenn das öfter passiert, bitte die Person, die euren Server betreibt, '
      'Datum und Uhrzeit des Servers zu prüfen. Stimmen beide, melde dich ab '
      'und wieder an.',
    );
    expect(
      hold.messageOn(
        TargetPlatform.android,
        words: const GermanBackupWords(formal: true),
      ),
      'Der Server hat die Anmeldung dieses Geräts nicht angenommen. Es geht '
      'nichts verloren, und die nächste Sicherung versucht es noch einmal. '
      'Wenn das öfter passiert, bitten Sie die Person, die Ihren Server '
      'betreibt, Datum und Uhrzeit des Servers zu prüfen. Stimmen beide, '
      'melden Sie sich ab und wieder an.',
    );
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

  test('a_sentence_starts_large_unless_a_name_does', () {
    for (final (said, shown) in [
      ('your phone is full', 'Your phone is full'),
      ('älter als erlaubt', 'Älter als erlaubt'),
      ('wartet', 'Wartet'),
      ('Dein iPhone ist voll', 'Dein iPhone ist voll'),
      ('iCloud did not deliver it', 'iCloud did not deliver it'),
      ('iPhone ist voll', 'iPhone ist voll'),
      ('iOS, 18 and later', 'iOS, 18 and later'),
      ('img_2041.heic is too large', 'img_2041.heic is too large'),
      ('video.mov ist zu groß', 'video.mov ist zu groß'),
    ]) {
      expect(sentenceStart(said), shown);
    }
  });

  test('a_reason_under_a_headline_keeps_the_small_letter_of_icloud', () {
    for (final words in const [EnglishBackupWords(), GermanBackupWords()]) {
      expect(
        PhotosBackupHold.originalCloud.reasonOn(
          TargetPlatform.iOS,
          words: words,
        ),
        startsWith('iCloud '),
      );
    }
  });

  test('every_failure_is_a_german_sentence_about_the_right_part', () {
    for (final formal in [false, true]) {
      final words = GermanBackupWords(formal: formal);
      for (final part in BackupItemPart.values) {
        for (final code in ['read-failed', 'source-changed', null]) {
          final said = words.failure(
            code,
            part: part,
            device: 'iPhone',
            android: false,
          );
          expect(said, isNot(matches(RegExp(r'\b(the|your|this)\b'))));
          expect(said, matches(RegExp(r'^[A-Z].*\.$')));
        }
      }
    }
    expect(
      const GermanBackupWords().failure(
        'claim-lost',
        part: BackupItemPart.videoHalf,
        device: 'phone',
        android: true,
      ),
      'Stube konnte den Videoteil nicht fertig speichern.',
    );
  });

  test('the_german_words_read_as_agreed', () {
    const words = GermanBackupWords();
    final from = DateTime(2026, 5, 3);

    expect(words.lists.waitingTitle(2), 'Ausstehend · 2');
    expect(words.lists.more(2), 'und 2 weitere Objekte');
    expect(
      words.headline.selectionBackedUp(5, from, videos: true),
      'Die 5 Objekte, die du ausgewählt hast, sind ab dem 3. Mai 2026 '
      'gesichert',
    );
    expect(
      words.headline.selectionBackedUp(1, from, videos: true),
      'Das Objekt, das du ausgewählt hast, ist ab dem 3. Mai 2026 gesichert',
    );
    expect(
      words.headline.selectionBackedUp(null, null, videos: true),
      'Die Fotos und Videos, die du ausgewählt hast, sind gesichert',
    );
    expect(
      words.lists.heldUp('Oma', 'iPhone', android: false),
      contains(
        'Um sie ohne das Album abzuschließen, wähle unter „Alben auf diesem '
        'iPhone“ nur einzelne Alben aus und lass dieses weg.',
      ),
    );
    expect(words.headline.householdFull().$2, contains('Platz zu schaffen'));
    expect(
      PhotosBackupHold.serverBusy.messageOn(TargetPlatform.iOS, words: words),
      'Wartet: Stube ist ausgelastet, es wird erneut versucht',
    );
  });

  test('the_rules_under_the_lists_read_in_german', () {
    const words = GermanBackupRulesWords(formal: true);

    expect(words.cellular(CellularUse.never), 'Nur WLAN');
    expect(words.items(2, '2'), '2 Objekte');
    expect(words.deviceDecides('phone'), startsWith('Ihr Gerät entscheidet'));
  });

  test('an_item_reason_names_the_button_beside_it_or_none', () {
    const holds = [
      PhotosBackupHold.originalCloud,
      PhotosBackupHold.originalEdit,
      PhotosBackupHold.originalOffline,
      PhotosBackupHold.unreadableOriginal,
      PhotosBackupHold.originalPhoneFull,
    ];
    for (final hold in holds) {
      for (final (words, now, again) in [
        (const EnglishBackupWords(), 'Back up now', 'Try again'),
        (const GermanBackupWords(), 'Jetzt sichern', 'Noch einmal versuchen'),
        (
          const GermanBackupWords(formal: true),
          'Jetzt sichern',
          'Noch einmal versuchen',
        ),
      ]) {
        String says(PhotosBackupButton button) =>
            hold.messageOn(TargetPlatform.iOS, words: words, button: button);
        final asIs = says(PhotosBackupButton.backUpNow);
        expect(says(PhotosBackupButton.tryAgain), asIs.replaceAll(now, again));
        final none = says(PhotosBackupButton.none);
        expect(none, isNot(contains(now)), reason: none);
        expect(none, isNot(matches('[Pp]ress|Tippe|tippe|Tippen|tippen')));
        expect(none, endsWith('.'));
        expect(asIs, startsWith(none.substring(0, none.length - 1)));
      }
    }
  });

  test('no_reason_names_a_button_where_there_is_none', () {
    // A button by its name, or being told to press one.
    final button = RegExp(
      'Back up now|Jetzt sichern|Try again|Noch einmal versuchen|'
      r'\b[Pp]ress\b|\b[Tt]ippe\b|\b[Tt]ippen Sie\b',
    );
    final named = <String>[];
    for (final hold in PhotosBackupHold.values) {
      for (final words in const [
        EnglishBackupWords(),
        GermanBackupWords(),
        GermanBackupWords(formal: true),
      ]) {
        for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
          for (final automatic in [false, true]) {
            for (final says in [
              hold.messageOn(
                platform,
                automatic: automatic,
                words: words,
                button: PhotosBackupButton.none,
              ),
              hold.itemLabelOn(
                platform,
                automatic: automatic,
                words: words,
                button: PhotosBackupButton.none,
              ),
            ]) {
              if (button.hasMatch(says) || says.trim().isEmpty) {
                named.add('${hold.name}: $says');
              }
            }
          }
        }
      }
    }
    expect(named.toSet(), isEmpty);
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
