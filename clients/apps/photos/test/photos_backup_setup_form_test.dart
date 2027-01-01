// The setup form for a new backup device (mobile-apps 17.1): a confirmed folder name, the policy,
// a start date with counts that arrive later, and a way to skip. It reads nothing and writes
// nothing itself: the caller supplies the counts and the submit.

import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/device_folder_name.dart';
import 'package:photos/backup/device_name.dart';
import 'package:photos/backup/library_source.dart' show LibraryAlbum;
import 'package:photos/photos_backup_album_choice.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/setup_words.dart';

const _alex = AccountScope(server: 'https://home.example', account: 'alex');
const _bea = AccountScope(server: 'https://second.example', account: 'bea');
final _now = DateTime(2026, 12, 19, 14, 30);
final _today = DateTime(2026, 12, 19);

final _name = find.byKey(const ValueKey('photos-backup-setup-name'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
final _skip = find.byKey(const ValueKey('photos-backup-setup-skip'));
final _allTime = find.byKey(const ValueKey('photos-backup-setup-from-all'));
final _fromToday = find.byKey(const ValueKey('photos-backup-setup-from-today'));
final _countAgain = find.byKey(
  const ValueKey('photos-backup-setup-count-again'),
);

/// What the form asked of its caller, and the answers it is waiting for.
class _Caller {
  final counts = <BackupSetupCountRequest>[];
  final countReplies = <Completer<int>>[];
  final submits = <BackupSetupChoice>[];
  final submitReplies = <Completer<void>>[];
  var skips = 0;

  Future<int> count(BackupSetupCountRequest request) {
    counts.add(request);
    final reply = Completer<int>();
    countReplies.add(reply);
    return reply.future;
  }

  Future<void> submit(BackupSetupChoice choice) {
    submits.add(choice);
    final reply = Completer<void>();
    submitReplies.add(reply);
    return reply.future;
  }
}

void main() {
  late _Caller caller;
  setUp(() => caller = _Caller());

  Widget form({
    AccountScope scope = _alex,
    String deviceName = 'Pixel 8',
    bool counting = true,
    DateTime Function()? clock,
    String? fixedDeviceName,
    ValueChanged<BackupSetupChoice>? onBack,
    BackupSetupChoice? initialChoice,
    List<String> takenNames = const [],
    String? automaticPhone,
    BackupSetupAlbums? albums,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      appBar: AppBar(title: const Text('Set up backup')),
      body: PhotosBackupSetupForm(
        scope: scope,
        suggestedDeviceName: deviceName,
        countItems: counting ? caller.count : null,
        onSubmit: caller.submit,
        onSkip: () => caller.skips++,
        now: clock ?? () => _now,
        fixedDeviceName: fixedDeviceName,
        onBack: onBack,
        initialChoice: initialChoice,
        takenNames: takenNames,
        automaticPhone: automaticPhone,
        albums: albums,
      ),
    ),
  );

  /// A phone tall enough to show the whole form; the small-screen test sets its own.
  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<void> show(
    WidgetTester tester, {
    bool counting = true,
    BackupSetupChoice? initialChoice,
  }) async {
    tall(tester);
    await tester.pumpWidget(
      form(counting: counting, initialChoice: initialChoice),
    );
  }

  /// A form the person had already set to start today, so it asks once.
  Future<void> showFromToday(WidgetTester tester) => show(
    tester,
    initialChoice: BackupSetupChoice(
      deviceName: 'x',
      policy: const BackupPolicy(),
      since: _today,
    ),
  );

  group('defaults', () {
    testWidgets('start as the design says and submit exactly that', (
      tester,
    ) async {
      await show(tester);

      expect(tester.widget<TextField>(_name).controller!.text, 'Pixel 8');
      expect(find.text('Photos/Pixel 8'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();

      final choice = caller.submits.single;
      expect(choice.deviceName, 'Pixel 8');
      expect(choice.policy.cellular, CellularUse.never);
      expect(choice.policy.pauseOnBatterySaver, isTrue);
      expect(choice.policy.onlyWhileCharging, isFalse);
      expect(choice.policy.includeVideos, isTrue);
      expect(choice.since, isNull, reason: 'everything');
    });

    testWidgets('offers everything first, selected, and counts it', (
      tester,
    ) async {
      await show(tester);

      final everything = find.text('All time');
      expect(
        tester.getTopLeft(everything).dy,
        lessThan(tester.getTopLeft(find.textContaining('From today')).dy),
      );
      expect(caller.counts.single.since, isNull);
      caller.countReplies.single.complete(115);
      await tester.pump();
      expect(find.text('115 photos and videos, all time'), findsOneWidget);
    });

    testWidgets('every policy choice reaches the submit', (tester) async {
      await show(tester);

      await tester.enterText(_name, '  Ada’s phone ');
      await tester.tap(
        find.text('Wi-Fi and mobile data for photos and videos'),
      );
      await tester.tap(find.text('Pause when Battery Saver is on'));
      await tester.tap(find.text('Only while charging'));
      await tester.tap(find.text('Include videos'));
      await tester.tap(_allTime);
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      final choice = caller.submits.single;
      expect(choice.deviceName, 'Ada’s phone', reason: 'trimmed');
      expect(choice.policy.cellular, CellularUse.photosAndVideos);
      expect(choice.policy.pauseOnBatterySaver, isFalse);
      expect(choice.policy.onlyWhileCharging, isTrue);
      expect(choice.policy.includeVideos, isFalse);
      expect(choice.since, isNull, reason: 'all time');
    });
  });

  group('device name', () {
    testWidgets(
      'the form enables the action exactly when registration would take '
      'the trimmed name',
      (tester) async {
        tall(tester);
        await tester.pumpWidget(form(deviceName: 'Pixel 8'));
        for (final typed in [
          ' ',
          ' a ',
          '.',
          '..',
          '...',
          'a/b',
          r'a\b',
          'a\u0000b',
          'a\u0085b',
          'a\u00a0b',
          'x' * 255,
          'x' * 256,
          'é' * 127,
          'é' * 128,
          'e\u0301' * 127,
          'e\u0301' * 128,
          '🙂' * 63,
          '🙂' * 64,
        ]) {
          await tester.enterText(_name, typed);
          await tester.pump();

          final trimmed = typed.trim();
          expect(
            tester.widget<FilledButton>(_submit).onPressed != null,
            trimmed.isNotEmpty && isDeviceFolderName(trimmed),
            reason: 'typed ${typed.runes.length} characters',
          );
        }
      },
    );

    for (final (label, suggestion) in [
      (
        'a model',
        suggestedDeviceName(
          manufacturer: 'Google',
          model: 'Pixel 8',
          platform: TargetPlatform.android,
        ),
      ),
      (
        'a platform word, when no model is known',
        suggestedDeviceName(platform: TargetPlatform.iOS),
      ),
    ]) {
      testWidgets('a suggestion made of $label fills the name, passes the '
          'form and can be changed', (tester) async {
        tall(tester);
        await tester.pumpWidget(form(deviceName: suggestion));

        expect(tester.widget<TextField>(_name).controller!.text, suggestion);
        expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
        await tester.enterText(_name, 'Kitchen tablet');
        await tester.tap(_submit);
        await tester.pump();
        expect(caller.submits.single.deviceName, 'Kitchen tablet');
      });
    }

    testWidgets('an empty name cannot be submitted', (tester) async {
      tall(tester);
      await tester.pumpWidget(form(deviceName: ''));

      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
      await tester.enterText(_name, '   ');
      await tester.pump();
      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
      await tester.enterText(_name, 'Tablet');
      await tester.pump();
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
    });

    testWidgets('a slash is refused, because it would name a path', (
      tester,
    ) async {
      await show(tester);

      await tester.enterText(_name, 'Mum/Dad');
      await tester.pump();

      expect(find.text('A name cannot contain “/” or “\\”.'), findsOneWidget);
      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
    });
  });

  group('device name against the Files API', () {
    Future<void> typed(WidgetTester tester, String name) async {
      tall(tester);
      await tester.pumpWidget(form());
      await tester.enterText(_name, name);
      await tester.pump();
    }

    for (final (label, name, message) in [
      ('dot', '.', 'A name cannot be “.” or “..”.'),
      ('dot dot', '..', 'A name cannot be “.” or “..”.'),
      ('backslash', r'a\b', 'A name cannot contain “/” or “\\”.'),
      ('slash', 'a/b', 'A name cannot contain “/” or “\\”.'),
      ('NUL', 'a\u0000b', 'A name cannot contain control characters.'),
      ('tab inside', 'a\tb', 'A name cannot contain control characters.'),
      ('C1 control', 'a\u0085b', 'A name cannot contain control characters.'),
      ('delete', 'a\u007fb', 'A name cannot contain control characters.'),
      ('256 bytes', 'é' * 128, 'A name can be at most 255 bytes long.'),
      ('300 ASCII bytes', 'x' * 300, 'A name can be at most 255 bytes long.'),
    ]) {
      testWidgets('refuses $label with its own words', (tester) async {
        await typed(tester, name);

        expect(find.text(message), findsOneWidget);
        expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
        expect(find.textContaining('Photos/'), findsNothing);
      });
    }

    for (final (label, name) in [
      ('255 bytes', 'é' * 127 + 'x'),
      ('a dot-led name', '.hidden'),
      ('dots inside', 'Pixel 8.1 (work)'),
      ('an apostrophe', 'Ada’s phone'),
      ('a name that is only long before NFC', 'e\u0301' * 100),
    ]) {
      testWidgets('accepts $label', (tester) async {
        await typed(tester, name);

        expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
        await tester.tap(_submit);
        await tester.pump();
        expect(caller.submits.single.deviceName, name);
      });
    }

    testWidgets('edge whitespace is trimmed, as the API refuses it', (
      tester,
    ) async {
      await typed(tester, '\u00a0 Tablet\u3000 ');

      expect(find.text('Photos/Tablet'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.deviceName, 'Tablet');
    });
  });

  group('the setup day', () {
    // The person's day is the phone's local day. A UTC clock near midnight names another
    // calendar day in most zones; whichever zone this runs in, the count, the submit and the
    // words must all use the local one.
    DateTime localDay(DateTime instant) {
      final local = instant.toLocal();
      return DateTime(local.year, local.month, local.day);
    }

    String label(DateTime d) {
      const months = [
        'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
        'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec', //
      ];
      return '${d.day} ${months[d.month - 1]} ${d.year}';
    }

    for (final instant in [
      DateTime.utc(2026, 12, 19, 23, 30), // the next day east of Greenwich
      DateTime.utc(2026, 12, 20, 0, 30), // the day before, west of it
    ]) {
      testWidgets('a UTC clock at $instant counts and submits the local day', (
        tester,
      ) async {
        tall(tester);
        await tester.pumpWidget(form(clock: () => instant));
        final day = localDay(instant);
        await tester.tap(_fromToday);
        await tester.pump();
        caller.countReplies.last.complete(5);
        await tester.pump();

        expect(caller.counts.last.since, day);
        expect(
          find.text('5 photos and videos from ${label(day)}'),
          findsOneWidget,
        );
        expect(find.text('From today (${label(day)})'), findsOneWidget);
        await tester.tap(_submit);
        await tester.pump();
        expect(caller.submits.single.since, day);
        expect(caller.submits.single.since, caller.counts.last.since);
      });
    }

    testWidgets('a local clock near midnight keeps its own day in every zone', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(
        form(clock: () => DateTime(2026, 12, 19, 23, 59, 59)),
      );

      await tester.tap(_fromToday);
      await tester.tap(_submit);
      await tester.pump();

      expect(caller.counts.last.since, DateTime(2026, 12, 19));
      expect(caller.submits.single.since, DateTime(2026, 12, 19));
      expect(find.text('From today (19 Dec 2026)'), findsOneWidget);
    });
  });

  group('counts', () {
    testWidgets('are asked for the scope, the date and the videos setting, '
        'and shown only once answered', (tester) async {
      await showFromToday(tester);

      expect(caller.counts.single.scope, _alex);
      expect(caller.counts.single.since, _today);
      expect(caller.counts.single.includeVideos, isTrue);
      expect(find.text('Counting…'), findsOneWidget);
      expect(
        find.textContaining(RegExp(r'\d+ (photos and videos|photo or video)')),
        findsNothing,
      );

      caller.countReplies.single.complete(312);
      await tester.pump();

      expect(
        find.text('312 photos and videos from 19 Dec 2026'),
        findsOneWidget,
      );
      expect(find.text('Counting…'), findsNothing);
    });

    testWidgets('zero says there is nothing yet, not a made-up number', (
      tester,
    ) async {
      await showFromToday(tester);

      caller.countReplies.single.complete(0);
      await tester.pump();

      expect(find.text('Nothing to back up from 19 Dec 2026 yet.'), findsOne);
    });

    testWidgets('without access to the library nothing is asked or shown', (
      tester,
    ) async {
      await show(tester, counting: false);

      expect(caller.counts, isEmpty);
      expect(find.text('Counting…'), findsNothing);
      expect(
        find.text('Counts appear once Stube Photos may read your library.'),
        findsOneWidget,
      );
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
    });

    testWidgets('a failed count says so and can be asked again', (
      tester,
    ) async {
      await showFromToday(tester);

      caller.countReplies.single.completeError(StateError('no'));
      await tester.pump();

      expect(
        find.text('The photos and videos couldn’t be counted.'),
        findsOneWidget,
      );
      expect(
        find.textContaining(RegExp(r'\d+ (photos and videos|photo or video)')),
        findsNothing,
      );
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);

      await tester.tap(_countAgain);
      await tester.pump();
      expect(caller.counts, hasLength(2));
      expect(find.text('Counting…'), findsOneWidget);
      caller.countReplies.last.complete(7);
      await tester.pump();
      expect(find.text('7 photos and videos from 19 Dec 2026'), findsOneWidget);
    });

    testWidgets(
      'a reply to an earlier date is ignored after the date changed',
      (tester) async {
        await showFromToday(tester);
        await tester.tap(_allTime);
        await tester.pump();
        expect(caller.counts.last.since, isNull);

        caller.countReplies.last.complete(4000);
        await tester.pump();
        caller.countReplies.first.complete(5); // arrives late
        await tester.pump();

        expect(find.text('4,000 photos and videos, all time'), findsOneWidget);
        expect(find.textContaining('5 photos and videos'), findsNothing);

        await tester.tap(_fromToday);
        await tester.pump();
        expect(caller.counts.last.since, _today);
        expect(
          find.text('Counting…'),
          findsOneWidget,
          reason: 'the old number is gone',
        );
      },
    );

    testWidgets('a late reply never fills a count that was asked after it', (
      tester,
    ) async {
      await showFromToday(tester);
      await tester.tap(_allTime);
      await tester.pump();
      await tester.tap(_fromToday);
      await tester.pump();

      caller.countReplies[1].complete(4000); // the all-time answer, late
      await tester.pump();
      expect(find.text('Counting…'), findsOneWidget);
      caller.countReplies[2].complete(12);
      await tester.pump();

      expect(
        find.text('12 photos and videos from 19 Dec 2026'),
        findsOneWidget,
      );
    });

    testWidgets('turning videos off asks again and drops the old number', (
      tester,
    ) async {
      await showFromToday(tester);
      caller.countReplies.single.complete(312);
      await tester.pump();

      await tester.tap(find.text('Include videos'));
      await tester.pump();

      expect(caller.counts.last.includeVideos, isFalse);
      expect(find.textContaining('312'), findsNothing);
      caller.countReplies.last.complete(300);
      await tester.pump();
      expect(
        find.text('300 photos and videos from 19 Dec 2026'),
        findsOneWidget,
      );
    });

    testWidgets('an account switch starts over: a new scope, a new question, '
        'and the other account’s answer is ignored', (tester) async {
      await showFromToday(tester);
      await tester.enterText(_name, 'Alex’s phone');
      await tester.tap(find.text('Only while charging'));
      await tester.tap(_allTime);
      await tester.pump();

      await tester.pumpWidget(form(scope: _bea, deviceName: 'Tablet'));

      expect(caller.counts.last.scope, _bea);
      expect(caller.counts.last.since, isNull, reason: 'defaults again');
      expect(tester.widget<TextField>(_name).controller!.text, 'Tablet');
      expect(find.text('Counting…'), findsOneWidget);
      caller.countReplies[0].complete(1); // Alex, stale
      caller.countReplies[1].complete(2); // Alex, stale
      await tester.pump();
      expect(
        find.textContaining(RegExp(r'\d+ (photos and videos|photo or video)')),
        findsNothing,
      );
      caller.countReplies.last.complete(9);
      await tester.pump();
      expect(find.text('9 photos and videos, all time'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.policy.onlyWhileCharging, isFalse);
      expect(caller.submits.single.deviceName, 'Tablet');
    });

    testWidgets('permission arriving later asks once', (tester) async {
      await show(tester, counting: false);

      await tester.pumpWidget(form());

      expect(caller.counts, hasLength(1));
      expect(find.text('Counting…'), findsOneWidget);
    });
  });

  group('submitting', () {
    testWidgets('twice in a row submits once and locks the form', (
      tester,
    ) async {
      await show(tester);

      await tester.tap(_submit);
      await tester.pump();
      await tester.tap(_submit, warnIfMissed: false);
      await tester.pump();

      expect(caller.submits, hasLength(1));
      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
      expect(tester.widget<TextField>(_name).enabled, isFalse);
      expect(tester.widget<TextButton>(_skip).onPressed, isNull);
    });

    testWidgets('a failure says so and allows another try', (tester) async {
      await show(tester);
      await tester.tap(_submit);
      await tester.pump();

      caller.submitReplies.single.completeError(StateError('no'));
      await tester.pump();

      expect(
        find.text(
          'Backup could not be set up. Check the details and try again.',
        ),
        findsOneWidget,
      );
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits, hasLength(2));
      expect(
        find.text(
          'Backup could not be set up. Check the details and try again.',
        ),
        findsNothing,
      );
    });

    testWidgets('a success keeps the form locked, so it cannot run twice', (
      tester,
    ) async {
      await show(tester);
      await tester.tap(_submit);
      await tester.pump();

      caller.submitReplies.single.complete();
      await tester.pump();

      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
      await tester.tap(_submit, warnIfMissed: false);
      expect(caller.submits, hasLength(1));
    });

    testWidgets('an answer for the account that was switched away from is '
        'ignored', (tester) async {
      await show(tester);
      await tester.tap(_submit);
      await tester.pump();

      await tester.pumpWidget(form(scope: _bea));
      caller.submitReplies.single.completeError(StateError('no'));
      await tester.pump();

      expect(find.textContaining('could not be set up'), findsNothing);
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
    });
  });

  group('keep backing up automatically', () {
    final row = find.byKey(const ValueKey('photos-backup-setup-automatic'));
    Future<void> showWith(WidgetTester tester, {String? phone}) async {
      tall(tester);
      await tester.pumpWidget(form(automaticPhone: phone));
    }

    testWidgets('is preselected, names the phone and Wi-Fi only', (
      tester,
    ) async {
      await showWith(tester, phone: 'iPhone');

      expect(tester.widget<StubeSwitchTile>(row).value, isTrue);
      expect(find.text('Keep backing up automatically'), findsOneWidget);
      expect(
        find.text('Your iPhone decides when; it can take hours. Wi-Fi only.'),
        findsOneWidget,
      );
    });

    testWidgets('the button that sets the backup up confirms it', (
      tester,
    ) async {
      await showWith(tester, phone: 'iPhone');

      await tester.tap(_submit);
      await tester.pump();

      expect(caller.submits.single.automatic, isTrue);
    });

    testWidgets('can be turned off before the backup is set up', (
      tester,
    ) async {
      await showWith(tester, phone: 'iPhone');

      await tester.tap(find.descendant(of: row, matching: find.byType(Switch)));
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      expect(caller.submits.single.automatic, isFalse);
    });

    testWidgets('says so when the network is not Wi-Fi only', (tester) async {
      await showWith(tester, phone: 'iPhone');

      await tester.tap(find.text('Wi-Fi and mobile data for photos'));
      await tester.pump();

      expect(
        find.text(
          'Your iPhone decides when; it can take hours. '
          'On the networks chosen above.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('is not shown, and not asked for, where it is not offered', (
      tester,
    ) async {
      await showWith(tester);

      expect(row, findsNothing);
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.automatic, isNull);
    });

    testWidgets('a form shown again keeps what the person chose', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(
        form(
          automaticPhone: 'iPhone',
          initialChoice: const BackupSetupChoice(
            deviceName: 'x',
            policy: BackupPolicy(),
            since: null,
            automatic: false,
          ),
        ),
      );

      expect(tester.widget<StubeSwitchTile>(row).value, isFalse);
    });
  });

  group('skip', () {
    testWidgets('leaves without a count, a submit or any choice', (
      tester,
    ) async {
      await show(tester, counting: false);

      await tester.tap(_skip);
      await tester.pump();

      expect(caller.skips, 1);
      expect(caller.submits, isEmpty);
      expect(caller.counts, isEmpty);
    });

    testWidgets('is there while counting is under way', (tester) async {
      await show(tester);

      await tester.tap(_skip);

      expect(caller.skips, 1);
      expect(caller.submits, isEmpty);
    });
  });

  group('a small screen at a large text size', () {
    testWidgets('lays out without overflow and keeps both actions reachable', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 480);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(
            size: Size(320, 480),
            textScaler: TextScaler.linear(2),
          ),
          child: form(),
        ),
      );
      caller.countReplies.single.complete(312);
      await tester.pump();

      expect(tester.takeException(), isNull);
      expect(_submit, findsOneWidget);
      expect(_skip, findsOneWidget);
      final screen = tester.getRect(find.byType(Scaffold));
      await tester.scrollUntilVisible(
        find.text('Include videos'),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.tap(find.text('Include videos'));
      for (final button in [_submit, _skip]) {
        await tester.ensureVisible(button);
        await tester.pump();
        expect(screen.contains(tester.getCenter(button)), isTrue);
      }
      await tester.pump();
      expect(caller.counts.last.includeVideos, isFalse);
    });
  });

  group('continuing an earlier folder', () {
    Future<void> showFixed(
      WidgetTester tester, {
      String name = "Anna's iPhone",
      ValueChanged<BackupSetupChoice>? onBack,
    }) async {
      tall(tester);
      await tester.pumpWidget(form(fixedDeviceName: name, onBack: onBack));
    }

    testWidgets('names the folder and offers no name to edit', (tester) async {
      await showFixed(tester);

      expect(_name, findsNothing);
      expect(find.text("Anna's iPhone"), findsWidgets);
      expect(find.text("Photos/Anna's iPhone"), findsOneWidget);
      expect(find.text('Set up backup'), findsWidgets);
    });

    testWidgets('submits the folder name whatever was suggested', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(
        form(deviceName: 'Pixel 8', fixedDeviceName: 'Pixel 6'),
      );
      await tester.tap(_submit);
      await tester.pump();

      expect(caller.submits.single.deviceName, 'Pixel 6');
    });

    testWidgets('keeps the policy and the start day', (tester) async {
      await showFixed(tester);
      await tester.tap(find.text('Wi-Fi and mobile data for photos'));
      await tester.pump();
      await tester.tap(_allTime);
      await tester.pump();
      await tester.tap(_submit);
      await tester.pump();

      final choice = caller.submits.single;
      expect(choice.policy.cellular, CellularUse.photos);
      expect(choice.since, isNull);
    });

    testWidgets('a name that is not a folder name is no obstacle: it is the '
        'folder\'s', (tester) async {
      await showFixed(tester, name: 'Pixel 6');
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
    });

    testWidgets('going back is offered, and not while submitting', (
      tester,
    ) async {
      var backs = 0;
      await showFixed(tester, onBack: (_) => backs++);
      final back = find.byKey(const ValueKey('photos-backup-setup-back'));
      await tester.tap(back);
      await tester.pump();
      expect(backs, 1);

      await tester.tap(_submit);
      await tester.pump();
      expect(tester.widget<TextButton>(back).onPressed, isNull);
    });

    testWidgets('no back button when none is given', (tester) async {
      await showFixed(tester);
      expect(
        find.byKey(const ValueKey('photos-backup-setup-back')),
        findsNothing,
      );
    });

    testWidgets('another folder starts the form over', (tester) async {
      await showFixed(tester, name: 'Pixel 6');
      await tester.tap(_fromToday);
      await tester.pump();
      await tester.pumpWidget(form(fixedDeviceName: 'Pixel 7'));

      expect(find.text('Photos/Pixel 7'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.deviceName, 'Pixel 7');
      expect(caller.submits.single.since, isNull, reason: 'defaults again');
    });

    testWidgets('an initial choice shows the policy and the exact start day', (
      tester,
    ) async {
      tall(tester);
      final earlier = DateTime(2026, 12, 18);
      await tester.pumpWidget(
        form(
          fixedDeviceName: 'Pixel 6',
          initialChoice: BackupSetupChoice(
            deviceName: 'ignored',
            policy: const BackupPolicy(
              cellular: CellularUse.photos,
              pauseOnBatterySaver: false,
              onlyWhileCharging: true,
              includeVideos: false,
            ),
            since: earlier,
          ),
        ),
      );

      expect(find.text('From 18 Dec 2026'), findsOneWidget);
      await tester.tap(_submit);
      await tester.pump();
      final sent = caller.submits.single;
      expect(sent.deviceName, 'Pixel 6');
      expect(sent.since, earlier, reason: 'not moved to today');
      expect(sent.policy.cellular, CellularUse.photos);
      expect(sent.policy.pauseOnBatterySaver, isFalse);
      expect(sent.policy.onlyWhileCharging, isTrue);
      expect(sent.policy.includeVideos, isFalse);
    });

    testWidgets('an initial all-time choice stays all time', (tester) async {
      tall(tester);
      await tester.pumpWidget(
        form(
          fixedDeviceName: 'Pixel 6',
          initialChoice: const BackupSetupChoice(
            deviceName: 'x',
            policy: BackupPolicy(),
            since: null,
          ),
        ),
      );
      await tester.tap(_submit);
      await tester.pump();

      expect(caller.submits.single.since, isNull);
    });
  });

  group('what a phone shows first', () {
    void phone(WidgetTester tester) {
      tester.view.physicalSize = const Size(402, 874);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
    }

    testWidgets('where_to_start_and_its_count_are_seen_without_scrolling', (
      tester,
    ) async {
      phone(tester);
      await tester.pumpWidget(form());
      caller.countReplies.single.complete(8);
      await tester.pumpAndSettle();

      final count = find.text('8 photos and videos, all time');
      expect(
        tester.getBottomLeft(count).dy,
        lessThan(tester.getTopLeft(_submit).dy),
      );
      expect(
        tester.getTopLeft(find.text('Back up from')).dy,
        lessThan(tester.getTopLeft(find.text('Network')).dy),
      );
    });

    testWidgets('a_name_the_server_already_has_is_suggested_with_a_number', (
      tester,
    ) async {
      await tester.pumpWidget(
        form(takenNames: const ['pixel 8', 'Pixel 8 2', 'Tablet']),
      );

      expect(tester.widget<TextField>(_name).controller!.text, 'Pixel 8 3');
    });

    testWidgets('a_taken_name_is_said_at_the_name_which_is_scrolled_to', (
      tester,
    ) async {
      phone(tester);
      await tester.pumpWidget(form(counting: false));
      await tester.drag(find.text('Network'), const Offset(0, -900));
      await tester.pumpAndSettle();
      await tester.tap(_submit);
      await tester.pump();

      caller.submitReplies.single.completeError(
        const BackupRegistrationFailure(
          BackupRegistrationProblem.folderNameTaken,
          reason: 'folder-name-taken',
        ),
      );
      await tester.pumpAndSettle();

      final said = find.text(
        'A folder “Pixel 8” is already on Stube. Choose another name.',
      );
      expect(said.hitTestable(), findsOneWidget);
      expect(find.textContaining('could not be set up'), findsNothing);

      await tester.enterText(_name, 'Pixel 9');
      await tester.pump();
      expect(said, findsNothing);
    });

    for (final scale in [1.0, 3.0]) {
      testWidgets(
        'what_to_do_about_a_name_is_not_cut_off_at_text_scale_$scale',
        (tester) async {
          phone(tester);
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          await tester.pumpWidget(form(counting: false));
          for (final (name, said) in [
            ('a/b', deviceFolderNameProblem('a/b')!),
            ('iPhone', 'already on Stube. Choose another name.'),
          ]) {
            await tester.ensureVisible(_name);
            await tester.enterText(_name, name);
            await tester.pump();
            if (name == 'iPhone') {
              await tester.ensureVisible(_submit);
              await tester.tap(_submit);
              await tester.pump();
              caller.submitReplies.single.completeError(
                const BackupRegistrationFailure(
                  BackupRegistrationProblem.folderNameTaken,
                ),
              );
              await tester.pumpAndSettle();
            }
            final laidOut = tester.renderObject<RenderParagraph>(
              find.descendant(
                of: find.textContaining(said),
                matching: find.byType(RichText),
              ),
            );
            expect(laidOut.didExceedMaxLines, isFalse, reason: name);
          }
        },
      );
    }

    testWidgets('any_other_failure_is_scrolled_into_sight', (tester) async {
      phone(tester);
      await tester.pumpWidget(form(counting: false));
      await tester.tap(_submit);
      await tester.pump();

      caller.submitReplies.single.completeError(StateError('boom'));
      await tester.pumpAndSettle();

      expect(
        find.textContaining('could not be set up').hitTestable(),
        findsOneWidget,
      );
    });
  });

  group('albums', () {
    final allPhotos = find.byKey(const ValueKey('photos-backup-albums-all'));
    final selected = find.byKey(
      const ValueKey('photos-backup-albums-selected'),
    );

    BackupSetupAlbums phone(
      List<LibraryAlbum> albums, {
      List<String>? covers,
      Future<List<LibraryAlbum>> Function()? list,
      List<LibraryAlbum>? shared,
    }) => BackupSetupAlbums(
      list: list ?? () async => albums,
      shared: shared == null ? null : () async => shared,
      cover: (localId) async {
        covers?.add(localId);
        return null;
      },
    );

    const camera = LibraryAlbum(
      id: 'camera',
      name: 'Camera',
      count: 12,
      coverId: 'c1',
    );
    const unnamed = LibraryAlbum(id: 'x', name: '', count: 1, coverId: 'x1');

    Future<void> open(WidgetTester tester, BackupSetupAlbums albums) async {
      tall(tester);
      await tester.pumpWidget(form(albums: albums));
      await tester.pumpAndSettle();
    }

    testWidgets('all_photos_is_preselected', (tester) async {
      await open(tester, phone([camera]));

      expect(tester.widget<RadioListTile<bool>>(allPhotos).value, isFalse);
      expect(
        tester
            .widget<RadioGroup<bool>>(find.byType(RadioGroup<bool>))
            .groupValue,
        isFalse,
      );
      expect(find.text('Camera'), findsNothing);
      expect(caller.counts.single.albums, isNull);
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.albums, isNull);
    });

    testWidgets('only_a_shared_album_is_a_choice', (tester) async {
      await open(
        tester,
        phone(
          [camera],
          shared: const [LibraryAlbum(id: 'party', name: 'Party', count: 2)],
        ),
      );
      await tester.tap(selected);
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);

      await tester.tap(find.text('Shared'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Party'));
      await tester.pumpAndSettle();
      await tester.tap(_submit);
      await tester.pump();

      expect(caller.counts.last.sharedAlbums, {'party'});
      expect(caller.submits.single.albums, isEmpty);
      expect(caller.submits.single.sharedAlbums, {'party'});
    });

    testWidgets('no_album_cannot_be_saved', (tester) async {
      await open(tester, phone([camera]));
      await tester.tap(selected);
      await tester.pumpAndSettle();

      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
      expect(find.text('Pick at least one album.'), findsOneWidget);

      await tester.tap(find.text('Camera'));
      await tester.pumpAndSettle();
      expect(caller.counts.last.albums, {'camera'});
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.albums, {'camera'});
    });

    testWidgets('picker_shows_name_cover_and_count', (tester) async {
      final covers = <String>[];
      await open(tester, phone([camera, unnamed], covers: covers));
      await tester.tap(selected);
      await tester.pumpAndSettle();

      expect(find.text('Camera'), findsOneWidget);
      expect(find.text('12 items'), findsOneWidget);
      expect(find.text('Other'), findsOneWidget);
      expect(find.text('1 item'), findsOneWidget);
      expect(covers, ['c1', 'x1']);
    });

    testWidgets('a list that cannot be read says so and can be read again', (
      tester,
    ) async {
      var fail = true;
      await open(
        tester,
        phone(
          const [],
          list: () async => fail ? throw StateError('no') : [camera],
        ),
      );
      await tester.tap(selected);
      await tester.pumpAndSettle();
      expect(find.text('Your albums could not be listed.'), findsOneWidget);

      fail = false;
      await tester.tap(
        find.byKey(const ValueKey('photos-backup-albums-again')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Camera'), findsOneWidget);
    });

    testWidgets('a kept selection is shown again', (tester) async {
      tall(tester);
      await tester.pumpWidget(
        form(
          albums: phone([camera]),
          initialChoice: const BackupSetupChoice(
            deviceName: 'x',
            policy: BackupPolicy(),
            since: null,
            albums: {'camera'},
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(caller.counts.single.albums, {'camera'});
      await tester.tap(_submit);
      await tester.pump();
      expect(caller.submits.single.albums, {'camera'});
    });
  });
}
