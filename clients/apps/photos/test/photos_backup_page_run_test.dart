// The Backup page of one account with its backup composed (mobile-apps 17.1, foreground backup):
// the opt-in setup, "Back up now", the words about leaving the app, and what a person sees when a
// run cannot start. The real page over the real composition, registrar, run start and ledger,
// with the synthetic phone and server of `BackupWorld`. No platform, no prompt, no device.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart'
    show BackupPolicy, CellularUse, NetworkLink;
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/current_household.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/screen_awake.dart';
import 'package:photos/photos_backup_automatic_tile.dart';
import 'package:photos/photos_backup_composition.dart';
import 'package:photos/photos_backup_page.dart';
import 'package:photos/photos_backup_status_screen.dart';
import 'package:photos/photos_pending_continue.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart' show platform, settleOrFail;
import 'support/backup_world.dart';
import 'support/german_screen.dart';

final _setUp = find.byKey(const ValueKey('photos-backup-set-up'));
final _backUpNow = find.byKey(const ValueKey('photos-backup-back-up-now'));
final _confirmContinue = find.byKey(
  const ValueKey('photos-pending-continue-confirm'),
);
final _finishSetup = find.byKey(const ValueKey('photos-backup-finish-setup'));
final _openSettings = find.byKey(const ValueKey('photos-backup-open-settings'));
final _skip = find.byKey(const ValueKey('photos-existing-folder-skip'));
final _asNew = find.byKey(const ValueKey('photos-existing-folder-new'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
final _note = find.byKey(const ValueKey('photos-backup-foreground-note'));

final _staysOn = find.byKey(const ValueKey('photos-backup-screen-stays-on'));

/// What was asked of the phone's screen.
final class _Screen implements ScreenAwake {
  final asked = <bool>[];

  @override
  Future<void> keepOn({required bool on}) async => asked.add(on);
}

/// A backup whose run was refused the sign-in, when told so.
base class _Refused extends PhotosBackup {
  _Refused({
    required super.session,
    required super.directories,
    required super.httpClient,
  }) : super(isCurrent: _always, onAuthenticationFailure: _ignore);

  static bool _always() => true;
  static Future<void> _ignore(Object _) async {}

  RunObserver? _observer;

  /// When set, a press is only counted and ends as the test says.
  Completer<PhotosBackUpNow>? press;
  var presses = 0;

  @override
  Future<PhotosBackUpNow> backUpNow() {
    presses++;
    return press?.future ?? super.backUpNow();
  }

  @override
  void attach(RunObserver? observer) => _observer = observer;

  void end() => _observer?.call(
    const RunProgress(
      runId: 1,
      phase: RunPhase.ended,
      itemsFound: 0,
      itemsTotal: 0,
      itemsDone: 0,
      itemsSkipped: 0,
      itemsFailed: 0,
      itemsWaiting: 0,
      itemsActive: 0,
      bytesDone: 0,
      bytesTotal: null,
      alreadyBackedUp: null,
      stopReason: 'sign-in-required',
    ),
  );
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupWorld w;

  // The world's files are real, so it is made and closed outside the test's fake clock.
  setUp(() => w = BackupWorld());

  Widget pageFor(
    PhotosBackup backup, {
    ScreenAwake? screen,
    Widget? stuckNotice,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: PhotosBackupPage(
      key: ValueKey(w.scope.account),
      resolve: () => resolveBackupEnrollment(
        durable: w.directories.durableFor(
          backupWorldOrigin,
          backupWorldAccount,
        ),
        scope: w.scope,
        openLedger: openExistingBackupLedger,
      ),
      backup: backup,
      screen: screen ?? _Screen(),
      stuckNotice: stuckNotice,
    ),
  );

  Future<void> show(
    WidgetTester tester,
    PhotosBackup backup, {
    Widget? stuckNotice,
  }) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(pageFor(backup, stuckNotice: stuckNotice));
  }

  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(tester, done: done, what: what);

  Future<void> untilShown(WidgetTester tester, Finder finder, String what) =>
      until(tester, () => finder.evaluate().isNotEmpty, what);

  bool setupFileExists() => File(
    '${w.directories.durableFor(backupWorldOrigin, backupWorldAccount).path}'
    '/$backupSetupFileName',
  ).existsSync();

  Future<void> closeWorld(WidgetTester tester) async {
    // The closes wait on the fake clock and on real files, so both move while they run.
    var closed = false;
    final closing = w.closeBackups().whenComplete(() => closed = true);
    await settleOrFail(tester, done: () => closed, what: 'the backup to close');
    await closing;
    await tester.runAsync(w.deleteFolder);
  }

  /// The app died between saving the setup and binding the phone to its folder.
  void interrupt() => File(
    '${w.directories.durableFor(backupWorldOrigin, backupWorldAccount).path}'
    '/$backupLedgerFileName',
  ).deleteSync();

  void pageTest(
    String name,
    Future<void> Function(WidgetTester) body,
  ) => testWidgets(name, (tester) async {
    await tester.runAsync(w.ready);
    try {
      await body(tester);
    } finally {
      // Also after a failed expectation: the page, the run and the folder go.
      await tester.pumpWidget(const SizedBox());
      await closeWorld(tester);
    }
  });

  group('after signing in again', () {
    final button = find.byKey(const ValueKey('photos-backup-sign-in'));

    _Refused refusedBackup() => _Refused(
      session: w.session,
      directories: w.directories,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );

    /// The page paused for the sign-in on [first]. As in the app, signing in gives the same page
    /// the backup of the new sign-in, [next].
    Future<void> paused(
      WidgetTester tester,
      _Refused first, {
      PhotosBackup? next,
      Future<bool> Function()? signIn,
    }) async {
      tester.view.physicalSize = const Size(800, 2400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final bound = ValueNotifier<PhotosBackup>(first);
      addTearDown(bound.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ValueListenableBuilder<PhotosBackup>(
            valueListenable: bound,
            builder: (context, backup, _) => PhotosBackupPage(
              key: ValueKey(w.scope.account),
              resolve: () => resolveBackupEnrollment(
                durable: w.directories.durableFor(
                  backupWorldOrigin,
                  backupWorldAccount,
                ),
                scope: w.scope,
                openLedger: openExistingBackupLedger,
              ),
              backup: backup,
              screen: _Screen(),
              onSignIn:
                  signIn ??
                  () async {
                    bound.value = next!;
                    return true;
                  },
            ),
          ),
        ),
      );
      await untilShown(tester, _backUpNow, 'the status');
      first.end();
      await untilShown(tester, button, 'the sign-in pause');
    }

    pageTest('the run keeps the network rule: the card says it waits for '
        'Wi-Fi, not for a sign-in', (tester) async {
      final refused = refusedBackup();
      final next = w.makeBackup();
      await tester.runAsync(() => w.register(next));
      w.link = NetworkLink.cellular;
      await paused(tester, refused, next: next);

      await tester.tap(button);

      await untilShown(tester, find.text('Waiting for Wi-\u2060Fi'), 'the run');
      expect(button, findsNothing);
      expect(find.textContaining('Sign in'), findsNothing);
      unawaited(refused.close());
    });

    pageTest('a sign-in that fails with an error leaves the button usable', (
      tester,
    ) async {
      await tester.runAsync(() => w.register(w.makeBackup()));
      final refused = refusedBackup();
      await paused(
        tester,
        refused,
        signIn: () async => throw StateError('no browser'),
      );

      await tester.tap(button);
      await tester.pump();

      expect(tester.takeException(), isStateError);
      expect(tester.widget<FilledButton>(button).onPressed, isNotNull);
      unawaited(refused.close());
    });

    pageTest('a press still out on the old sign-in says and changes nothing', (
      tester,
    ) async {
      await tester.runAsync(() => w.register(w.makeBackup()));
      final refused = refusedBackup()..press = Completer();
      final next = refusedBackup()..press = Completer();
      await paused(tester, refused, next: next);

      await tester.tap(_backUpNow);
      await tester.tap(button);
      await until(tester, () => next.presses == 1, 'the run after sign-in');
      refused.press!.completeError(
        const FirstRunRefused(FirstRunRefusal.cancelled),
      );
      await tester.runAsync(pumpEventQueue);
      await tester.pump();

      expect(find.textContaining('stopped when you left'), findsNothing);
      expect(tester.widget<ButtonStyleButton>(_backUpNow).onPressed, isNull);
      expect(next.presses, 1);
      next.press!.complete(PhotosBackUpNow.started);
      unawaited(refused.close());
      unawaited(next.close());
    });

    pageTest('a backup that already goes is not reported to the person who '
        'only signed in', (tester) async {
      final refused = refusedBackup();
      final next = w.makeBackup();
      await tester.runAsync(() => w.register(next));
      await paused(tester, refused, next: next);
      final other = await tester.runAsync(
        () => BackupRun.tryStart(
          backupLockFile(
            w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          ),
        ),
      );

      await tester.tap(button);
      await until(
        tester,
        () => next.launcher.state.result is RunNotStarted && !next.busy,
        'the run that found another one going',
      );
      await tester.pump();

      expect(find.textContaining('Another backup'), findsNothing);

      // A press of their own is still answered.
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.textContaining('Another backup is already running'),
        'the reason',
      );
      await tester.runAsync(other!.finish);
      unawaited(refused.close());
    });
  });

  group('while another backup holds the lock', () {
    pageTest('a press says so instead of doing nothing', (tester) async {
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      final other = await tester.runAsync(
        () => BackupRun.tryStart(
          backupLockFile(
            w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          ),
        ),
      );

      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.textContaining('Another backup is already running'),
        'the reason',
      );

      expect(w.source.opened, isEmpty);
      await tester.runAsync(other!.finish);
    });
  });

  group('while the home server cannot be reached', () {
    final waiting = find.text('Waiting for Stube');
    // The second line under the headline, once nothing goes on by itself.
    final gaveUp = find.text('Press “Back up now” to carry on');
    Future<String?> away() =>
        Future.error(http.ClientException('no route to the server'));

    Future<PhotosBackup> press(
      WidgetTester tester,
      Future<String?> Function() answer,
    ) async {
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      w
        ..askHousehold = answer
        ..sleepGate = Completer<void>();
      await tester.tap(_backUpNow);
      return backup;
    }

    void letTimePass() {
      w.pace = 50;
      final gate = w.sleepGate!;
      w.sleepGate = null;
      gate.complete();
    }

    pageTest('a press waits, says so, and starts by itself', (tester) async {
      final backup = await press(tester, away);
      await untilShown(tester, waiting, 'the wait');

      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNull);
      expect(find.textContaining('household'), findsNothing);
      expect(find.textContaining('because of an error'), findsNothing);
      expect(w.source.opened, isEmpty);

      w.askHousehold = null;
      letTimePass();
      await untilShown(
        tester,
        find.text('All photos and videos backed up'),
        'the run that started by itself',
      );
      expect(w.filed(), ['a.jpg', 'b.jpg']);
      expect(backup.busy, isFalse);
    });

    pageTest('a press during a 502 of a proxy waits and then starts', (
      tester,
    ) async {
      final read = currentHouseholdReader(
        session: w.session,
        httpClient: MockClient(
          (_) async => http.Response('<html>502 Bad Gateway</html>', 502),
        ),
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
      );
      await press(tester, read);
      await untilShown(tester, waiting, 'the wait');
      expect(w.source.opened, isEmpty);

      w.askHousehold = null;
      letTimePass();
      await untilShown(
        tester,
        find.text('All photos and videos backed up'),
        'the run that started by itself',
      );
      expect(w.filed(), ['a.jpg', 'b.jpg']);
    });

    pageTest('a server that never answers is named before it times out', (
      tester,
    ) async {
      var asked = 0;
      final backup = await press(tester, () {
        asked++;
        return Completer<String?>().future;
      });
      await tester.pump(const Duration(seconds: 2));
      expect(waiting, findsNothing);

      await untilShown(tester, waiting, 'the wait');

      expect(asked, 1);

      letTimePass();
      // The first question gives up on the fake clock, which `until` moves only a frame at a
      // time: pass its patience at once, so that the real wait covers only the work after it.
      await tester.pump(BackupRunStart.answerWithin);
      await until(tester, () => asked > 1, 'the question to be asked again');
      expect(waiting, findsOneWidget);

      backup.stop();
      await until(tester, () => !backup.busy, 'the press to be over');
    });

    pageTest('after 10 minutes the press is over and says what to do', (
      tester,
    ) async {
      final before = w.now;
      final backup = await press(tester, away);
      await untilShown(tester, waiting, 'the wait');
      letTimePass();
      await untilShown(tester, gaveUp, 'the end of the wait');

      expect(
        w.now.difference(before),
        greaterThanOrEqualTo(const Duration(minutes: 10)),
      );
      expect(backup.busy, isFalse);
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNotNull);
      expect(w.source.opened, isEmpty);

      w.askHousehold = null;
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.text('All photos and videos backed up'),
        'the next press',
      );
    });

    pageTest('leaving the app ends the wait and nothing starts later', (
      tester,
    ) async {
      final backup = await press(tester, away);
      await untilShown(tester, waiting, 'the wait');

      backup.stop();
      await untilShown(
        tester,
        find.textContaining('stopped when you left Stube Photos'),
        'the reason',
      );
      w.askHousehold = null;
      letTimePass();
      await tester.pump(const Duration(seconds: 5));

      expect(waiting, findsNothing);
      expect(backup.busy, isFalse);
      expect(w.source.opened, isEmpty);
    });

    pageTest('the page opened again still shows the wait and its end', (
      tester,
    ) async {
      final backup = await press(tester, away);
      await untilShown(tester, waiting, 'the wait');
      await tester.pumpWidget(const SizedBox());

      await show(tester, backup);
      await untilShown(tester, waiting, 'the wait again');
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNull);

      letTimePass();
      await untilShown(tester, gaveUp, 'the end of the wait');
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNotNull);
    });

    pageTest('a phone without a network says that instead', (tester) async {
      w.link = NetworkLink.none;
      final backup = await press(tester, away);
      await untilShown(
        tester,
        find.text('Waiting for a connection'),
        'the wait',
      );

      expect(waiting, findsNothing);
      w.link = NetworkLink.wifi;
      letTimePass();
      await untilShown(tester, gaveUp, 'the server named in the end');
      expect(backup.busy, isFalse);
    });

    pageTest('a server that answers without a household is not waited for', (
      tester,
    ) async {
      await press(tester, () async => null);

      await untilShown(
        tester,
        find.textContaining('Your household changed'),
        'the reason',
      );
      expect(waiting, findsNothing);
    });
  });

  group('backup settings', () {
    pageTest('a set-up phone changes what it backs up', (tester) async {
      w.source.members = {
        'camera': {'a'},
      };
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');

      await untilShown(tester, find.text('Selected folders'), 'the folders');
      await tester.ensureVisible(find.text('Selected folders'));
      await tester.tap(find.text('Selected folders'));
      await untilShown(tester, find.text('camera'), 'the albums');
      await tester.ensureVisible(find.text('camera'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('camera'));
      await tester.pump();
      // The switches are off while the choice is being saved.
      await until(
        tester,
        () => find
            .byType(SwitchListTile)
            .evaluate()
            .every((e) => (e.widget as SwitchListTile).onChanged != null),
        'the save',
      );

      final setup = await tester.runAsync(
        () => readBackupSetup(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
        ),
      );
      expect(setup!.albums, {'camera'});
    });
  });

  group('the fixed lower part', () {
    pageTest('holds the buttons, and the rest scrolls with the page', (
      tester,
    ) async {
      final backup = w.makeBackup(offerAutomatic: true);
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');

      for (final moved in [
        find.byType(AutomaticBackupSwitchTile, skipOffstage: false),
        find.byKey(
          const ValueKey('photos-backup-foreground-note'),
          skipOffstage: false,
        ),
      ]) {
        expect(
          find.ancestor(of: moved, matching: find.byType(CustomScrollView)),
          findsOneWidget,
        );
      }
    });
  });

  group('the stuck notice switch', () {
    pageTest('is offered only while automatic backup is on', (tester) async {
      final backup = w.makeBackup(offerAutomatic: true);
      await tester.runAsync(() => w.register(backup, automatic: null));
      await show(
        tester,
        backup,
        stuckNotice: const Text('stuck', key: ValueKey('stuck')),
      );
      await untilShown(tester, _backUpNow, 'the status');
      final offered = find.byKey(const ValueKey('stuck'), skipOffstage: false);
      final automatic = find.descendant(
        of: find.byType(AutomaticBackupSwitchTile),
        matching: find.byType(SwitchListTile),
      );
      bool ready() =>
          automatic.evaluate().isNotEmpty &&
          tester.widget<SwitchListTile>(automatic).onChanged != null;
      await until(tester, ready, 'the switch');
      expect(offered, findsNothing);

      await tester.tap(automatic);
      await untilShown(tester, offered, 'the notice switch');

      await until(tester, ready, 'the choice to be saved');
      await tester.tap(automatic);
      await until(tester, () => offered.evaluate().isEmpty, 'it to go');
    });
  });

  group('backup turned off', () {
    pageTest('offers no run and no automatic switch', (tester) async {
      final backup = w.makeBackup(offerAutomatic: true);
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      expect(find.byType(AutomaticBackupSwitchTile), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(
        () => writeBackupOff(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
          off: true,
        ),
      );

      await show(tester, backup);
      await untilShown(
        tester,
        find.textContaining('Backup is off'),
        'the words',
      );
      expect(_backUpNow, findsNothing);
      expect(find.byType(AutomaticBackupSwitchTile), findsNothing);
      // Nothing can be started, so nothing is said about what leaving does to a start.
      expect(
        find.byKey(const ValueKey('photos-backup-foreground-note')),
        findsNothing,
      );
    });
  });

  group('a backup from a day on', () {
    pageTest('never claims that older items are backed up', (tester) async {
      final backup = w.makeBackup();
      // The items are taken now, so the day has to lie ahead of every run of this test.
      await tester.runAsync(() => w.register(backup, since: DateTime(2200)));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.text('Up to date from 1 Jan 2200'),
        'the finished run',
      );

      expect(find.text('All photos and videos backed up'), findsNothing);
      expect(w.filed(), isEmpty);
    });
  });

  group('mobile data', () {
    final use = find.byKey(const ValueKey('photos-backup-use-mobile-data'));

    Future<BackupPolicy?> saved(WidgetTester tester) async {
      BackupPolicy? policy;
      await tester.runAsync(() async {
        policy = await savedBackupPolicy(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
        );
      });
      return policy;
    }

    /// A run the person started on Wi-Fi, which goes away while a new photo and a new video
    /// are being read, so it waits with them still to send.
    Future<void> waiting(WidgetTester tester) async {
      w.source.items = [
        ...w.source.items,
        backupWorldPhoto('c'),
        LibraryAsset(
          localId: 'v',
          kind: LibraryKind.video,
          originalName: 'v.mp4',
          modifiedAt: DateTime(2027, 1, 1),
          takenAt: DateTime(2027, 1, 1),
        ),
      ];
      // The server has their content, so an item that may go is filed at once.
      w.files.claimed
        ..add(backupWorldHash('c'))
        ..add(backupWorldHash('v'));
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      w.source
        ..hold = Completer<void>()
        ..reached = Completer<void>();
      // The run sits out the missing Wi-Fi until the test lets its wait pass.
      w.sleepGate = Completer<void>();
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await until(tester, () => w.source.reached!.isCompleted, 'a read');
      w.link = NetworkLink.cellular;
      w.source.hold!.complete();
      w.source.hold = null;
      await untilShown(tester, use, 'the offer of mobile data');
      await tester.ensureVisible(use);
      await tester.pump();
    }

    pageTest('a_press_on_mobile_data_offers_it_and_confirming_sends', (
      tester,
    ) async {
      w.source.items = [...w.source.items, backupWorldPhoto('c')];
      w.files.claimed.add(backupWorldHash('c'));
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      // No Wi-Fi from the start and no automatic backup: the run ends at once.
      w.link = NetworkLink.cellular;
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(tester, use, 'the offer of mobile data');
      await tester.ensureVisible(use);
      await tester.pump();

      await tester.tap(use);
      await untilShown(tester, find.byType(AlertDialog), 'the question');
      await tester.tap(find.widgetWithText(FilledButton, 'Use mobile data'));
      await until(
        tester,
        () => w.filed().contains('c.jpg'),
        'the new photo to be sent',
      );

      expect((await saved(tester))?.cellular, CellularUse.photos);
    });

    pageTest('use_mobile_data_changes_nothing_on_cancel', (tester) async {
      await waiting(tester);
      final before = w.filed();

      await tester.tap(use);
      await untilShown(tester, find.byType(AlertDialog), 'the question');
      expect(
        find.textContaining(RegExp('photos? (is|are) waiting')),
        findsOneWidget,
      );
      expect(find.textContaining('Videos keep waiting'), findsOneWidget);
      await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
      await tester.pumpAndSettle();

      expect((await saved(tester))?.cellular, CellularUse.never);
      expect(w.filed(), before);
      expect(use, findsOneWidget);
      w.sleepGate!.complete();
    });

    pageTest('videos_stay_waiting_after_mobile_data_is_confirmed', (
      tester,
    ) async {
      await waiting(tester);

      await tester.tap(use);
      await untilShown(tester, find.byType(AlertDialog), 'the question');
      await tester.tap(find.widgetWithText(FilledButton, 'Use mobile data'));
      // The wait passes only once the rule is saved, as it would in real time.
      for (var turn = 0; turn < 200; turn++) {
        if ((await saved(tester))?.cellular == CellularUse.photos) break;
        await tester.pump(const Duration(milliseconds: 20));
      }
      expect((await saved(tester))?.cellular, CellularUse.photos);
      w.sleepGate!.complete();
      await until(
        tester,
        () => w.filed().contains('c.jpg'),
        'the new photo to be sent',
      );

      expect((await saved(tester))?.cellular, CellularUse.photos);
      expect(w.filed(), isNot(contains('v.mp4')));
      expect(w.source.opened, isNot(contains('v')));
      expect(use, findsNothing);
    });
  });

  group('only some photos may be read', () {
    pageTest('says so after the run, on an iPhone and on Android', (
      tester,
    ) async {
      w.source.level = LibraryAccess.limited;
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.text('The 2 items you selected are backed up'),
        'the finished run with its count',
      );

      expect(find.text('Your other photos are not backed up.'), findsOneWidget);
      expect(find.text('All photos and videos backed up'), findsNothing);
    });
  });

  pageTest(
    'videos turned on are not called backed up before they are counted',
    (tester) async {
      w.source.items = [
        ...w.source.items,
        LibraryAsset(
          localId: 'v',
          kind: LibraryKind.video,
          originalName: 'v.mp4',
          modifiedAt: DateTime(2027, 1, 1),
          takenAt: DateTime(2027, 1, 1),
        ),
      ];
      final backup = w.makeBackup();
      await tester.runAsync(() async {
        await w.register(backup);
        await writeBackupRules(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
          cellular: CellularUse.never,
          onlyWhileCharging: false,
          includeVideos: false,
        );
      });
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      final include = find.widgetWithText(SwitchListTile, 'Include videos');
      await untilShown(
        tester,
        find.textContaining('Videos aren’t included'),
        'the finished run',
      );
      await tester.ensureVisible(include);
      await tester.pumpAndSettle();

      await tester.tap(include);
      // Every frame until the video is sent or counted as open: none may claim everything.
      for (var turn = 0; turn < 400 && !w.filed().contains('v.mp4'); turn++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
        await tester.pump();
        if (w.filed().contains('v.mp4')) {
          break;
        }
        expect(
          find.text('All photos and videos backed up'),
          findsNothing,
          reason: 'turn $turn',
        );
        // Nor that the last backup, which left videos out, took everything.
        expect(
          find.textContaining('Everything was'),
          findsNothing,
          reason: 'turn $turn',
        );
      }
    },
  );

  group('what the last run did not see', () {
    LibraryAsset newPhoto(String id) => LibraryAsset(
      localId: id,
      kind: LibraryKind.photo,
      originalName: '$id.jpg',
      modifiedAt: DateTime(2027, 2, 1),
      takenAt: DateTime(2027, 2, 1),
    );

    /// A finished backup, the page left, [change], and the page opened again.
    Future<void> backUpThen(
      WidgetTester tester,
      String backedUp,
      void Function() change,
    ) async {
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(tester, find.text(backedUp), 'the finished run');
      await tester.pumpWidget(const SizedBox());
      change();
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status again');
    }

    pageTest('new photos are counted, not called up to date', (tester) async {
      await backUpThen(tester, 'All photos and videos backed up', () {
        w.source.items = [...w.source.items, newPhoto('c'), newPhoto('d')];
      });

      await untilShown(
        tester,
        find.text('2 items are not backed up yet. Press “Back up now”.'),
        'the count of new items',
      );
      expect(find.text('All photos and videos backed up'), findsNothing);
    });

    pageTest('a waiting item deleted from the phone leaves the list', (
      tester,
    ) async {
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      final own = w.source.items;
      w.source
        ..items = [...own, newPhoto('broken')]
        ..unreadable.add('broken');
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(tester, find.text('Waiting · 1'), 'the waiting item');
      await until(tester, () => !backup.busy, 'the run to end');
      await tester.pumpWidget(const SizedBox());

      w.source.items = own;
      await show(tester, backup);

      await untilShown(
        tester,
        find.text('All photos and videos backed up'),
        'the status without the deleted item',
      );
      expect(find.text('Waiting · 1'), findsNothing);
      expect(backup.busy, isFalse, reason: 'no backup was needed for it');
    });

    pageTest('access widened from a selection is counted', (tester) async {
      final all = w.source.items;
      w.source
        ..level = LibraryAccess.limited
        ..items = all.sublist(0, 1);
      await backUpThen(tester, 'The item you selected is backed up', () {
        w.source
          ..level = LibraryAccess.full
          ..items = all;
      });

      await untilShown(
        tester,
        find.text('1 item is not backed up yet. Press “Back up now”.'),
        'the count of what can now be read',
      );
    });

    /// A finished backup, then the screen opened again with its count held.
    Future<Completer<void>> reopenWhileCounting(
      WidgetTester tester,
      PhotosBackup backup,
    ) async {
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.text('All photos and videos backed up'),
        'the finished run',
      );
      await tester.pumpWidget(const SizedBox());
      w.source.items = [...w.source.items, newPhoto('c')];
      final gate = w.source.enumerationGate = Completer<void>();
      await show(tester, backup);
      await untilShown(
        tester,
        find.text('Checking for photos that aren’t backed up yet…'),
        'the words that stand while counting',
      );
      await until(
        tester,
        () => w.source.enumerationGate == null,
        'the count to read the library',
      );
      expect(find.textContaining('at the last backup'), findsNothing);
      return gate;
    }

    pageTest('the first open after a restart claims nothing until counted', (
      tester,
    ) async {
      // The last backup left videos out; they were turned on before the app ended.
      final first = w.makeBackup();
      final folder = w.directories.durableFor(
        backupWorldOrigin,
        backupWorldAccount,
      );
      Future<void> videos({required bool included}) => writeBackupRules(
        folder,
        w.scope,
        cellular: CellularUse.never,
        onlyWhileCharging: false,
        includeVideos: included,
      );
      await tester.runAsync(() async {
        await w.register(first);
        await videos(included: false);
      });
      await show(tester, first);
      await untilShown(tester, _backUpNow, 'the status');
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.textContaining('Videos aren’t included'),
        'the finished run',
      );
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(() => videos(included: true));
      final gate = w.source.enumerationGate = Completer<void>();

      await show(tester, w.makeBackup());
      await untilShown(
        tester,
        find.text('Checking for photos that aren’t backed up yet…'),
        'the count',
      );

      expect(find.textContaining('at the last backup'), findsNothing);
      expect(find.text('All photos and videos backed up'), findsNothing);
      gate.complete();
    });

    pageTest('leaving the screen ends the count', (tester) async {
      final gate = await reopenWhileCounting(tester, w.makeBackup());

      await tester.pumpWidget(const SizedBox());
      gate.complete();
      await until(tester, () => w.source.active == 0, 'the count to end');

      expect(w.source.handedAfterGate, 1);
    });

    pageTest('a run that starts ends the count', (tester) async {
      final gate = await reopenWhileCounting(tester, w.makeBackup());

      final backup = tester
          .widget<PhotosBackupPage>(find.byType(PhotosBackupPage))
          .backup!;
      await tester.tap(_backUpNow);
      gate.complete();
      // This server does not file a photo it was not given at the start, so it fails.
      await untilShown(
        tester,
        find.text('1 item couldn’t be backed up'),
        'the run that took the new photo',
      );
      await until(tester, () => !backup.busy, 'the run to end');

      // It is listed once, not a second time as never looked at.
      expect(find.textContaining('not backed up yet'), findsNothing);

      expect(w.source.handedAfterGate, 1);
    });

    pageTest('a phone that cannot be read through vouches for nothing new', (
      tester,
    ) async {
      await backUpThen(tester, 'All photos and videos backed up', () {
        w.source.enumerationFails = true;
      });

      await untilShown(tester, _backUpNow, 'the page');
      await untilShown(
        tester,
        find.text('Nothing waiting to back up'),
        'the careful words once the count gave up',
      );
    });
  });

  group('access that cannot be told or is gone', () {
    for (final (name, lose) in <(String, void Function(BackupWorld))>[
      ('a failed read', (w) => w.source.accessFails = true),
      ('revoked access', (w) => w.source.level = LibraryAccess.denied),
    ]) {
      pageTest('$name never reads as up to date', (tester) async {
        final backup = w.makeBackup();
        await tester.runAsync(() => w.register(backup));
        await show(tester, backup);
        await untilShown(tester, _backUpNow, 'the status');
        await tester.tap(_backUpNow);
        await untilShown(
          tester,
          find.text('All photos and videos backed up'),
          'the finished run',
        );
        await tester.pumpWidget(const SizedBox());
        lose(w);
        await show(tester, backup);
        await untilShown(
          tester,
          find.text('Nothing waiting to back up'),
          'the words once the count gave up',
        );

        expect(find.text('All photos and videos backed up'), findsNothing);
      });
    }
  });

  group('leaving the app during a run', () {
    final left = find.textContaining('stopped when you left Stube Photos');

    Future<PhotosBackup> leave(
      WidgetTester tester, {
      bool automatic = false,
    }) async {
      if (automatic) platform(TargetPlatform.iOS);
      final backup = w.makeBackup(offerAutomatic: automatic);
      await tester.runAsync(() async {
        await w.register(backup);
        if (automatic) await backup.automatic!.switchFile.write(on: true);
      });
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      final read = w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await tester.tap(_backUpNow);
      await until(tester, () => w.source.reached!.isCompleted, 'the run');
      expect(left, findsNothing);
      backup.stop();
      read.complete();
      await until(tester, () => !backup.busy, 'the run to end');
      return backup;
    }

    pageTest('says afterwards that it stopped, until the next press', (
      tester,
    ) async {
      platform(TargetPlatform.iOS);
      await leave(tester);
      expect(left, findsOneWidget);

      w.source.hold = null;
      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.text('All photos and videos backed up'),
        'the run',
      );
      expect(left, findsNothing);
    });

    pageTest('says so also when Backup is opened only later', (tester) async {
      platform(TargetPlatform.iOS);
      final backup = await leave(tester);
      await tester.pumpWidget(const SizedBox());

      await show(tester, backup);
      await untilShown(tester, left, 'the words');
    });

    pageTest('an iPhone whose system agrees to hold the run says it goes on', (
      tester,
    ) async {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        const MethodChannel('dev.stube.photos/run'),
        (call) async => call.method == 'hold' ? true : null,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          const MethodChannel('dev.stube.photos/run'),
          null,
        ),
      );
      platform(TargetPlatform.iOS);
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      expect(
        find.textContaining(
          'stops when you leave Stube Photos or the screen locks',
        ),
        findsOneWidget,
        reason: 'until the system has said yes',
      );
      final read = w.source.hold = Completer<void>();

      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.textContaining('goes on when you leave Stube Photos'),
        'the words of a held run',
      );

      expect(find.textContaining('stops when you leave'), findsNothing);
      read.complete();
      await until(tester, () => !backup.busy, 'the run to end');
    });

    group('with automatic backup offered', () {
      final byItself = find.textContaining(
        'New photos are backed up by themselves',
      );
      final stops = find.textContaining('stops when you leave Stube Photos');
      final automatic = find.descendant(
        of: find.byType(AutomaticBackupSwitchTile),
        matching: find.byType(SwitchListTile),
      );

      Future<PhotosBackup> open(
        WidgetTester tester,
        TargetPlatform phone,
      ) async {
        platform(phone);
        final backup = w.makeBackup(offerAutomatic: true);
        await tester.runAsync(() => w.register(backup, automatic: null));
        await show(tester, backup);
        await untilShown(tester, _backUpNow, 'the status');
        await until(
          tester,
          () =>
              automatic.evaluate().isNotEmpty &&
              tester.widget<SwitchListTile>(automatic).onChanged != null,
          'the switch',
        );
        return backup;
      }

      pageTest('an iPhone says what leaving does as the switch is flipped', (
        tester,
      ) async {
        await open(tester, TargetPlatform.iOS);
        expect(stops, findsOneWidget);
        expect(byItself, findsNothing);

        await tester.tap(automatic);
        await untilShown(tester, byItself, 'the words for on');
        expect(stops, findsNothing);
        PhotosBackupStatusScreen screen() =>
            tester.widget(find.byType(PhotosBackupStatusScreen));
        expect(screen().automatic, isTrue);

        await until(
          tester,
          () => tester.widget<SwitchListTile>(automatic).onChanged != null,
          'the choice to be saved',
        );
        await tester.tap(automatic);
        await untilShown(tester, stops, 'the words for off');
        expect(byItself, findsNothing);
        expect(screen().automatic, isFalse);
      });

      pageTest('a saved choice counts when the page opens', (tester) async {
        platform(TargetPlatform.iOS);
        final backup = w.makeBackup(offerAutomatic: true);
        await tester.runAsync(() async {
          await w.register(backup);
          await backup.automatic!.switchFile.write(on: true);
        });
        await show(tester, backup);

        await untilShown(tester, byItself, 'the words for on');
      });

      pageTest('a phone that refuses the schedule says so at a later opening', (
        tester,
      ) async {
        platform(TargetPlatform.iOS);
        await tester.runAsync(() async {
          final first = w.makeBackup(offerAutomatic: true);
          await w.register(first);
          await first.automatic!.switchFile.write(on: true);
          await first.close();
        });
        // Another start of the app, which knows nothing of what was refused before.
        final backup = w.makeBackup(offerAutomatic: true);
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          const MethodChannel('test/background_tasks'),
          (_) async => throw PlatformException(code: 'schedule_refused'),
        );
        await show(tester, backup);

        await untilShown(
          tester,
          find.textContaining('couldn’t schedule automatic backup'),
          'the refusal',
        );
      });

      pageTest(
        'with Background App Refresh off, Backup leads to the settings',
        (tester) async {
          platform(TargetPlatform.iOS);
          final backup = w.makeBackup(offerAutomatic: true);
          await tester.runAsync(() => w.register(backup, automatic: null));
          await tester.runAsync(
            () => backup.automatic!.switchFile.write(on: true),
          );
          tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            const MethodChannel('test/background_tasks'),
            (call) async => call.method == 'refreshStatus'
                ? 'denied'
                : throw PlatformException(code: 'schedule_refused'),
          );
          await show(tester, backup);

          await untilShown(
            tester,
            find.textContaining('Background App Refresh is off'),
            'the cause',
          );
          await tester.tap(find.widgetWithText(TextButton, 'Open Settings'));
          await until(tester, () => w.settings.opened == 1, 'the settings');
        },
      );

      pageTest('a run that was left goes on by itself on an iPhone', (
        tester,
      ) async {
        await leave(tester, automatic: true);

        await untilShown(
          tester,
          find.textContaining('The rest is backed up by itself'),
          'the words',
        );
        expect(left, findsOneWidget);
      });

      pageTest('Android says that a started one goes on, with the switch on', (
        tester,
      ) async {
        final backup = await open(tester, TargetPlatform.android);
        final goesOn = find.textContaining(
          'goes on when you leave Stube Photos',
        );
        expect(goesOn, findsOneWidget);
        expect(byItself, findsNothing);

        await tester.tap(automatic);
        await untilShown(tester, byItself, 'the words for on');
        expect(goesOn, findsOneWidget);

        // No channel answers here, as on a phone that refuses to hold a run.
        final read = w.source.hold = Completer<void>();
        await tester.tap(_backUpNow);
        await untilShown(
          tester,
          find.textContaining(
            'your phone stops it when you leave Stube Photos',
          ),
          'the words for a phone that refuses',
        );
        expect(byItself, findsOneWidget);
        expect(goesOn, findsNothing);
        read.complete();
        await until(tester, () => !backup.busy, 'the run to end');
      });
    });

    pageTest('an Android phone that will not keep it going says so', (
      tester,
    ) async {
      // No channel answers here, as on a phone that refuses.
      platform(TargetPlatform.android);
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      expect(find.textContaining('goes on when you leave'), findsOneWidget);
      final read = w.source.hold = Completer<void>();

      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.textContaining('Keep the app open until it is done'),
        'the other words',
      );

      expect(find.textContaining('goes on when you leave'), findsNothing);
      read.complete();
      await until(tester, () => !backup.busy, 'the run to end');
    });
  });

  group('what to back up changes during a run', () {
    Future<void> change(WidgetTester tester, {required bool automatic}) async {
      final backup = w.makeBackup(offerAutomatic: automatic);
      await tester.runAsync(() async {
        await w.register(backup);
        if (automatic) await backup.automatic!.switchFile.write(on: true);
      });
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      final read = w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await tester.tap(_backUpNow);
      await until(tester, () => w.source.reached!.isCompleted, 'the run');
      await tester.runAsync(
        () => writeAlbumChoice(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
          w.scope,
          {'other'},
        ),
      );
      read.complete();
      await until(tester, () => !backup.busy, 'the run to end');

      final changed = find.textContaining('what to back up changed');
      await untilShown(tester, changed, 'the words');
      expect(find.textContaining('left Stube Photos'), findsNothing);
      expect(
        find.textContaining(
          automatic
              ? 'changed. The rest is backed up by itself'
              : 'changed. Press “Back up now” to carry on',
        ),
        findsOneWidget,
      );

      w.source.hold = null;
      await tester.tap(_backUpNow);
      await untilShown(tester, _backUpNow, 'the next run');
      await until(tester, () => !backup.busy, 'that run to end');
      expect(changed, findsNothing);
    }

    pageTest(
      'says so, and not that Photos was left',
      (tester) => change(tester, automatic: false),
    );

    pageTest(
      'says that the rest goes by itself, with the switch on',
      (tester) => change(tester, automatic: true),
    );
  });

  group('a rule changed in the settings during a run', () {
    pageTest('that cannot start again does not say Photos was left', (
      tester,
    ) async {
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'the status');
      final read = w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await tester.tap(_backUpNow);
      await until(tester, () => w.source.reached!.isCompleted, 'the run');

      await untilShown(tester, find.text('Only while charging'), 'the rules');
      await tester.ensureVisible(find.text('Only while charging'));
      await tester.pump();
      // Nothing can start once the run has ended.
      w.household = 'stube:core:household:01a26f42-0000-7000-8000-000000000000';
      await tester.tap(find.text('Only while charging'));
      await tester.pump();
      read.complete();
      await until(tester, () => !backup.busy, 'the run to end');

      await untilShown(
        tester,
        find.textContaining('what to back up changed'),
        'the words',
      );
      expect(find.textContaining('left Stube Photos'), findsNothing);
    });
  });

  group('backup turned off during a run', () {
    // Both ways the run can end: by the stop, or by reading "off" before the stop arrives.
    for (final readsFirst in [false, true]) {
      pageTest('says nothing about how it ended ($readsFirst)', (tester) async {
        final backup = w.makeBackup();
        await tester.runAsync(() => w.register(backup));
        await show(tester, backup);
        await untilShown(tester, _backUpNow, 'the status');
        final read = w.source.hold = Completer<void>();
        w.source.reached = Completer<void>();
        await tester.tap(_backUpNow);
        await until(tester, () => w.source.reached!.isCompleted, 'the run');
        final durable = w.directories.durableFor(
          backupWorldOrigin,
          backupWorldAccount,
        );
        if (readsFirst) {
          await tester.runAsync(
            () => writeBackupOff(durable, w.scope, off: true),
          );
          read.complete();
          await until(tester, () => !backup.busy, 'the run to end');
        }
        await tester.tap(find.byKey(const ValueKey('photos-backup-settings')));
        if (readsFirst) {
          await untilShown(tester, find.text('Turn backup on'), 'the settings');
          await tester.tap(find.text('Turn backup on'));
          await untilShown(tester, find.text('Turn off backup'), 'on again');
        }
        await untilShown(tester, find.text('Turn off backup'), 'the settings');
        await tester.tap(find.text('Turn off backup'));
        await untilShown(tester, find.text('Turn off'), 'the question');
        await tester.tap(find.text('Turn off'));
        if (!readsFirst) read.complete();
        await untilShown(tester, find.text('Turn backup on'), 'off');
        await until(tester, () => !backup.busy, 'the run to end');
        await tester.pageBack();

        await untilShown(
          tester,
          find.textContaining('Backup is off'),
          'the words',
        );
        expect(find.textContaining('left Stube Photos'), findsNothing);
        expect(find.textContaining('what to back up changed'), findsNothing);
      });
    }
  });

  group('the screen stays on', () {
    pageTest('only while a run goes, on Android, and says so', (tester) async {
      final screen = _Screen();
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      tester.view.physicalSize = const Size(800, 2400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(pageFor(backup, screen: screen));
      await untilShown(tester, _backUpNow, 'the status');
      expect(screen.asked, isEmpty);
      expect(_staysOn, findsNothing);
      final read = w.source.hold = Completer<void>();

      await tester.tap(_backUpNow);
      await untilShown(tester, _staysOn, 'the run');
      expect(screen.asked, [true]);

      read.complete();
      await until(tester, () => !backup.busy, 'the run to end');
      await tester.pump();
      await tester.pump();

      expect(screen.asked, [true, false]);
      expect(_staysOn, findsNothing);
    });

    pageTest('and is released when the page is left', (tester) async {
      final screen = _Screen();
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await tester.pumpWidget(pageFor(backup, screen: screen));
      await untilShown(tester, _backUpNow, 'the status');
      final read = w.source.hold = Completer<void>();
      await tester.tap(_backUpNow);
      await untilShown(tester, _staysOn, 'the run');

      await tester.pumpWidget(const SizedBox());

      expect(screen.asked, [true, false]);
      read.complete();
    });
  });

  group('not set up', () {
    pageTest('on an iPhone says that leaving Photos stops a backup', (
      tester,
    ) async {
      platform(TargetPlatform.iOS);
      await show(tester, w.makeBackup());
      await untilShown(
        tester,
        find.textContaining(
          'stops when you leave Stube Photos or the screen locks',
        ),
        'the words',
      );
    });

    pageTest('offers the opt-in, says what leaving Photos does, '
        'and has read, asked and written nothing', (tester) async {
      final backup = w.makeBackup();
      await show(tester, backup);
      await untilShown(tester, _setUp, 'the opt-in');

      expect(
        find.textContaining('goes on when you leave Stube Photos'),
        findsOneWidget,
      );
      expect(find.text('Set up backup'), findsOneWidget);
      expect(_backUpNow, findsNothing);
      expect(w.source.enumerations, 0);
      expect(w.requester.requests, 0);
      expect(setupFileExists(), isFalse);
    });

    pageTest('the_first_setup_opens_in_german', (tester) async {
      await tester.pumpWidget(
        StubeLanguageScope(
          language: StubeLanguage.german,
          child: pageFor(w.makeBackup()),
        ),
      );
      await untilShown(tester, _setUp, 'the opt-in');

      await tester.tap(_setUp);
      await untilShown(tester, _skip, 'the explanation');
      await tester.pumpAndSettle();

      expect(find.text('Sicherung einrichten'), findsOneWidget);
      expectGerman(tester);
    });

    pageTest('skipping the setup leaves everything as it was', (tester) async {
      final backup = w.makeBackup();
      await show(tester, backup);
      await untilShown(tester, _setUp, 'the opt-in');

      await tester.tap(_setUp);
      await untilShown(tester, _skip, 'the explanation');
      await tester.tap(_skip);
      await untilShown(tester, _setUp, 'the page again');

      expect(w.source.enumerations, 0);
      expect(w.requester.requests, 0);
      expect(setupFileExists(), isFalse);
      expect(w.filed(), isEmpty);
    });

    pageTest('confirming the setup registers, backs up and then offers '
        'Back up now', (tester) async {
      final backup = w.makeBackup();
      await show(tester, backup);
      await untilShown(tester, _setUp, 'the opt-in');

      await tester.tap(_setUp);
      await untilShown(tester, _asNew, 'the choice of a new device');
      await tester.tap(_asNew);
      await untilShown(tester, _submit, 'the setup form');
      await tester.tap(_submit);
      await until(tester, () => w.filed().length == 2, 'the first backup');
      await untilShown(tester, _backUpNow, 'Back up now');

      expect(w.filed(), ['a.jpg', 'b.jpg']);
      expect(_note, findsOneWidget);
      expect(_setUp, findsNothing);
    });

    pageTest('a saved setup that was not finished is finished, not '
        'replaced', (tester) async {
      await tester.runAsync(w.pendContinue);
      interrupt();
      final backup = w.makeBackup();
      await show(tester, backup);
      await untilShown(tester, _finishSetup, 'Finish setup');

      expect(_backUpNow, findsNothing);
      expect(
        find.textContaining('goes on when you leave Stube Photos'),
        findsOneWidget,
      );
      await tester.tap(_finishSetup);
      await untilShown(
        tester,
        find.byType(PhotosPendingContinue),
        'the saved setup',
      );

      expect(w.filed(), isEmpty, reason: 'nothing starts before consent');
    });

    pageTest('an interrupted setup takes one confirmation and shows no '
        'folder id', (tester) async {
      await tester.runAsync(w.pendContinue);
      interrupt();
      final backup = w.makeBackup();
      await show(tester, backup);
      await untilShown(tester, _finishSetup, 'Finish setup');
      await tester.tap(_finishSetup);
      await untilShown(tester, _confirmContinue, 'the saved setup');
      expect(find.textContaining('stube:files'), findsNothing);

      await tester.tap(_confirmContinue);
      await until(tester, () => w.filed().length == 2, 'the backup');
      await untilShown(tester, _backUpNow, 'the status');
    });
  });

  group('a continued backup', () {
    Future<void> runToItsEnd(WidgetTester tester, PhotosBackup backup) async {
      await untilShown(tester, _backUpNow, 'Back up now');
      expect(_finishSetup, findsNothing);
      await tester.tap(_backUpNow);
      await tester.pump();
      await until(tester, () => !backup.busy, 'the run to end');
      await tester.pumpAndSettle();
    }

    pageTest('with an item that never reads says Back up now, also after a '
        'restart, and files nothing twice', (tester) async {
      await tester.runAsync(w.pendContinue);
      w.source.items = [
        for (final id in ['a', 'b', 'c']) backupWorldPhoto(id),
      ];
      w.source.unreadable.add('c');
      final first = w.makeBackup();
      await show(tester, first);
      await runToItsEnd(tester, first);

      expect(w.filed(), ['a.jpg', 'b.jpg']);
      expect(_backUpNow, findsOneWidget);
      expect(_finishSetup, findsNothing);

      // The app was closed and opened again.
      await tester.pumpWidget(const SizedBox());
      var closed = false;
      final closing = first.close().whenComplete(() => closed = true);
      await until(tester, () => closed, 'the first backup to close');
      await closing;
      final again = w.makeBackup();
      await show(tester, again);
      await runToItsEnd(tester, again);

      expect(find.byType(PhotosPendingContinue), findsNothing);
      expect(w.filed(), ['a.jpg', 'b.jpg'], reason: 'nothing filed twice');
      expect(_finishSetup, findsNothing);
    });

    pageTest('asks again when more of the library can be read than was '
        'confirmed', (tester) async {
      await tester.runAsync(
        () => w.pendContinue(
          access: const BackupAccess(
            media: LibraryAccess.limited,
            location: true,
          ),
        ),
      );
      final backup = w.makeBackup();
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'Back up now');

      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.byType(PhotosPendingContinue),
        'the saved setup',
      );

      expect(w.filed(), isEmpty);
    });
  });

  group('a run that opening started', () {
    pageTest('is shown as going, and its end by itself', (tester) async {
      final backup = w.makeBackup(
        offerAutomatic: true,
        tasks: BackgroundTasks(),
      );
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'Back up now');
      // The page's own count reads the library too, and would take the gate meant for the run.
      await untilShown(
        tester,
        find.textContaining('2 items are not backed up yet'),
        'the count',
      );
      final held = w.source.enumerationGate = Completer<void>();

      unawaited(backup.backUpOnOpen());
      await untilShown(
        tester,
        find.text('Looking through your photos'),
        'the run that goes',
      );

      held.complete();
      await until(tester, () => !backup.openRunning.value, 'the run to end');
      await tester.pumpAndSettle();
      expect(find.text('Looking through your photos'), findsNothing);
    });

    pageTest('is shown as going on a page opened after it began', (
      tester,
    ) async {
      final backup = w.makeBackup(
        offerAutomatic: true,
        tasks: BackgroundTasks(),
      );
      await tester.runAsync(() => w.register(backup));
      final held = w.source.enumerationGate = Completer<void>();
      unawaited(backup.backUpOnOpen());
      await until(
        tester,
        () => w.source.enumerationGate == null,
        'the run to read the library',
      );

      await show(tester, backup);

      try {
        await untilShown(
          tester,
          find.text('Looking through your photos'),
          'the run that goes',
        );
      } finally {
        // A held run would keep the backup from closing and hide what failed.
        held.complete();
      }
      await until(tester, () => !backup.openRunning.value, 'the run to end');
      await tester.pumpAndSettle();
      expect(find.text('Looking through your photos'), findsNothing);
    });
  });

  group('set up', () {
    Future<PhotosBackup> enrolled(WidgetTester tester) async {
      final backup = w.makeBackup();
      await tester.runAsync(() => w.register(backup));
      await show(tester, backup);
      await untilShown(tester, _backUpNow, 'Back up now');
      return backup;
    }

    pageTest('Back up now runs once, is disabled while it goes and then '
        'is offered again', (tester) async {
      final backup = await enrolled(tester);
      expect(
        find.textContaining('goes on when you leave Stube Photos'),
        findsOneWidget,
      );
      expect(
        tester.getSize(find.byType(CustomScrollView)).height,
        greaterThan(300),
        reason: 'the bar under the status leaves the status its room',
      );
      w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();

      await tester.tap(_backUpNow);
      await until(
        tester,
        () => w.source.reached!.isCompleted,
        'the run to read',
      );

      expect(find.text('Backing up…'), findsOneWidget);
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNull);
      await tester.tap(_backUpNow, warnIfMissed: false);
      await tester.pump();
      expect(w.source.mostActive, 1);

      w.source.hold!.complete();
      await until(tester, () => !backup.busy, 'the run to end');
      await tester.pump(const Duration(seconds: 1));

      expect(find.text('Back up now'), findsOneWidget);
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNotNull);
      expect(w.filed(), ['a.jpg', 'b.jpg']);
      expect(w.source.mostActive, 1);
    });

    pageTest('leaving the page keeps the one run; coming back starts no '
        'second', (tester) async {
      final backup = await enrolled(tester);
      w.source.hold = Completer<void>();
      w.source.reached = Completer<void>();
      await tester.tap(_backUpNow);
      await until(
        tester,
        () => w.source.reached!.isCompleted,
        'the run to read',
      );

      await tester.pumpWidget(const SizedBox());
      await show(tester, backup);
      await untilShown(tester, find.text('Backing up…'), 'the run still going');

      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNull);
      w.source.hold!.complete();
      await until(tester, () => !backup.busy, 'the run to end');

      expect(w.source.mostActive, 1);
      expect(w.filed(), ['a.jpg', 'b.jpg'], reason: 'each item once');
    });

    pageTest('access that is off is said in words with a way to Settings '
        'and nothing starts', (tester) async {
      await enrolled(tester);
      w.source.level = LibraryAccess.denied;

      await tester.tap(_backUpNow);
      await untilShown(tester, _openSettings, 'the explanation');

      expect(find.textContaining('read your photos'), findsOneWidget);
      expect(w.source.opened, isEmpty);
      expect(w.requester.requests, 0, reason: 'no prompt without a request');
      expect(
        tester.widget(_openSettings),
        isA<FilledButton>(),
        reason: 'the one main action',
      );
      expect(tester.widget(_backUpNow), isA<TextButton>());
      await tester.tap(_openSettings);
      await tester.pump();
      expect(w.settings.opened, 1);
      expect(tester.widget<TextButton>(_backUpNow).onPressed, isNotNull);
    });

    pageTest('a pause while failed items are put back starts no run, and '
        'says so', (tester) async {
      final backup = await enrolled(tester);
      tester
          .widget<PhotosBackupStatusScreen>(
            find.byType(PhotosBackupStatusScreen),
          )
          .onRetryFailed();
      backup.stop();

      await untilShown(
        tester,
        find.textContaining('left Stube Photos'),
        'the explanation',
      );

      // The status counts what is left to back up, which lists the library; no run began.
      final run = await tester.runAsync(() async {
        final enrolled = await resolveBackupEnrollment(
          durable: w.directories.durableFor(
            backupWorldOrigin,
            backupWorldAccount,
          ),
          scope: w.scope,
          openLedger: openExistingBackupLedger,
        );
        final ledger = (enrolled as BackupEnrolled).ledger;
        final first = await ledger.run(1);
        await ledger.close();
        return first;
      });
      expect(run, isNull);
      expect(w.source.opened, isEmpty);
      expect(backup.busy, isFalse);
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNotNull);
    });

    pageTest('opening it after a restore sends the lost items again', (
      tester,
    ) async {
      final backup = await enrolled(tester);
      await tester.tap(_backUpNow);
      await until(
        tester,
        () => w.filed().length == 2 && !backup.busy,
        'the first backup',
      );
      await tester.pumpWidget(const SizedBox());
      w.files.loseFiles();
      w.restores = [
        {'id': 'r1', 'backup_taken_at': '2020-01-01T00:00:00Z'},
      ];
      await show(tester, backup);

      await untilShown(
        tester,
        find.text(
          'Stube was restored. 2 items were missing and will be sent '
          'again.',
        ),
        'what the check found',
      );
      expect(find.text('All photos and videos backed up'), findsNothing);

      await tester.tap(_backUpNow);
      await until(
        tester,
        () => find.textContaining('restored').evaluate().isEmpty,
        'the words about the restore to go',
      );
    });

    pageTest('a phone album the restore lost is made again', (tester) async {
      w.source.members = {
        'Camera': {'a', 'b'},
      };
      final backup = await enrolled(tester);
      await tester.runAsync(
        () => PhoneAlbumRecord.of(
          w.directories.durableFor(backupWorldOrigin, backupWorldAccount),
        ).setEnabled(on: true),
      );
      await tester.tap(_backUpNow);
      await until(
        tester,
        () => w.albums.isNotEmpty && !backup.busy,
        'the album',
      );
      final before = {...w.albums.values.single};
      await tester.pumpWidget(const SizedBox());
      w.files.loseFiles();
      w.albums.clear();
      w.restores = [
        {'id': 'r1', 'backup_taken_at': '2020-01-01T00:00:00Z'},
      ];
      await show(tester, backup);
      await untilShown(
        tester,
        find.textContaining('will be sent again'),
        'what the check found',
      );

      await tester.tap(_backUpNow);
      await until(
        tester,
        () => w.albums.isNotEmpty && !backup.busy,
        'the album to be made again',
      );

      expect(w.albums.values.single, hasLength(before.length));
    });

    pageTest('a press while the restore is checked waits and then sends', (
      tester,
    ) async {
      final backup = await enrolled(tester);
      await tester.tap(_backUpNow);
      await until(
        tester,
        () => w.filed().length == 2 && !backup.busy,
        'the first backup',
      );
      await tester.pumpWidget(const SizedBox());
      w.files.loseFiles();
      w.restores = [
        {'id': 'r1', 'backup_taken_at': '2020-01-01T00:00:00Z'},
      ];
      w.holdExists = Completer<void>();
      await show(tester, backup);
      await untilShown(
        tester,
        find.textContaining('Checking that your photos are still there'),
        'the check',
      );
      expect(find.text('All photos and videos backed up'), findsNothing);

      await tester.tap(_backUpNow);
      await tester.pump();
      w.holdExists!.complete();
      await until(
        tester,
        () => w.filed().length == 2 && !backup.busy,
        'the lost items to be sent again',
      );

      expect(find.textContaining('already running'), findsNothing);
    });

    pageTest('failed items put back after the page went away start no run', (
      tester,
    ) async {
      final backup = await enrolled(tester);
      final retry = tester
          .widget<PhotosBackupStatusScreen>(
            find.byType(PhotosBackupStatusScreen),
          )
          .onRetryFailed;
      // Opening the screen reads the library once, to count what no run has seen.
      await until(
        tester,
        () => w.source.enumerations > 0 && w.source.active == 0,
        'the count',
      );
      final reads = w.source.enumerations;
      await tester.pumpWidget(const SizedBox());
      retry();
      for (var i = 0; i < 20; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(milliseconds: 100));
      }

      expect(w.source.enumerations, reads);
      expect(backup.busy, isFalse);
      expect(tester.takeException(), isNull);
    });

    pageTest('Settings that cannot be opened is said, and the button stays', (
      tester,
    ) async {
      await enrolled(tester);
      w.source.level = LibraryAccess.denied;
      await tester.tap(_backUpNow);
      await untilShown(tester, _openSettings, 'the explanation');
      w.settings.failure = StateError('no settings');

      await tester.tap(_openSettings);
      await untilShown(
        tester,
        find.textContaining('could not be opened'),
        'the words about Settings',
      );

      expect(w.settings.opened, 1);
      expect(_openSettings, findsOneWidget, reason: 'the person can try again');
    });

    pageTest('Settings that opens changes nothing on the page', (tester) async {
      await enrolled(tester);
      w.source.level = LibraryAccess.denied;
      await tester.tap(_backUpNow);
      await untilShown(tester, _openSettings, 'the explanation');
      final before = find.textContaining('read your photos');

      await tester.tap(_openSettings);
      await tester.pump();
      await tester.pump();

      expect(w.settings.opened, 1);
      expect(before, findsOneWidget);
      expect(find.textContaining('could not be opened'), findsNothing);
    });

    pageTest('a press that going to the background cancelled says so and '
        'can be pressed again', (tester) async {
      final backup = await enrolled(tester);
      w.source.accessGate = Completer<void>();

      await tester.tap(_backUpNow);
      await tester.pump();
      backup.stop();
      w.source.accessGate!.complete();
      await untilShown(
        tester,
        find.textContaining('left Stube Photos'),
        'the explanation',
      );

      expect(w.source.opened, isEmpty);
      expect(w.filed(), isEmpty);
      expect(tester.widget<FilledButton>(_backUpNow).onPressed, isNotNull);
    });

    pageTest('a household that changed says nothing was backed up', (
      tester,
    ) async {
      await enrolled(tester);
      w.household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60099';

      await tester.tap(_backUpNow);
      await untilShown(
        tester,
        find.textContaining('household'),
        'the explanation',
      );

      expect(w.source.opened, isEmpty);
      expect(w.filed(), isEmpty);
    });

    pageTest('a stop for lack of space on the phone is said, not shown as '
        'a failure', (tester) async {
      await closeWorld(tester);
      w = BackupWorld(claimed: false);
      await tester.runAsync(w.ready);
      final backup = await enrolled(tester);
      w.space.free = null;

      await tester.tap(_backUpNow);
      await until(tester, () => !backup.busy, 'the run to end');
      await untilShown(
        tester,
        find.textContaining('too full'),
        'the words about space',
      );

      expect(find.textContaining('Failed'), findsNothing);
      expect(w.filed(), isEmpty);
      expect(w.uploads.uploadCount, 0);
    });
  });
}
