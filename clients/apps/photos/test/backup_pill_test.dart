// The Library's backup pill: what it claims, and how it fits the header.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';

void main() {
  final ran = DateTime(2026, 7, 19, 12);
  PhotosBackupStatus status({
    PhotosBackupPhase phase = PhotosBackupPhase.idle,
    PhotosBackupHold? hold,
    int waiting = 0,
    int failed = 0,
    int leftOut = 0,
    DateTime? lastRun,
  }) => PhotosBackupStatus(
    phase: phase,
    hold: hold,
    waitingCount: waiting,
    leftOutCount: leftOut,
    failedCount: failed,
    lastRun: lastRun,
  );

  group('what it claims', () {
    final cases = <String, (BackupSummary, BackupSummary)>{
      'a clean record says when': (
        summarizeBackup(status(lastRun: ran)),
        BackupSummary(BackupPillKind.backedUp, at: ran),
      ),
      'no finished run claims nothing': (
        summarizeBackup(status(phase: PhotosBackupPhase.unknown)),
        const BackupSummary(BackupPillKind.unknown),
      ),
      'a run that goes counts what is left': (
        summarizeBackup(status(waiting: 7, lastRun: ran), running: true),
        const BackupSummary(BackupPillKind.backingUp, count: 7),
      ),
      'only items left out on purpose leave the backup calm': (
        summarizeBackup(status(waiting: 1, leftOut: 1, lastRun: ran)),
        BackupSummary(BackupPillKind.backedUp, at: ran),
      ),
      'items left out are not counted as waiting': (
        summarizeBackup(status(waiting: 3, leftOut: 1, lastRun: ran)),
        const BackupSummary(BackupPillKind.waiting, count: 2),
      ),
      'items that wait are not backed up': (
        summarizeBackup(status(waiting: 3, lastRun: ran)),
        const BackupSummary(BackupPillKind.waiting, count: 3),
      ),
      'failed items need the person': (
        summarizeBackup(status(waiting: 3, failed: 2, lastRun: ran)),
        const BackupSummary(BackupPillKind.failed, count: 2),
      ),
      'a stop only the person can end needs them': (
        summarizeBackup(
          status(lastRun: ran),
          stopReason: PhotosBackupHold.signInRequired.code,
        ),
        const BackupSummary(BackupPillKind.needsYou),
      ),
      'a full server needs the person': (
        summarizeBackup(
          status(
            phase: PhotosBackupPhase.paused,
            hold: PhotosBackupHold.storageFull,
            waiting: 4,
          ),
        ),
        const BackupSummary(BackupPillKind.needsYou),
      ),
      'a wait for Wi-Fi does not': (
        summarizeBackup(
          status(waiting: 4, lastRun: ran),
          stopReason: PhotosBackupHold.waitingForWifi.code,
        ),
        const BackupSummary(BackupPillKind.waiting, count: 4),
      ),
      'an overdue automatic backup is never called done': (
        summarizeBackup(status(lastRun: ran), overdue: true),
        const BackupSummary(BackupPillKind.overdue),
      ),
      'nor one whose restored server is unchecked': (
        summarizeBackup(status(lastRun: ran), restorePending: true),
        const BackupSummary(BackupPillKind.check),
      ),
      'an unreadable record says so': (
        summarizeBackup(status(phase: PhotosBackupPhase.unreadable)),
        const BackupSummary(BackupPillKind.unreadable),
      ),
    };
    for (final MapEntry(key: name, value: (got, want)) in cases.entries) {
      test(name, () => expect(got, want));
    }

    test('no record on this phone is not set up', () async {
      final folder = await Directory.systemTemp.createTemp('backup-pill');
      addTearDown(() => folder.delete(recursive: true));

      final summary = await readBackupSummary(
        durable: folder,
        scope: const AccountScope(
          server: 'https://home.example.org',
          account: 'sam',
        ),
        openLedger: (_, _) => fail('there is no ledger to open'),
        now: ran,
        running: false,
      );

      expect(summary, const BackupSummary(BackupPillKind.notSetUp));
    });
  });

  group('the pill', () {
    var answer = const BackupSummary(BackupPillKind.backingUp, count: 7);
    var running = false;
    var opened = 0;

    setUp(() {
      answer = const BackupSummary(BackupPillKind.backingUp, count: 7);
      running = false;
      opened = 0;
    });

    // The test font is twice as wide as the app's, hence the wide default.
    Future<void> show(
      WidgetTester tester, {
      double width = 700,
      Listenable? changes,
    }) async {
      tester.view.physicalSize = Size(width, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            appBar: AppBar(
              title: const Text('Library'),
              actions: [
                BackupPill(
                  read: () async => answer,
                  running: () => running,
                  changes: changes,
                  onOpen: () => opened++,
                  now: () => ran.add(const Duration(minutes: 4)),
                ),
              ],
            ),
          ),
        ),
      );
      await tester.pump();
    }

    testWidgets('says what it read and opens Backup', (tester) async {
      await show(tester);

      expect(find.text('Backing up 7'), findsOneWidget);
      await tester.tap(find.byType(BackupPill));
      expect(opened, 1);
      expect(tester.getSize(find.byType(InkWell)).height, greaterThan(47));
    });

    testWidgets('reads again at once when a run starts or ends', (
      tester,
    ) async {
      final changes = ValueNotifier(false);
      addTearDown(changes.dispose);
      await show(tester, changes: changes);
      answer = BackupSummary(BackupPillKind.backedUp, at: ran);

      changes.value = true;
      await tester.pump();
      await tester.pump();

      expect(find.text('Backed up 4 min ago'), findsOneWidget);
    });

    testWidgets('reads again while the app stays open', (tester) async {
      await show(tester);
      answer = BackupSummary(BackupPillKind.backedUp, at: ran);
      await tester.pump(const Duration(seconds: 31));
      await tester.pump();

      expect(find.text('Backed up 4 min ago'), findsOneWidget);
    });

    testWidgets('is a named icon where the words do not fit', (tester) async {
      final semantics = tester.ensureSemantics();
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await show(tester, width: 320);

      expect(find.text('Backing up 7'), findsNothing);
      expect(find.bySemanticsLabel('Backing up 7'), findsOneWidget);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    });
  });

  group('on a 390 dp phone, beside the title and two buttons', () {
    setUpAll(() async {
      TestWidgetsFlutterBinding.ensureInitialized();
      await loadBundledFont();
    });

    final minutes = ran.add(const Duration(minutes: 4));
    final days = ran.add(const Duration(days: 3, hours: 2));
    final cases = <String, (BackupSummary, DateTime, String, String)>{
      'full words that fit': (
        const BackupSummary(BackupPillKind.backingUp, count: 7),
        minutes,
        'Backing up 7',
        'Backing up 7',
      ),
      'a backup of the last day': (
        BackupSummary(BackupPillKind.backedUp, at: ran),
        minutes,
        'Backed up',
        'Backed up 4 min ago',
      ),
      'an older one never looks fresh': (
        BackupSummary(BackupPillKind.backedUp, at: ran),
        days,
        '3 days ago',
        'Backed up Sun, Jul 19 at 12:00 PM',
      ),
      'what needs the person': (
        const BackupSummary(BackupPillKind.needsYou),
        minutes,
        'Needs you',
        'Backup needs you',
      ),
      'a record that cannot be read, whose words just fit': (
        const BackupSummary(BackupPillKind.unreadable),
        minutes,
        'Backup problem',
        'Backup problem',
      ),
    };
    final heights = <double>{};
    for (final MapEntry(key: name, value: (summary, now, shown, spoken))
        in cases.entries) {
      testWidgets(name, (tester) async {
        final semantics = tester.ensureSemantics();
        tester.view.physicalSize = const Size(390, 844);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: Builder(
              builder: (context) => Scaffold(
                appBar: AppBar(
                  title: Text(
                    'Library',
                    style: Theme.of(context).textTheme.displaySmall,
                  ),
                  actions: [
                    BackupPill(
                      read: () async => summary,
                      running: () => false,
                      onOpen: () {},
                      now: () => now,
                    ),
                    const SizedBox.square(dimension: 48),
                    const SizedBox.square(dimension: 56),
                  ],
                ),
              ),
            ),
          ),
        );
        await tester.pump();

        expect(find.text(shown), findsOneWidget);
        expect(find.bySemanticsLabel(spoken), findsOneWidget);
        expect(tester.takeException(), isNull);
        heights.add(
          tester
              .getSize(
                find.descendant(
                  of: find.byType(BackupPill),
                  matching: find.byType(DecoratedBox),
                ),
              )
              .height,
        );
        expect(heights, hasLength(1), reason: 'one height in every case');
        semantics.dispose();
      });
    }

    testWidgets('a record that cannot be read, with larger text', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            appBar: AppBar(
              actions: [
                BackupPill(
                  read: () async =>
                      const BackupSummary(BackupPillKind.unreadable),
                  running: () => false,
                  onOpen: () {},
                ),
              ],
            ),
          ),
        ),
      );
      await tester.pump();

      expect(find.text('Problem'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  });
}
