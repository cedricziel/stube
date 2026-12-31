import 'dart:async';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/photos_backup_page.dart';
import 'package:stube_ui/stube_ui.dart';

final _t0 = DateTime.utc(2026, 3, 1, 10);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  Future<BackupLedger> ledgerWith({
    int failed = 0,
    String account = 'ada',
  }) async {
    final scope = AccountScope(
      server: 'https://home.example',
      account: account,
    );
    final ledger = await BackupLedger.open(NativeDatabase.memory(), scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: scope,
      household: 'h1',
      name: 'Ada Pixel',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [
      for (var i = 0; i < failed; i++)
        ScannedResource(localId: 'IMG_$i', resource: 'photo', modifiedAt: _t0),
    ]);
    for (var i = 0; i < failed; i++) {
      final key = AssetKey(
        deviceId: 'dev-1',
        localId: 'IMG_$i',
        resource: 'photo',
      );
      for (var n = 0; n < BackupLedger.maxAttempts; n++) {
        await ledger.markHashing(key);
        await ledger.recordFailure(key, problem: 'read-failed');
      }
    }
    return ledger;
  }

  BackupEnrolled enrolled(BackupLedger ledger) => BackupEnrolled(
    ledger: ledger,
    deviceId: 'dev-1',
    deviceName: 'Ada Pixel',
  );

  Future<bool> closed(BackupLedger ledger) async {
    try {
      await ledger.devices();
      return false;
    } on LedgerException {
      return true;
    }
  }

  Widget host(Widget page) =>
      MaterialApp(theme: StubeTheme.light(), home: page);

  Widget page(Future<BackupEnrollment> Function() resolve, {Key? key}) =>
      PhotosBackupPage(key: key, resolve: resolve);

  testWidgets('says it is loading, then not set up when nothing is enrolled', (
    tester,
  ) async {
    final gate = Completer<BackupEnrollment>();
    await tester.pumpWidget(host(page(() => gate.future)));

    expect(find.byType(StubeLoading), findsOneWidget);

    gate.complete(const BackupNotEnrolled());
    await tester.pump();

    expect(find.text('Backup is not set up on this phone'), findsOneWidget);
    expect(find.textContaining('up to date'), findsNothing);
    expect(find.textContaining('Failed'), findsNothing);
  });

  testWidgets('a_page_without_backup_speaks_the_apps_language', (tester) async {
    await tester.pumpWidget(
      host(
        StubeLanguageScope(
          language: StubeLanguage.german,
          child: page(() async => const BackupNotEnrolled()),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Sicherung'), findsOneWidget);
    expect(
      find.text('Auf diesem Gerät ist keine Sicherung eingerichtet'),
      findsOneWidget,
    );
    expect(find.text('Noch einmal prüfen'), findsOneWidget);
  });

  testWidgets('not set up offers to look again, and looks again', (
    tester,
  ) async {
    var calls = 0;
    await tester.pumpWidget(
      host(
        page(() async {
          calls++;
          return const BackupNotEnrolled();
        }),
      ),
    );
    await tester.pump();

    await tester.tap(find.byKey(const ValueKey('photos-backup-look-again')));
    await tester.pump();

    expect(calls, 2);
  });

  testWidgets('an enrollment that cannot be told is an error, never success', (
    tester,
  ) async {
    await tester.pumpWidget(
      host(
        page(
          () async => const BackupEnrollmentUnresolved(
            BackupEnrollmentProblem.severalDevices,
          ),
        ),
      ),
    );
    await tester.pump();

    expect(find.byType(StubeMessageBlock), findsOneWidget);
    expect(find.textContaining('couldn’t identify this phone'), findsOneWidget);
    expect(find.textContaining('up to date'), findsNothing);
  });

  testWidgets('a resolver that throws is the same error, not a crash', (
    tester,
  ) async {
    await tester.pumpWidget(host(page(() async => throw StateError('x'))));
    await tester.pump();

    expect(find.byType(StubeMessageBlock), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'an enrolled device shows its own ledger and retries its failures',
    (tester) async {
      late BackupLedger ledger;
      await tester.runAsync(() async => ledger = await ledgerWith(failed: 2));
      await tester.pumpWidget(host(page(() async => enrolled(ledger))));
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();

      expect(find.text('Couldn’t back up · 2'), findsOneWidget);
      expect(find.text('2 items couldn’t be backed up'), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey('photos-backup-retry-failed')),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();

      expect(find.textContaining('Couldn’t back up'), findsNothing);
      expect(find.text('2 items not backed up'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(ledger.close);
    },
  );

  testWidgets('a fresh enrollment that never ran is unknown, not up to date', (
    tester,
  ) async {
    late BackupLedger ledger;
    await tester.runAsync(() async => ledger = await ledgerWith());
    await tester.pumpWidget(host(page(() async => enrolled(ledger))));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await tester.pump();

    expect(find.textContaining('up to date'), findsNothing);
    expect(
      find.text('Still looking through the photos on this phone'),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(ledger.close);
  });

  testWidgets('leaving the page closes the ledger it was given', (
    tester,
  ) async {
    late BackupLedger ledger;
    await tester.runAsync(() async => ledger = await ledgerWith(failed: 1));
    await tester.pumpWidget(host(page(() async => enrolled(ledger))));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await tester.pump();

    await tester.pumpWidget(const SizedBox());

    expect(await tester.runAsync(() => closed(ledger)), isTrue);
  });

  testWidgets(
    'a read that finishes after the page left shows nothing and closes the ledger',
    (tester) async {
      late BackupLedger ledger;
      await tester.runAsync(() async => ledger = await ledgerWith(failed: 1));
      final gate = Completer<BackupEnrollment>();
      await tester.pumpWidget(host(page(() => gate.future)));
      await tester.pumpWidget(const SizedBox());

      gate.complete(enrolled(ledger));
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );

      expect(await tester.runAsync(() => closed(ledger)), isTrue);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'another account is a new page: the old ledger is closed and its late answer is dropped',
    (tester) async {
      late BackupLedger ada;
      late BackupLedger bo;
      await tester.runAsync(() async {
        ada = await ledgerWith(failed: 3);
        bo = await ledgerWith(failed: 1, account: 'bo');
      });
      final late = Completer<BackupEnrollment>();
      await tester.pumpWidget(
        host(page(() => late.future, key: const ValueKey('ada'))),
      );
      await tester.pumpWidget(
        host(page(() async => enrolled(bo), key: const ValueKey('bo'))),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();

      late.complete(enrolled(ada));
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();

      expect(find.text('Couldn’t back up · 1'), findsOneWidget);
      expect(find.text('Couldn’t back up · 3'), findsNothing);
      expect(await tester.runAsync(() => closed(ada)), isTrue);
      expect(await tester.runAsync(() => closed(bo)), isFalse);
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(bo.close);
    },
  );
}
