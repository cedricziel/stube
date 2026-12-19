// The setup form for a new backup device (mobile-apps 17.1): a confirmed folder name, the policy,
// a start date with counts that arrive later, and a way to skip. It reads nothing and writes
// nothing itself: the caller supplies the counts and the submit.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_ui/stube_ui.dart';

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
        now: () => _now,
      ),
    ),
  );

  /// A phone tall enough to show the whole form; the small-screen test sets its own.
  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<void> show(WidgetTester tester, {bool counting = true}) async {
    tall(tester);
    await tester.pumpWidget(form(counting: counting));
  }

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
      expect(choice.since, _today, reason: 'from the setup date');
    });

    testWidgets('every policy choice reaches the submit', (tester) async {
      await show(tester);

      await tester.enterText(_name, '  Ada’s phone ');
      await tester.tap(
        find.text('Wi-Fi and mobile data for photos and videos'),
      );
      await tester.tap(find.text('Pause on battery saver'));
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

      expect(find.text('A name cannot contain “/”.'), findsOneWidget);
      expect(tester.widget<FilledButton>(_submit).onPressed, isNull);
    });
  });

  group('counts', () {
    testWidgets('are asked for the scope, the date and the videos setting, '
        'and shown only once answered', (tester) async {
      await show(tester);

      expect(caller.counts.single.scope, _alex);
      expect(caller.counts.single.since, _today);
      expect(caller.counts.single.includeVideos, isTrue);
      expect(find.text('Counting…'), findsOneWidget);
      expect(find.textContaining('items'), findsNothing);

      caller.countReplies.single.complete(312);
      await tester.pump();

      expect(find.text('312 items from 19 Dec 2026'), findsOneWidget);
      expect(find.text('Counting…'), findsNothing);
    });

    testWidgets('zero says there is nothing yet, not a made-up number', (
      tester,
    ) async {
      await show(tester);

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
        find.text('Counts appear once Photos may read your library.'),
        findsOneWidget,
      );
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);
    });

    testWidgets('a failed count says so and can be asked again', (
      tester,
    ) async {
      await show(tester);

      caller.countReplies.single.completeError(StateError('no'));
      await tester.pump();

      expect(find.text('The items could not be counted.'), findsOneWidget);
      expect(find.textContaining(RegExp(r'\d+ items')), findsNothing);
      expect(tester.widget<FilledButton>(_submit).onPressed, isNotNull);

      await tester.tap(_countAgain);
      await tester.pump();
      expect(caller.counts, hasLength(2));
      expect(find.text('Counting…'), findsOneWidget);
      caller.countReplies.last.complete(7);
      await tester.pump();
      expect(find.text('7 items from 19 Dec 2026'), findsOneWidget);
    });

    testWidgets(
      'a reply to an earlier date is ignored after the date changed',
      (tester) async {
        await show(tester);
        await tester.tap(_allTime);
        await tester.pump();
        expect(caller.counts.last.since, isNull);

        caller.countReplies.last.complete(4000);
        await tester.pump();
        caller.countReplies.first.complete(5); // arrives late
        await tester.pump();

        expect(find.text('4000 items, all time'), findsOneWidget);
        expect(find.textContaining('5 items'), findsNothing);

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
      await show(tester);
      await tester.tap(_allTime);
      await tester.pump();
      await tester.tap(_fromToday);
      await tester.pump();

      caller.countReplies[1].complete(4000); // the all-time answer, late
      await tester.pump();
      expect(find.text('Counting…'), findsOneWidget);
      caller.countReplies[2].complete(12);
      await tester.pump();

      expect(find.text('12 items from 19 Dec 2026'), findsOneWidget);
    });

    testWidgets('turning videos off asks again and drops the old number', (
      tester,
    ) async {
      await show(tester);
      caller.countReplies.single.complete(312);
      await tester.pump();

      await tester.tap(find.text('Include videos'));
      await tester.pump();

      expect(caller.counts.last.includeVideos, isFalse);
      expect(find.textContaining('312'), findsNothing);
      caller.countReplies.last.complete(300);
      await tester.pump();
      expect(find.text('300 items from 19 Dec 2026'), findsOneWidget);
    });

    testWidgets('an account switch starts over: a new scope, a new question, '
        'and the other account’s answer is ignored', (tester) async {
      await show(tester);
      await tester.enterText(_name, 'Alex’s phone');
      await tester.tap(find.text('Only while charging'));
      await tester.tap(_allTime);
      await tester.pump();

      await tester.pumpWidget(form(scope: _bea, deviceName: 'Tablet'));

      expect(caller.counts.last.scope, _bea);
      expect(caller.counts.last.since, _today, reason: 'defaults again');
      expect(tester.widget<TextField>(_name).controller!.text, 'Tablet');
      expect(find.text('Counting…'), findsOneWidget);
      caller.countReplies[0].complete(1); // Alex, stale
      caller.countReplies[1].complete(2); // Alex, stale
      await tester.pump();
      expect(find.textContaining(RegExp(r'\d+ items')), findsNothing);
      caller.countReplies.last.complete(9);
      await tester.pump();
      expect(find.text('9 items from 19 Dec 2026'), findsOneWidget);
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
      expect(screen.contains(tester.getCenter(_submit)), isTrue);
      expect(screen.contains(tester.getCenter(_skip)), isTrue);
      await tester.scrollUntilVisible(
        find.text('Include videos'),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.tap(find.text('Include videos'));
      await tester.pump();
      expect(caller.counts.last.includeVideos, isFalse);
    });
  });
}
