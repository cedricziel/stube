// The Library's backup pill: what it claims, and how it fits the header.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  final ran = DateTime(2026, 7, 19, 12);
  PhotosBackupStatus status({
    PhotosBackupPhase phase = PhotosBackupPhase.idle,
    PhotosBackupHold? hold,
    int waiting = 0,
    int failed = 0,
    DateTime? lastRun,
  }) => PhotosBackupStatus(
    phase: phase,
    hold: hold,
    waitingCount: waiting,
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
    Future<void> show(WidgetTester tester, {double width = 700}) async {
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

    testWidgets('reads again while the app stays open', (tester) async {
      await show(tester);
      answer = BackupSummary(BackupPillKind.backedUp, at: ran);
      await tester.pump(const Duration(seconds: 31));
      await tester.pump();

      expect(find.text('Backed up 4 min ago'), findsOneWidget);
    });

    testWidgets('takes two lines where one does not fit', (tester) async {
      answer = BackupSummary(BackupPillKind.backedUp, at: ran);
      await show(tester, width: 560);

      expect(find.text('Backed up\n4 min ago'), findsOneWidget);
      expect(tester.takeException(), isNull);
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
}
