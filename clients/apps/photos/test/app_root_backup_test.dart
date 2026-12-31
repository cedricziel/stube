// The Backup screen's entry and lifecycle (mobile-apps 18.1c): reachable from the account menu,
// bound to the pinned account's own ledger on this phone, and gone when that session ends.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/stuck_notice.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_backup_composition.dart';
import 'package:photos/photos_backup_page.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:sqlite3/sqlite3.dart' as sqlite;
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/support/fake_native_uploads.dart';
import 'support/app_fixture.dart';
import 'support/backup_world.dart';
import 'support/fake_stuck_notice.dart';
import 'support/identity_fixture.dart';

const _secondServer = 'https://second.example.org';
final _t0 = DateTime.utc(2026, 3, 1, 10);

class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;
  var signOutCalls = 0;

  /// A new session of the signed-out account that is there right after the sign-out (the person
  /// signed in again at once).
  AccountSession? reappears;

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    sessions.removeWhere(
      (c) => c.record.accountKey == session.record.accountKey,
    );
    final again = reappears;
    if (again != null) sessions.add(again);
    return const AccountSignedOut(revoked: true);
  }

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: sessions);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => RestoreResult(
    sessions: [
      for (final s in sessions)
        if (s.record.accountKey == accountKey) s,
    ],
  );
}

/// A backup that counts what the app asks of it; it runs nothing of its own.
base class _SpyBackup extends PhotosBackup {
  _SpyBackup({
    required super.session,
    required super.directories,
    required super.httpClient,
    required super.isCurrent,
  }) : super(onAuthenticationFailure: (_) async {});

  var stops = 0;
  var closes = 0;
  var held = false;

  @override
  bool get keptAlive => held;

  @override
  void stop() {
    stops++;
    super.stop();
  }

  var opens = 0;

  @override
  Future<void> backUpOnOpen() async => opens++;

  var runs = 0;

  @override
  Future<PhotosBackUpNow> backUpNow() async {
    runs++;
    return PhotosBackUpNow.started;
  }

  RunObserver? _observer;

  @override
  void attach(RunObserver? observer) {
    _observer = observer;
    super.attach(observer);
  }

  /// A run of this backup ends because the sign-in was refused.
  void endSignedOut() => _observer?.call(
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

  /// A close that waits for this, when set.
  Completer<void>? closeGate;

  @override
  Future<void> close() async {
    closes++;
    await closeGate?.future;
    return super.close();
  }
}

/// What the app asked to open, and the ledgers it was given.
class _Opens {
  final files = <String>[];
  final scopes = <AccountScope>[];
  final ledgers = <BackupLedger>[];
  Completer<void>? gate;

  Future<BackupLedger> open(File file, AccountScope scope) async {
    files.add(file.path);
    scopes.add(scope);
    await gate?.future;
    final ledger = await BackupLedger.open(NativeDatabase(file), scope);
    ledgers.add(ledger);
    return ledger;
  }

  Future<bool> closed(BackupLedger ledger) async {
    try {
      await ledger.devices();
      return false;
    } on LedgerException {
      return true;
    }
  }
}

final _shownSecondServer = _secondServer.replaceFirst('https://', '');

void main() {
  /// Leaves a page, and Settings too when the page was opened from there.
  Future<void> backToLibrary(WidgetTester tester) async {
    await tester.pageBack();
    await tester.pumpAndSettle();
    if (find
        .byKey(const ValueKey<String>('photos-settings'))
        .evaluate()
        .isNotEmpty) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
  }

  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late Phone phone;
  late AccountSession alex;
  late AccountSession bea;
  late _Opens opens;

  File ledgerOf(AccountSession s) => File(
    '${AccountDirectories(phone.accounts).durableFor(s.record.server, s.record.accountId).path}/$backupLedgerFileName',
  );

  /// Gives [s] an enrolled device with [failed] failed items, as the backup engine will.
  Future<void> enrol(
    AccountSession s, {
    int failed = 0,
    int waiting = 0,
    String? stopped,
  }) async {
    final file = ledgerOf(s)..parent.createSync(recursive: true);
    final scope = backupScopeFor(s.record.server, s.record.accountId);
    final ledger = await BackupLedger.open(NativeDatabase(file), scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [
      for (var i = 0; i < failed + waiting; i++)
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
    if (stopped != null) {
      final now = DateTime.now();
      final id = await ledger.startRun(trigger: 'scheduled', at: now);
      await ledger.endRun(
        id,
        at: now,
        uploaded: 0,
        skipped: 0,
        failed: 0,
        bytes: 0,
        stopReason: stopped,
      );
    }
    await ledger.close();
  }

  late _Sessions sessionsMade;

  Future<void> start(
    WidgetTester tester,
    http.Client client, {
    bool production = false,
    OpenBackupLedger? ledgers,
    BrowserAuthenticator? browser,
    bool realLibrary = false,
    PhotosBackup Function(AccountSession, bool Function())? backupBuilder,
    NativeUploads? nativeUploads,
    BackgroundTasks? backgroundTasks,
    StuckNoticePlatform? stuckNotice,
    bool offerSetup = false,
    Finder? until,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: client,
        browser: browser,
        openStorage: phone.open,
        secrets: phone.secrets,
        createSessions: (base) =>
            sessionsMade = _Sessions(base, phone.secrets, [alex, bea]),
        libraryContentBuilder: realLibrary
            ? null
            : (s) => ListView(
                key: const ValueKey<String>('photos-library-scroll'),
                children: [Text('Library for ${s.record.name}')],
              ),
        // Production passes none: the app then opens ledgers itself, for real.
        openBackupLedger: ledgers ?? (production ? null : opens.open),
        // Counted apart: `opens` is about the Backup screen and the notices.
        openPillLedger: production ? null : _Opens().open,
        backupBuilder: backupBuilder,
        nativeUploads: nativeUploads,
        backgroundTasks: backgroundTasks,
        stuckNotice: stuckNotice,
        offerBackupAfterSignIn: offerSetup,
      ),
    );
    final shown = until ?? find.byType(PhotosLibraryNavigation);
    await settle(tester, done: () => shown.evaluate().isNotEmpty);
  }

  Directory durableOf(AccountSession s) =>
      AccountDirectories(phone.accounts)
          .durableFor(s.record.server, s.record.accountId);

  void chooseAutomatic(AccountSession s) {
    final scope = backupScopeFor(s.record.server, s.record.accountId);
    final durable = durableOf(s)..createSync(recursive: true);
    File('${durable.path}/backup-setup.json').writeAsStringSync(
      jsonEncode({
        'version': 1,
        'state': 'complete',
        'server': scope.server,
        'account': scope.account,
        'deviceId': 'dev-1',
        'deviceName': 'Phone',
        'household': 'h1',
        'policy': {
          'cellular': 'never',
          'pauseOnBatterySaver': true,
          'onlyWhileCharging': true,
          'includeVideos': true,
        },
        'since': null,
        'confirmedAt': _t0.millisecondsSinceEpoch,
      }),
    );
    File('${durable.path}/$automaticBackupFileName').writeAsStringSync(
      jsonEncode({
        'version': 1,
        'server': scope.server,
        'account': scope.account,
        'automatic': true,
      }),
    );
  }

  Future<void> real_(WidgetTester tester, Duration d) =>
      tester.runAsync(() => Future<void>.delayed(d)).then((_) => tester.pump());

  Future<void> openBackup(WidgetTester tester) async {
    // Back from Backup is Settings; leave it for the Library first.
    if (find
        .byKey(const ValueKey<String>('photos-settings'))
        .evaluate()
        .isNotEmpty) {
      await backToLibrary(tester);
    }
    // Right after an account switch the screen is still saving the choice, and the Account button
    // is off until that ends: wait for what a person waits for, not for a guess.
    final account = find.ancestor(
      of: find.byTooltip('Account'),
      matching: find.byType(IconButton),
    );
    await settleOrFail(
      tester,
      done: () => tester.widget<IconButton>(account).onPressed != null,
      what: 'the Account button to be on',
    );
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    // The menu is a sheet over the page: on a slow machine its entries come a frame or more
    // after the tap, so wait (bounded) for the entry rather than tapping what is not there yet.
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(ListTile, 'Photo backup').evaluate().isNotEmpty,
      what: 'the Backup entry of the account menu',
    );
    await tester.tap(find.widgetWithText(ListTile, 'Photo backup'));
    // The page reads files, which only a real clock completes; it shows a spinner meanwhile.
    await tester.pump(const Duration(milliseconds: 400));
    // A slow machine takes longer to read the file: wait for the spinner, not for a guess.
    for (var i = 0; i < 100; i++) {
      await real_(tester, const Duration(milliseconds: 50));
      await tester.pump(const Duration(milliseconds: 50));
      if (find.byType(CircularProgressIndicator).evaluate().isEmpty) break;
    }
    await tester.pump(const Duration(milliseconds: 400));
  }

  setUp(() => opens = _Opens());

  Future<void> arrange(
    WidgetTester tester, {
    http.Client? tokenClient,
    bool coldStart = false,
  }) async {
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    final accounts = (await tester.runAsync(() async {
      final second = serverAt(_secondServer, name: 'Second server');
      final servers = [serverAt(home, name: 'Home server'), second];
      final manager = tokenClient == null
          ? phone.sessions()
          : AccountSessions(
              base: phone.accounts,
              secrets: phone.secrets,
              hooks: const AccountSignOutHooks.none(),
              httpClient: tokenClient,
            );
      await phone.accounts.create(recursive: true);
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save(servers);
      // A cold start knows no household until the first token: the sign-in carries none and
      // its access token has expired.
      SignInSucceeded cold(SignInSucceeded s) => SignInSucceeded(
        tokens: TokenSet(
          accessToken: 'e30.e30.sig',
          refreshToken: s.tokens.refreshToken,
          expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
          scopes: s.tokens.scopes,
        ),
        account: SignedInAccount(
          subject: s.account.subject,
          sessionId: s.account.sessionId,
          name: s.account.name,
        ),
      );
      final aIn = signedIn();
      final bIn = signedIn(
        account: 'stube:identity:account:bea',
        name: 'Bea',
        refresh: 'refresh-bea',
        sid: 'session-bea',
      );
      final a = (await manager.adopt(
        servers.first,
        coldStart ? cold(aIn) : aIn,
      )) as SessionAdopted;
      final b = (await manager.adopt(
        second,
        coldStart ? cold(bIn) : bIn,
      )) as SessionAdopted;
      phone.accountsSelectionFile.writeAsStringSync(
        jsonEncode({
          'account': a.session.record.accountKey,
          'pendingServer': null,
        }),
      );
      return [a.session, b.session];
    }))!;
    alex = accounts[0];
    bea = accounts[1];
  }

  /// Turns automatic backup on for [s], three days ago.
  void automaticSinceDays(AccountSession s) {
    final record = s.record;
    ledgerOf(s).parent.createSync(recursive: true);
    File('${ledgerOf(s).parent.path}/$automaticBackupFileName')
      ..writeAsStringSync(
        jsonEncode({
          'version': 1,
          'server': backupScopeFor(record.server, record.accountId).server,
          'account': record.accountId,
          'automatic': true,
        }),
      )
      ..setLastModifiedSync(DateTime.now().subtract(const Duration(days: 3)));
  }

  /// A finished restore check of [s] that lost one item for good.
  void loseForGood(AccountSession s) =>
      File('${ledgerOf(s).parent.path}/restore-check.json').writeAsStringSync(
        jsonEncode({
          'version': 1,
          'devices': {
            'dev-1': {
              'report': true,
              'notOnPhone': ['IMG_0'],
            },
          },
        }),
      );

  /// Alex with an item that waits, automatic backup on, the notice turned on, and the app open
  /// until the notice is scheduled.
  Future<(FakeStuckNotice, StuckNotice)> startWithNotice(
    WidgetTester tester,
  ) async {
    await arrange(tester);
    final fake = FakeStuckNotice();
    final record = alex.record;
    final notice = StuckNotice(
      ledgerOf(alex).parent,
      backupScopeFor(record.server, record.accountId),
      fake,
    );
    await tester.runAsync(() async {
      await enrol(alex, waiting: 1);
      writeStuckSetup(notice.durable, notice.scope);
      await notice.turnOn();
    });
    automaticSinceDays(alex);
    await start(tester, silentNetwork(), stuckNotice: fake);
    await settleOrFail(
      tester,
      done: () => fake.pending != null,
      what: 'the notice to be scheduled',
    );
    return (fake, notice);
  }

  testWidgets('sign_out_takes_the_notice_back', (tester) async {
    final (fake, notice) = await startWithNotice(tester);

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(ListTile, 'Sign out').evaluate().isNotEmpty,
      what: 'the Sign out entry of the account menu',
    );
    await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settleOrFail(
      tester,
      done: () => fake.pending == null,
      what: 'the notice to be taken back',
    );
    expect(await tester.runAsync(notice.isOn), isFalse);
  });

  testWidgets('switching_account_takes_the_notice_back', (tester) async {
    final (fake, notice) = await startWithNotice(tester);

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('Bea'));
    await settleOrFail(
      tester,
      done: () => fake.pending == null,
      what: 'the notice to be taken back',
    );
    expect(await tester.runAsync(notice.isOn), isTrue);
  });

  group('a tap on the stuck notice', () {
    final page = find.byType(PhotosBackupPage);

    Future<void> shown(WidgetTester tester) => settleOrFail(
      tester,
      done: () => page.evaluate().isNotEmpty,
      what: 'the Backup page',
    );

    testWidgets('opens_backup_when_the_app_was_closed', (tester) async {
      await arrange(tester);
      final fake = FakeStuckNotice()..tapped = true;
      await start(tester, silentNetwork(), stuckNotice: fake);

      await shown(tester);
      expect(fake.tapped, isFalse);
    });

    testWidgets('opens_backup_over_what_the_app_shows', (tester) async {
      await arrange(tester);
      final fake = FakeStuckNotice();
      await start(tester, silentNetwork(), stuckNotice: fake);
      expect(page, findsNothing);
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();

      fake.tap();
      await shown(tester);
      await tester.pumpAndSettle();
      // A second tap does not stack a second page.
      fake.tap();
      await real_(tester, const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(
        find.byType(PhotosBackupPage, skipOffstage: false),
        findsOneWidget,
      );
    });

    testWidgets('opens_backup_on_return_from_the_background', (tester) async {
      await arrange(tester);
      final fake = FakeStuckNotice();
      await start(tester, silentNetwork(), stuckNotice: fake);

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      fake.tapped = true;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await shown(tester);
    });

    testWidgets('gives_way_to_the_setup_step', (tester) async {
      await arrange(tester);
      final durable = ledgerOf(alex).parent..createSync(recursive: true);
      File('${durable.path}/backup-step-offered').createSync();
      final fake = FakeStuckNotice()..tapped = true;
      final step = find.byKey(const ValueKey('photos-backup-step'));
      await start(
        tester,
        silentNetwork(),
        stuckNotice: fake,
        offerSetup: true,
        until: step,
      );
      await real_(tester, const Duration(milliseconds: 200));

      expect(step, findsOneWidget);
      expect(page, findsNothing);
      expect(fake.tapped, isFalse);
    });

    testWidgets('gives_way_to_the_first_sign_in', (tester) async {
      platform(TargetPlatform.android);
      phone = (await tester.runAsync(Phone.create))!;
      addTearDown(phone.dispose);
      final fake = FakeStuckNotice()..tapped = true;
      final connect = find.byType(ServerConnectScreen);
      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          openStorage: phone.open,
          secrets: phone.secrets,
          stuckNotice: fake,
        ),
      );
      await settle(tester, done: () => connect.evaluate().isNotEmpty);
      await real_(tester, const Duration(milliseconds: 200));

      expect(page, findsNothing);
      expect(fake.tapped, isFalse);
    });
  });

  testWidgets('phone_reports_without_local_enrollment', (tester) async {
    await arrange(tester);
    final client = MockClient((request) async {
      if (request.url.path != '/api/photos/v1/phone-backups') {
        return http.Response('{}', 404);
      }
      expect(request.method, 'GET');
      expect(
        request.headers['authorization'],
        'Bearer ${alex.tokens.accessToken}',
      );
      return http.Response(
        jsonEncode({
          'reports': [
            {
              'device_id': '0190aa00-0000-7000-8000-0000000000a1',
              'observed_ms': DateTime.now().millisecondsSinceEpoch,
              'completed': false,
              'done': 12,
              'failed': 1,
              'queued': 2,
              'skipped': 3,
              'unread_shared': 4,
            },
          ],
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    await start(tester, client);
    await openBackup(tester);
    await tester.tap(find.text('Phone backups'));
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Phone or tablet 0000a1').evaluate().isNotEmpty,
      what: 'the other phone report',
    );
    expect(find.text('The last check stopped early.'), findsOneWidget);
    expect(find.text('Not checked all the way through yet.'), findsOneWidget);
    expect(find.textContaining('3 skipped'), findsOneWidget);
    expect(ledgerOf(alex).existsSync(), isFalse);
  });

  final overdue = find.textContaining('Automatic backup has not finished');

  testWidgets('overdue automatic backup shows on the Library and on Backup', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(() => enrol(alex, stopped: 'server-unreachable'));
    automaticSinceDays(alex);
    await start(tester, silentNetwork());
    await settleOrFail(
      tester,
      done: () => overdue.evaluate().isNotEmpty,
      what: 'the notice on the Library',
    );

    await tester.tap(find.text('Open Backup'));
    await settleOrFail(
      tester,
      done: () =>
          find.byType(PhotosBackupPage).evaluate().isNotEmpty &&
          overdue.evaluate().isNotEmpty,
      what: 'the notice on the Backup screen',
    );
  });

  for (final reason in ['waiting-for-wifi', 'offline']) {
    testWidgets('overdue because of $reason shows only on Backup', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, stopped: reason));
      automaticSinceDays(alex);
      await start(tester, silentNetwork());
      await settleOrFail(
        tester,
        done: () => opens.files.isNotEmpty,
        what: 'the Library to ask',
      );
      await real_(tester, const Duration(milliseconds: 200));
      expect(overdue, findsNothing);

      await openBackup(tester);
      await settleOrFail(
        tester,
        done: () => overdue.evaluate().isNotEmpty,
        what: 'the notice on the Backup screen',
      );
    });
  }

  testWidgets('what a restore lost for good shows on the Library', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(() => enrol(alex));
    loseForGood(alex);
    await start(tester, silentNetwork());
    await settleOrFail(
      tester,
      done: () => find
          .text('1 item is gone from Stube since it was restored.')
          .evaluate()
          .isNotEmpty,
      what: 'the notice on the Library',
    );
    expect(find.text('Open Backup'), findsOneWidget);
  });

  testWidgets('the Library opens no ledger while automatic backup is off', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(() => enrol(alex));
    await start(tester, silentNetwork());
    await real_(tester, const Duration(milliseconds: 300));

    expect(overdue, findsNothing);
    expect(opens.files, isEmpty);
  });

  testWidgets(
    'a phone with no enrollment says it is not set up and writes nothing',
    (tester) async {
      await arrange(tester);
      final before = phone.files();
      await start(tester, silentNetwork());

      await openBackup(tester);

      expect(find.byType(PhotosBackupPage), findsOneWidget);
      expect(find.text('Backup is not set up on this phone'), findsOneWidget);
      expect(
        find.text('Set up backup'),
        findsOneWidget,
        reason: 'an Android phone can set up a backup',
      );
      expect(find.text('Back up now'), findsNothing);
      expect(
        find.textContaining('goes on when you leave Stube Photos'),
        findsOneWidget,
      );
      expect(find.textContaining('up to date'), findsNothing);
      expect(opens.files, isEmpty);
      expect(ledgerOf(alex).existsSync(), isFalse);
      expect(phone.files(), before);

      await backToLibrary(tester);
      expect(find.byType(PhotosBackupPage), findsNothing);
      expect(find.text('Library for Alex'), findsOneWidget);
    },
  );

  testWidgets(
    'on an iPhone the Backup screen offers the opt-in and writes nothing',
    (tester) async {
      await arrange(tester);
      // The iPhone's own folder is kept out of backups by the Runner; here it says it is.
      ExclusionRunner()
        ..install()
        ..answer = true;
      final before = phone.files();
      await start(tester, silentNetwork());

      await openBackup(tester);

      expect(find.text('Backup is not set up on this iPhone'), findsOneWidget);
      expect(find.text('Set up backup'), findsOneWidget);
      expect(find.text('Back up now'), findsNothing);
      expect(
        find.textContaining(
          'stops when you leave Stube Photos or the screen locks',
        ),
        findsOneWidget,
      );
      expect(opens.files, isEmpty);
      expect(ledgerOf(alex).existsSync(), isFalse);
      expect(phone.files(), before);
    },
  );

  testWidgets(
    "shows the pinned account's own ledger and closes it on leaving",
    (tester) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 2));
      await start(tester, silentNetwork());

      await openBackup(tester);
      await real_(tester, const Duration(milliseconds: 100));
      await tester.pumpAndSettle();

      expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
      expect(opens.files, [ledgerOf(alex).path]);
      expect(
        opens.scopes.single,
        backupScopeFor(alex.record.server, alex.record.accountId),
      );

      await backToLibrary(tester);

      expect(find.byType(PhotosBackupPage), findsNothing);
      expect(
        await tester.runAsync(() => opens.closed(opens.ledgers.single)),
        isTrue,
      );
    },
  );

  testWidgets('the Library header says how the backup stands and opens it', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(() => enrol(alex, failed: 2));
    await start(tester, silentNetwork());
    // The test font is too wide for the words here, so the pill names itself in its tooltip.
    final pill = find.byWidgetPredicate(
      (widget) => widget is Tooltip && widget.message == '2 failed',
    );
    await settleOrFail(
      tester,
      done: () => pill.evaluate().isNotEmpty,
      what: 'the pill to read the ledger',
    );

    await tester.tap(pill);
    await settleOrFail(
      tester,
      done: () => find.byType(PhotosBackupPage).evaluate().isNotEmpty,
      what: 'the Backup screen',
    );
  });

  testWidgets('another account never sees the first one’s enrollment', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(() => enrol(alex, failed: 2));
    await start(tester, silentNetwork());
    await openBackup(tester);
    await real_(tester, const Duration(milliseconds: 100));
    await backToLibrary(tester);
    opens.files.clear();

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(ValueKey<String>('photos-account:Bea on $_shownSecondServer')),
    );
    await settle(
      tester,
      done: () => find.text('Library for Bea').evaluate().isNotEmpty,
    );
    await elapse(tester);
    await openBackup(tester);

    expect(find.text('Backup is not set up on this phone'), findsOneWidget);
    expect(find.textContaining('couldn’t be backed up'), findsNothing);
    expect(opens.files, isEmpty);
  });

  testWidgets(
    'an answer that arrives after the page was left is closed, not shown',
    (tester) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 1));
      opens.gate = Completer<void>();
      await start(tester, silentNetwork());
      await openBackup(tester);
      expect(find.byType(PhotosBackupPage), findsOneWidget);

      await backToLibrary(tester);
      opens.gate!.complete();
      await real_(tester, const Duration(milliseconds: 100));
      await tester.pumpAndSettle();

      expect(find.byType(PhotosBackupPage), findsNothing);
      expect(
        await tester.runAsync(() => opens.closed(opens.ledgers.single)),
        isTrue,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the session ending removes the page and closes its ledger', (
    tester,
  ) async {
    final albums = Completer<http.Response>();
    final albumsAsked = Completer<void>();
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        if (!albumsAsked.isCompleted) albumsAsked.complete();
        return albums.future;
      }
      if (request.url.path == '/oauth/token') {
        return http.Response(
          jsonEncode({'error': 'invalid_grant'}),
          400,
          headers: {'content-type': 'application/json'},
        );
      }
      return http.Response('{}', 404);
    });
    await arrange(tester, tokenClient: client);
    await tester.runAsync(() => enrol(alex, failed: 1));
    await start(tester, client);
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Albums'),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    // Only what the person asks for ends the session.
    await tester.tap(find.text('Shared with me'));
    await tester.pump();
    expect(albumsAsked.isCompleted, isTrue);
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Library'),
      ),
    );
    await tester.pumpAndSettle();
    await openBackup(tester);
    await real_(tester, const Duration(milliseconds: 100));
    expect(find.text('1 item couldn’t be backed up'), findsOneWidget);

    albums.complete(
      http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:unauthenticated',
          'title': 'Sign in required',
          'status': 401,
        }),
        401,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    await settle(
      tester,
      done: () => find.textContaining('Signed out').evaluate().isNotEmpty,
    );
    expect(find.byType(PhotosBackupPage), findsNothing);
    expect(find.textContaining('couldn’t be backed up'), findsNothing);
    expect(
      await tester.runAsync(() => opens.closed(opens.ledgers.single)),
      isTrue,
    );
    client.close();
  });

  group('the account\'s backup', () {
    final made = <_SpyBackup>[];

    PhotosBackup build(AccountSession session, bool Function() isCurrent) {
      final backup = _SpyBackup(
        session: session,
        directories: AccountDirectories(phone.accounts),
        httpClient: silentNetwork(),
        isCurrent: isCurrent,
      );
      made.add(backup);
      return backup;
    }

    setUp(made.clear);

    testWidgets('one backup per session, kept while the screen is left and '
        'found again', (tester) async {
      await arrange(tester);
      await start(tester, silentNetwork(), backupBuilder: build);

      await openBackup(tester);
      await backToLibrary(tester);
      await openBackup(tester);

      expect(made, hasLength(1));
      expect(made.single.closes, 0, reason: 'leaving the screen ends nothing');
      expect(made.single.stops, 0);
    });

    testWidgets('going to the background stops the run and coming back '
        'starts nothing', (tester) async {
      await arrange(tester);
      await start(tester, silentNetwork(), backupBuilder: build);
      await openBackup(tester);

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      await tester.pump();
      expect(made.single.stops, 0, reason: 'a passing interruption is not it');

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await tester.pump();
      expect(made.single.stops, 1);

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump();
      await real_(tester, const Duration(milliseconds: 100));

      expect(made.single.stops, 1);
      expect(made.single.launcher.state.phase, FirstRunPhase.idle);
      expect(made.single.busy, isFalse, reason: 'nothing restarted by itself');
      expect(made.single.closes, 0);
    });

    testWidgets('going to the background leaves a run the phone holds', (
      tester,
    ) async {
      await arrange(tester);
      await start(tester, silentNetwork(), backupBuilder: build);
      await openBackup(tester);
      made.single.held = true;

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await tester.pump();

      expect(made.single.stops, 0);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump();
      await real_(tester, const Duration(milliseconds: 100));
    });

    testWidgets(
      'another account ends the first one\'s backup and gets its own',
      (tester) async {
        await arrange(tester);
        await start(tester, silentNetwork(), backupBuilder: build);
        await openBackup(tester);
        await backToLibrary(tester);

        await tester.tap(find.byTooltip('Account'));
        await tester.pumpAndSettle();
        await tester.tap(
          find.byKey(
            ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
          ),
        );
        await settle(
          tester,
          done: () => find.text('Library for Bea').evaluate().isNotEmpty,
        );
        await elapse(tester);

        expect(made, hasLength(1));
        expect(
          made.single.closes,
          1,
          reason: 'the old account\'s run is ended',
        );

        await openBackup(tester);

        expect(made, hasLength(2));
        expect(made.last.scope.account, bea.record.accountId);
        expect(made.last.closes, 0);
        expect(made.first.closes, 1, reason: 'closed once, not again');
      },
    );

    // The run of the account is closing (it may even wait for the very call that ended the session);
    // the sign-out must not wait for it, and the purge comes once it has stopped.
    Future<(FakeNativeUploads, Completer<void>)> signOutWhileClosing(
      WidgetTester tester, {
      AccountSession Function()? signInAgain,
    }) async {
      await arrange(tester);
      final chunks = Directory.systemTemp.createTempSync('native-signout');
      addTearDown(() => chunks.deleteSync(recursive: true));
      final uploads = FakeNativeUploads(chunks);
      await start(
        tester,
        silentNetwork(),
        backupBuilder: build,
        nativeUploads: uploads,
      );
      sessionsMade.reappears = signInAgain?.call();
      await openBackup(tester);
      await backToLibrary(tester);
      final gate = made.single.closeGate = Completer<void>();

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await settleOrFail(
        tester,
        done: () =>
            find.widgetWithText(ListTile, 'Sign out').evaluate().isNotEmpty,
        what: 'the Sign out entry of the account menu',
      );
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await tester.pump();
      await settleOrFail(
        tester,
        done: () => made.single.closes > 0 && sessionsMade.signOutCalls == 1,
        what: 'the run of the signed-out account to be ended',
      );
      return (uploads, gate);
    }

    testWidgets(
      'a_sign_out_is_done_while_the_accounts_run_is_still_closing_and_the_purge_follows_the_close',
      (tester) async {
        final (uploads, gate) = await signOutWhileClosing(tester);
        await settleOrFail(
          tester,
          done: () => find.text('Library for Alex').evaluate().isEmpty,
          what: 'the signed-out account to be left',
        );

        expect(made.single.closes, 1);
        expect(
          uploads.purged,
          isEmpty,
          reason: 'a run that is still closing could hand over one more chunk',
        );

        gate.complete();
        await elapse(tester);

        expect(uploads.purged, hasLength(1));
        expect(uploads.purged.single, endsWith('|${alex.record.accountId}'));
      },
    );

    testWidgets(
      'signing_in_again_at_once_keeps_the_new_sessions_chunks_from_the_late_purge',
      (tester) async {
        final (uploads, gate) = await signOutWhileClosing(
          tester,
          signInAgain: () => AccountSession(
            record: alex.record,
            server: alex.server,
            tokens: alex.tokens,
          ),
        );
        await elapse(tester);

        gate.complete();
        await elapse(tester);

        expect(
          uploads.purged,
          isEmpty,
          reason: 'the same account is open again; its chunks are its own',
        );
      },
    );

    testWidgets('opening and returning to the app back up on an iPhone', (
      tester,
    ) async {
      await arrange(tester);
      // An iPhone, whose Runner keeps the app's folders out of iCloud.
      (ExclusionRunner()..install()).answer = true;
      await start(tester, silentNetwork(), backupBuilder: build);
      await tester.pump();
      expect(made.single.opens, 1);

      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      await tester.pump();

      expect(made.single.opens, 2);
    });

    testWidgets('opening the app starts nothing on Android', (tester) async {
      await arrange(tester);
      await start(tester, silentNetwork(), backupBuilder: build);
      await tester.pump();

      expect(made.where((backup) => backup.opens > 0), isEmpty);
    });

    testWidgets('closing the app ends the backup', (tester) async {
      await arrange(tester);
      await start(tester, silentNetwork(), backupBuilder: build);
      await openBackup(tester);

      await tester.pumpWidget(const SizedBox());
      await tester.pump();

      expect(made.single.closes, 1);
    });
  });

  group('the production opener, with no opener injected', () {
    Map<String, int> statuses(File f) {
      final db = sqlite.sqlite3.open(f.path, mode: sqlite.OpenMode.readOnly);
      try {
        return {
          for (final r in db.select(
            'SELECT status, count(*) AS n FROM asset GROUP BY status',
          ))
            r['status'] as String: r['n'] as int,
        };
      } finally {
        db.close();
      }
    }

    Future<void> retried(WidgetTester tester, File file) => settleOrFail(
      tester,
      done: () =>
          // The file is read only once the screen is done with it: a commit locks it.
          find.textContaining('couldn’t be backed up').evaluate().isEmpty &&
          statuses(file)['pending'] == 2,
      what: 'the retried items to wait again',
    );

    /// Whether this process holds [f] open, by `/proc` or else `lsof`; null when neither can be
    /// asked.
    Future<bool?> held(File f) async {
      final real = f.resolveSymbolicLinksSync();
      final fds = Directory('/proc/self/fd');
      if (fds.existsSync()) {
        await for (final fd in fds.list(followLinks: false)) {
          try {
            if (await Link(fd.path).target() == real) return true;
          } on FileSystemException {
            // Closed while listing.
          }
        }
        return false;
      }
      try {
        final r = await Process.run('lsof', ['-p', '$pid', '-Fn']);
        if (r.exitCode != 0) return null;
        return (r.stdout as String).split('\n').contains('n$real');
      } on ProcessException {
        return null;
      }
    }

    /// What [held] says once nothing holds [f] any more, or after 10 s: a close ends on the
    /// ledger's isolate, after the screen that asked for it is gone.
    Future<bool?> heldAfterClose(WidgetTester tester, File f) async {
      final clock = Stopwatch()..start();
      var now = await tester.runAsync<bool?>(() => held(f));
      while (now == true && clock.elapsed < const Duration(seconds: 10)) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(milliseconds: 50));
        now = await tester.runAsync<bool?>(() => held(f));
      }
      return now;
    }

    for (final then in const [
      'nothing else',
      'another account',
      'signing out',
    ]) {
      testWidgets('leaving while the ledger opens, then $then, releases it', (
        tester,
      ) async {
        await arrange(tester);
        await tester.runAsync(() => enrol(alex, failed: 1));
        final file = ledgerOf(alex);
        final opened = Completer<void>();
        final handOut = Completer<void>();
        var holdNext = false;
        await start(
          tester,
          silentNetwork(),
          production: true,
          ledgers: (f, scope) async {
            final hold = holdNext;
            holdNext = false;
            final ledger = await openExistingBackupLedger(f, scope);
            if (hold) {
              opened.complete();
              await handOut.future;
            }
            return ledger;
          },
        );
        await tester.tap(find.byTooltip('Account'));
        await tester.pumpAndSettle();
        holdNext = true;
        await tester.tap(find.widgetWithText(ListTile, 'Photo backup'));
        await settleOrFail(
          tester,
          done: () => opened.isCompleted,
          what: 'the page to open the ledger',
        );
        expect(await tester.runAsync(() => held(file)), isNot(isFalse));

        // The page's route has to be fully in before it can be left.
        await tester.pump(const Duration(seconds: 1));
        await backToLibrary(tester);
        if (then == 'another account') {
          await tester.tap(find.byTooltip('Account'));
          await tester.pumpAndSettle();
          await tester.tap(
            find.byKey(
              ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
            ),
          );
          await settle(
            tester,
            done: () => find.text('Library for Bea').evaluate().isNotEmpty,
          );
        }
        if (then == 'signing out') {
          await tester.tap(find.byTooltip('Account'));
          await tester.pumpAndSettle();
          await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
          await tester.pumpAndSettle();
          await settleOrFail(
            tester,
            done: () => find
                .widgetWithText(FilledButton, 'Sign out')
                .evaluate()
                .isNotEmpty,
            what: 'the sign-out question',
          );
          await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
          await settle(
            tester,
            done: () => find.text('Library for Alex').evaluate().isEmpty,
          );
        }
        handOut.complete();

        expect(await heldAfterClose(tester, file), isNot(isTrue));
      });
    }

    testWidgets('reads the seeded ledger and Retry failed writes to its file', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 2));
      final file = ledgerOf(alex);
      await start(tester, silentNetwork(), production: true);

      await openBackup(tester);
      await real_(tester, const Duration(milliseconds: 100));
      await tester.pumpAndSettle();

      expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
      expect(statuses(file), {'failed': 2});
      expect(opens.files, isEmpty, reason: 'the injected opener is not used');

      await tester.tap(
        find.byKey(const ValueKey('photos-backup-retry-failed')),
      );
      await retried(tester, file);
      await tester.pumpAndSettle();

      expect(statuses(file), {'pending': 2});
      expect(find.textContaining('couldn’t be backed up'), findsNothing);
    });

    testWidgets('no ledger file is not set up and creates nothing', (
      tester,
    ) async {
      await arrange(tester);
      final before = phone.files();
      await start(tester, silentNetwork(), production: true);

      await openBackup(tester);

      expect(find.text('Backup is not set up on this phone'), findsOneWidget);
      expect(ledgerOf(alex).existsSync(), isFalse);
      expect(ledgerOf(alex).parent.existsSync(), isFalse);
      expect(phone.files(), before);
    });

    testWidgets('a ledger that vanished after it was seen stays missing', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 1));
      final file = ledgerOf(alex);
      await start(tester, silentNetwork(), production: true);
      await openBackup(tester);
      await real_(tester, const Duration(milliseconds: 100));
      await backToLibrary(tester);
      file.deleteSync();
      final before = phone.files();

      await openBackup(tester);

      expect(find.text('Backup is not set up on this phone'), findsOneWidget);
      expect(file.existsSync(), isFalse);
      expect(phone.files(), before);
    });

    testWidgets('a link in the ledger’s place is refused and not followed', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 2));
      final file = ledgerOf(alex);
      final moved = File('${file.parent.path}/elsewhere.sqlite');
      file.renameSync(moved.path);
      Link(file.path).createSync(moved.path);
      final before = moved.readAsBytesSync();
      await start(tester, silentNetwork(), production: true);

      await openBackup(tester);
      await real_(tester, const Duration(milliseconds: 200));
      await tester.pumpAndSettle();

      expect(
        find.text('The backup history on this phone could not be read.'),
        findsOneWidget,
      );
      expect(find.textContaining('couldn’t be backed up'), findsNothing);
      expect(find.text('Backup is not set up on this phone'), findsNothing);
      expect(moved.readAsBytesSync(), before);
    });

    testWidgets('a file that is not a ledger is refused and left alone', (
      tester,
    ) async {
      await arrange(tester);
      final file = ledgerOf(alex)..parent.createSync(recursive: true);
      final junk = utf8.encode('this is a note, not a database. ' * 100);
      file.writeAsBytesSync(junk);
      await start(tester, silentNetwork(), production: true);

      await openBackup(tester);
      await real_(tester, const Duration(milliseconds: 200));
      await tester.pumpAndSettle();

      expect(
        find.text('The backup history on this phone could not be read.'),
        findsOneWidget,
      );
      expect(find.text('Backup is not set up on this phone'), findsNothing);
      expect(file.readAsBytesSync(), junk);
      expect(file.parent.listSync().map((e) => e.path), [file.path]);
    });

    testWidgets(
      'the ledger is held while the page shows and released on leaving',
      (tester) async {
        await arrange(tester);
        await tester.runAsync(() => enrol(alex, failed: 1));
        final file = ledgerOf(alex);
        await start(tester, silentNetwork(), production: true);

        await openBackup(tester);
        await settleOrFail(
          tester,
          done: () =>
              find.text('1 item couldn’t be backed up').evaluate().isNotEmpty,
          what: 'what the ledger says',
        );
        await tester.pumpAndSettle();
        final during = await tester.runAsync(() => held(file));
        expect(find.text('1 item couldn’t be backed up'), findsOneWidget);

        await backToLibrary(tester);
        // The Library reads the ledger again, and closes it on its own isolate.
        final after = await heldAfterClose(tester, file);

        if (during == null) return;
        expect(during, isTrue, reason: 'the page holds the ledger open');
        expect(after, isFalse, reason: 'leaving closes it');
      },
    );

    for (final answer in const ['a household', 'an error']) {
      testWidgets(
        'the account menu stays open when the first token comes in with $answer',
        (tester) async {
          final token = Completer<http.Response>();
          final asked = Completer<void>();
          final client = MockClient((request) async {
            if (request.url.path == '/oauth/token') {
              if (!asked.isCompleted) asked.complete();
              return token.future;
            }
            return http.Response('', 404);
          });
          await arrange(tester, tokenClient: client, coldStart: true);
          await start(tester, client, production: true);
          await settleOrFail(
            tester,
            done: () => asked.isCompleted,
            what: 'the first token request',
          );

          await tester.tap(find.byTooltip('Account'));
          await tester.pumpAndSettle();
          expect(find.widgetWithText(ListTile, 'Photo backup'), findsOneWidget);

          token.complete(
            answer == 'an error'
                ? http.Response('', 503)
                : http.Response(
                    jsonEncode({
                      'access_token':
                          'e30.${base64Url.encode(utf8.encode(jsonEncode({'sub': alex.record.accountId, 'hh': 'stube:identity:household:h1'}))).replaceAll('=', '')}.sig',
                      'refresh_token': 'refresh-next',
                      'token_type': 'Bearer',
                      'expires_in': 3600,
                      'scope': 'openid',
                    }),
                    200,
                    headers: {'content-type': 'application/json'},
                  ),
          );
          await elapse(tester);
          await tester.pumpAndSettle();

          expect(find.widgetWithText(ListTile, 'Photo backup'), findsOneWidget);
        },
      );
    }

    testWidgets('the sign-out question counts what is not backed up', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 2));
      chooseAutomatic(alex);
      // The phone's library, which the question looks through, holds the two that wait.
      await start(
        tester,
        silentNetwork(),
        production: true,
        backupBuilder: (s, isCurrent) => PhotosBackup(
          session: s,
          directories: AccountDirectories(phone.accounts),
          httpClient: silentNetwork(),
          isCurrent: isCurrent,
          onAuthenticationFailure: (_) async {},
          device: PhotosBackupDevice(
            source: WorldLibrary([
              backupWorldPhoto('IMG_0'),
              backupWorldPhoto('IMG_1'),
            ]),
          ),
        ),
      );

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
      await tester.pumpAndSettle();
      await settleOrFail(
        tester,
        done: () => find
            .textContaining('2 items aren’t backed up yet')
            .evaluate()
            .isNotEmpty,
        what: 'the count of what waits',
      );
      expect(
        find.textContaining('Shared items still being added'),
        findsNothing,
      );
    });

    testWidgets('another account on the same phone starts with no ledger', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex, failed: 2));
      final alexFile = ledgerOf(alex);
      await start(tester, silentNetwork(), production: true);
      await openBackup(tester);
      await real_(tester, const Duration(milliseconds: 100));
      await backToLibrary(tester);
      final before = alexFile.readAsBytesSync();

      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await settle(
        tester,
        done: () => find.text('Library for Bea').evaluate().isNotEmpty,
      );
      await elapse(tester);
      await openBackup(tester);

      expect(find.text('Backup is not set up on this phone'), findsOneWidget);
      expect(ledgerOf(bea).existsSync(), isFalse);
      expect(alexFile.readAsBytesSync(), before);
      final held_ = await heldAfterClose(tester, alexFile);
      expect(held_ ?? false, isFalse);
    });

    testWidgets(
      'a session ended by a 401 removes the page and releases the file',
      (tester) async {
        final albums = Completer<http.Response>();
        final client = MockClient((request) async {
          if (request.url.path == '/api/photos/v1/albums') return albums.future;
          if (request.url.path == '/oauth/token') {
            return http.Response(
              jsonEncode({'error': 'invalid_grant'}),
              400,
              headers: {'content-type': 'application/json'},
            );
          }
          return http.Response('{}', 404);
        });
        await arrange(tester, tokenClient: client);
        await tester.runAsync(() => enrol(alex, failed: 1));
        final file = ledgerOf(alex);
        await start(tester, client, production: true);
        await tester.tap(
          find.descendant(
            of: find.byType(NavigationBar),
            matching: find.text('Albums'),
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(seconds: 1));
        // Only what the person asks for ends the session.
        await tester.tap(find.text('Shared with me'));
        await tester.pump();
        await tester.tap(
          find.descendant(
            of: find.byType(NavigationBar),
            matching: find.text('Library'),
          ),
        );
        await tester.pumpAndSettle();
        await openBackup(tester);
        await real_(tester, const Duration(milliseconds: 100));
        expect(find.text('1 item couldn’t be backed up'), findsOneWidget);
        final during = await tester.runAsync(() => held(file));

        albums.complete(
          http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          ),
        );
        await settle(
          tester,
          done: () => find.textContaining('Signed out').evaluate().isNotEmpty,
        );
        final after = await heldAfterClose(tester, file);

        expect(find.byType(PhotosBackupPage), findsNothing);
        expect(
          file.existsSync(),
          isTrue,
          reason: 'the history outlives sign-out',
        );
        if (during == null) return;
        expect(during, isTrue);
        expect(after, isFalse);
        client.close();
      },
    );

    testWidgets(
      'a reauthentication of the same account keeps the page and its ledger',
      (tester) async {
        platform(TargetPlatform.android);
        final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
        final identity = FakeServer(
          JsonWebKey.generate('RS256', keyBitLength: 2048),
        )..browser = browser;
        final client = MockClient((request) async {
          final path = request.url.path;
          if (path == '/api/photos/v1/timeline/buckets') {
            return http.Response(
              jsonEncode({'buckets': <Object>[]}),
              200,
              headers: {'content-type': 'application/json'},
            );
          }
          if (path == '/api/photos/v1/albums') {
            return http.Response(
              jsonEncode({'items': <Object>[], 'next_cursor': null}),
              200,
              headers: {'content-type': 'application/json'},
            );
          }
          final copy = http.Request(request.method, request.url)
            ..headers.addAll(request.headers)
            ..bodyBytes = request.bodyBytes;
          return http.Response.fromStream(await identity.client.send(copy));
        });
        await arrange(tester);
        await tester.runAsync(() => enrol(alex, failed: 2));
        final file = ledgerOf(alex);
        await start(
          tester,
          client,
          production: true,
          browser: browser,
          realLibrary: true,
        );
        await openBackup(tester);
        await settleOrFail(
          tester,
          done: () =>
              find.text('2 items couldn’t be backed up').evaluate().isNotEmpty,
          what: 'what the ledger says',
        );
        await tester.pumpAndSettle();
        expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
        final before = tester
            .widget<SignedInScreen>(
              find.byType(SignedInScreen, skipOffstage: false),
            )
            .session;

        tester
            .widget<PhotosLibraryScreen>(
              find.byType(PhotosLibraryScreen, skipOffstage: false),
            )
            .onReauthenticate!();
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(
          tester,
          done: () => find
              .text('Sign in again to view your library')
              .evaluate()
              .isEmpty,
        );
        final after = tester
            .widget<SignedInScreen>(
              find.byType(SignedInScreen, skipOffstage: false),
            )
            .session;

        expect(identical(after, before), isFalse, reason: 'a new session');
        expect(after.record.accountKey, before.record.accountKey);
        expect(find.byType(PhotosBackupPage), findsOneWidget);
        expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
        await tester.tap(
          find.byKey(const ValueKey('photos-backup-retry-failed')),
        );
        await retried(tester, file);
        await elapse(tester);
        client.close();
      },
    );
  });
  group('signing in again from the backup screen', () {
    final made = <_SpyBackup>[];
    late FakeBrowser browser;

    setUp(made.clear);

    final signIn = find.byKey(const ValueKey('photos-backup-sign-in'));
    final inDialog = find.descendant(
      of: find.byType(SignInPanel),
      matching: find.widgetWithText(FilledButton, 'Sign in'),
    );

    /// The Backup screen of Alex, paused because a run was refused the sign-in.
    Future<void> paused(WidgetTester tester, {String? signedInAs}) async {
      browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
        signedInSubject: signedInAs,
      )..browser = browser;
      await arrange(tester);
      await tester.runAsync(() => enrol(alex));
      await start(
        tester,
        identity.client,
        browser: browser,
        backupBuilder: (session, isCurrent) {
          final backup = _SpyBackup(
            session: session,
            directories: AccountDirectories(phone.accounts),
            httpClient: silentNetwork(),
            isCurrent: isCurrent,
          );
          made.add(backup);
          return backup;
        },
      );
      await openBackup(tester);
      made.single.endSignedOut();
      await tester.pumpAndSettle();
      expect(tester.widget(signIn), isA<FilledButton>());
    }

    testWidgets('signs in here, keeps the page and starts one run on the new '
        'sign-in', (tester) async {
      await paused(tester);
      final page = tester.state(find.byType(PhotosBackupPage));

      await tester.tap(signIn);
      await tester.tap(signIn, warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(find.byType(SignInPanel), findsOneWidget);
      expect(find.text('Sign in again to carry on backing up'), findsOneWidget);
      await tester.tap(inDialog);
      await settle(tester, done: () => made.length == 2 && made.last.runs > 0);

      expect(
        identical(tester.state(find.byType(PhotosBackupPage)), page),
        isTrue,
      );
      expect(made.first.runs, 0);
      expect(made.first.closes, 1);
      expect(made.last.runs, 1);
      expect(signIn, findsNothing);
    });

    testWidgets('a cancelled sign-in runs nothing and leaves the button', (
      tester,
    ) async {
      await paused(tester);

      await tester.tap(signIn);
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Cancel sign-in'));
      await tester.pumpAndSettle();

      expect(made.single.runs, 0);
      expect(made.single.closes, 0);
      expect(tester.widget<FilledButton>(signIn).onPressed, isNotNull);
    });

    testWidgets('a sign-in the app cannot open yet leaves the button', (
      tester,
    ) async {
      await paused(tester);
      await tester.tap(signIn);
      await tester.pumpAndSettle();
      final panel = tester.widget<SignInPanel>(find.byType(SignInPanel));
      final next = AccountSession(
        record: alex.record,
        server: alex.server,
        tokens: alex.tokens,
      );

      // Something else is being saved when the new sign-in arrives.
      panel.flow.hold(true);
      panel.onSignedIn(next);
      await tester.pumpAndSettle();
      panel.flow.hold(false);
      await tester.pumpAndSettle();

      expect(made.single.runs, 0);
      expect(tester.widget<FilledButton>(signIn).onPressed, isNotNull);
    });

    testWidgets('another account is refused with what to do', (tester) async {
      await paused(tester, signedInAs: 'stube:identity:account:someone-else');

      await tester.tap(signIn);
      await tester.pumpAndSettle();
      await tester.tap(inDialog);
      await settle(
        tester,
        done: () => find
            .textContaining('That was a different account')
            .evaluate()
            .isNotEmpty,
      );

      expect(
        find.text(
          'That was a different account. Sign in as ${alex.record.name} to '
          'carry on this phone’s backup.',
        ),
        findsOneWidget,
      );
      expect(made.single.runs, 0);
      expect(made.single.closes, 0);
      await tester.tap(find.byTooltip('Cancel sign-in'));
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(signIn).onPressed, isNotNull);
    });
  });

  group('the system schedule of the automatic choice', () {
    const channel = MethodChannel(BackgroundTasks.channelName);
    late List<String> asked;

    setUp(() {
      asked = [];
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            asked.add(call.method);
            return null;
          });
    });
    tearDown(() {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);
    });

    testWidgets('a_saved_choice_is_asked_for_when_the_account_shows', (
      tester,
    ) async {
      await arrange(tester);
      chooseAutomatic(alex);

      await start(tester, silentNetwork(), backgroundTasks: BackgroundTasks());
      for (var i = 0; i < 80 && asked.isEmpty; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }

      expect(asked, ['schedule']);
    });

    testWidgets('without_a_choice_the_requests_are_taken_back_once', (
      tester,
    ) async {
      await arrange(tester);

      await start(tester, silentNetwork(), backgroundTasks: BackgroundTasks());
      for (var i = 0; i < 80 && asked.isEmpty; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }
      await real_(tester, const Duration(milliseconds: 100));

      expect(asked, ['cancel']);
    });

    testWidgets('signing_the_only_account_out_takes_the_requests_back', (
      tester,
    ) async {
      await arrange(tester);
      chooseAutomatic(alex);
      await start(tester, silentNetwork(), backgroundTasks: BackgroundTasks());
      for (var i = 0; i < 80 && asked.isEmpty; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }
      expect(asked, ['schedule']);
      sessionsMade.sessions.remove(bea);

      final screen = tester.widget<SignedInScreen>(find.byType(SignedInScreen));
      unawaited(screen.onSignOut!(screen.session));
      await settle(
        tester,
        done: () => find.byType(SignedInScreen).evaluate().isEmpty,
      );
      for (var i = 0; i < 40 && asked.length < 2; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }

      expect(asked, ['schedule', 'cancel']);
    });

    for (final chosen in [true, false]) {
      testWidgets('after the app signs the account out and the same person '
          'signs in, the schedule follows the saved choice: $chosen', (
        tester,
      ) async {
        final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
        final identity = FakeServer(
          JsonWebKey.generate('RS256', keyBitLength: 2048),
        )..browser = browser;
        await arrange(tester);
        chooseAutomatic(alex);
        if (!chosen) {
          final scope = backupScopeFor(
            alex.record.server,
            alex.record.accountId,
          );
          await tester.runAsync(
            () =>
                AutomaticBackupSwitch(durableOf(alex), scope).write(on: false),
          );
        }
        final before = chosen ? 'schedule' : 'cancel';
        await start(
          tester,
          identity.client,
          browser: browser,
          backgroundTasks: BackgroundTasks(),
        );
        for (var i = 0; i < 80 && asked.isEmpty; i++) {
          await real_(tester, const Duration(milliseconds: 25));
        }
        expect(asked, [before]);
        sessionsMade.sessions.remove(bea);

        final screen = tester.widget<SignedInScreen>(
          find.byType(SignedInScreen),
        );
        unawaited(screen.onAuthenticationFailure!(screen.session));
        final signIn = find.widgetWithText(FilledButton, 'Sign in');
        await settle(tester, done: () => signIn.evaluate().isNotEmpty);
        for (var i = 0; i < 40 && asked.length < 2; i++) {
          await real_(tester, const Duration(milliseconds: 25));
        }
        expect(asked, [before, 'cancel']);
        asked.clear();

        await tester.tap(signIn);
        await settle(
          tester,
          done: () => find.byType(SignedInScreen).evaluate().isNotEmpty,
        );
        for (var i = 0; i < 80 && asked.isEmpty; i++) {
          await real_(tester, const Duration(milliseconds: 25));
        }
        await real_(tester, const Duration(milliseconds: 100));

        expect(asked, [before]);
      });
    }

    testWidgets('signing in again in place never takes the schedule back', (
      tester,
    ) async {
      final browser = FakeBrowser()..answer = FakeBrowser.approveOwn;
      final identity = FakeServer(
        JsonWebKey.generate('RS256', keyBitLength: 2048),
      )..browser = browser;
      final client = MockClient((request) async {
        if (request.url.path == '/api/photos/v1/timeline/buckets') {
          return http.Response(
            jsonEncode({'buckets': <Object>[]}),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        final copy = http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = request.bodyBytes;
        return http.Response.fromStream(await identity.client.send(copy));
      });
      await arrange(tester);
      chooseAutomatic(alex);
      await start(
        tester,
        client,
        browser: browser,
        realLibrary: true,
        backgroundTasks: BackgroundTasks(),
      );
      for (var i = 0; i < 80 && asked.isEmpty; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }
      final before = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;

      tester
          .widget<PhotosLibraryScreen>(find.byType(PhotosLibraryScreen))
          .onReauthenticate!();
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () =>
            find.text('Sign in again to view your library').evaluate().isEmpty,
      );
      for (var i = 0; i < 80 && asked.length < 2; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }

      final after = tester
          .widget<SignedInScreen>(find.byType(SignedInScreen))
          .session;
      expect(identical(after, before), isFalse, reason: 'a new session');
      expect(asked, isNot(contains('cancel')));
    });

    testWidgets('a_refused_schedule_is_asked_again_on_the_return', (
      tester,
    ) async {
      var refuses = true;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            asked.add(call.method);
            if (refuses) throw PlatformException(code: 'schedule_refused');
            return null;
          });
      await arrange(tester);
      chooseAutomatic(alex);
      await start(tester, silentNetwork(), backgroundTasks: BackgroundTasks());
      for (var i = 0; i < 80 && asked.isEmpty; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }
      Future<void> comeBack() async {
        for (final state in const [
          AppLifecycleState.inactive,
          AppLifecycleState.hidden,
          AppLifecycleState.paused,
          AppLifecycleState.hidden,
          AppLifecycleState.inactive,
          AppLifecycleState.resumed,
        ]) {
          tester.binding.handleAppLifecycleStateChanged(state);
        }
        await real_(tester, const Duration(milliseconds: 200));
      }

      refuses = false;
      await comeBack();
      for (var i = 0; i < 80 && asked.length < 2; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }
      expect(asked, ['schedule', 'schedule']);

      // One the system took is not asked for again at every return.
      await comeBack();
      expect(asked, ['schedule', 'schedule']);
    });

    testWidgets('an_android_phone_is_asked_without_being_told_how', (
      tester,
    ) async {
      await arrange(tester);
      chooseAutomatic(alex);

      await start(tester, silentNetwork());
      for (var i = 0; i < 80 && asked.isEmpty; i++) {
        await real_(tester, const Duration(milliseconds: 25));
      }

      expect(asked, ['schedule']);
    }, variant: TargetPlatformVariant.only(TargetPlatform.android));

    group('a choice saved as off is applied again at start', () {
      FakeNativeUploads held() {
        final chunks = Directory.systemTemp.createTempSync('native-start');
        addTearDown(() => chunks.deleteSync(recursive: true));
        return FakeNativeUploads(chunks);
      }

      String keyOf(AccountSession s) =>
          nativeAccountKey(backupScopeFor(s.record.server, s.record.accountId));

      bool bothDropped(FakeNativeUploads uploads) =>
          uploads.stopped.contains((keyOf(alex), true)) &&
          uploads.stopped.contains((keyOf(bea), true));

      testWidgets('for every account that is still signed in', (tester) async {
        await arrange(tester);
        final uploads = held();
        // Alex turned it off and the stop failed; Bea never made the choice.
        final scope = backupScopeFor(alex.record.server, alex.record.accountId);
        await tester.runAsync(
          () => AutomaticBackupSwitch(durableOf(alex), scope).write(on: false),
        );

        await start(
          tester,
          silentNetwork(),
          backgroundTasks: BackgroundTasks(),
          nativeUploads: uploads,
        );
        for (var i = 0; i < 80 && !bothDropped(uploads); i++) {
          await real_(tester, const Duration(milliseconds: 25));
        }

        expect(uploads.stopped, contains((keyOf(alex), true)));
        expect(uploads.stopped, contains((keyOf(bea), true)));
      });

      testWidgets('but not for one that turned it on while the start looked', (
        tester,
      ) async {
        await arrange(tester);
        final uploads = held();
        final scope = backupScopeFor(alex.record.server, alex.record.accountId);
        await tester.runAsync(
          () => AutomaticBackupSwitch(durableOf(alex), scope).write(on: false),
        );
        // Both accounts looked and found it off, so each reaches its sweep. Both are held there
        // until both are there; then the person turns it on for Alex and both go on, so Alex's
        // stop is decided by the question asked right before it.
        var swept = 0;
        final bothLooked = Completer<void>();
        uploads.onSweep = () async {
          if (++swept == 2) {
            await AutomaticBackupSwitch(durableOf(alex), scope).write(on: true);
            bothLooked.complete();
          }
          await bothLooked.future;
        };

        await start(
          tester,
          silentNetwork(),
          backgroundTasks: BackgroundTasks(),
          nativeUploads: uploads,
        );
        for (
          var i = 0;
          i < 80 && !uploads.stopped.any((s) => s.$1 == keyOf(bea));
          i++
        ) {
          await real_(tester, const Duration(milliseconds: 25));
        }
        await real_(tester, const Duration(milliseconds: 100));

        expect(
          swept,
          2,
          reason: 'both accounts looked before the choice changed',
        );
        expect(uploads.stopped.map((s) => s.$1), contains(keyOf(bea)));
        expect(uploads.stopped.map((s) => s.$1), isNot(contains(keyOf(alex))));
      });

      testWidgets('but not for an account that has it on', (tester) async {
        await arrange(tester);
        final uploads = held();
        chooseAutomatic(alex);

        await start(
          tester,
          silentNetwork(),
          backgroundTasks: BackgroundTasks(),
          nativeUploads: uploads,
        );
        for (var i = 0; i < 80 && uploads.stopped.isEmpty; i++) {
          await real_(tester, const Duration(milliseconds: 25));
        }
        await real_(tester, const Duration(milliseconds: 100));

        expect(uploads.stopped.map((s) => s.$1), isNot(contains(keyOf(alex))));
      });
    });

    testWidgets('a_platform_without_a_schedule_asks_for_nothing', (
      tester,
    ) async {
      await arrange(tester);
      chooseAutomatic(alex);

      await start(tester, silentNetwork());
      await real_(tester, const Duration(milliseconds: 200));

      expect(asked, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

    testWidgets('a_build_that_does_not_offer_the_switch_shows_none', (
      tester,
    ) async {
      await arrange(tester);
      await tester.runAsync(() => enrol(alex));
      await start(
        tester,
        silentNetwork(),
        backupBuilder: (s, isCurrent) => PhotosBackup(
          session: s,
          directories: AccountDirectories(phone.accounts),
          httpClient: silentNetwork(),
          isCurrent: isCurrent,
          onAuthenticationFailure: (_) async {},
        ),
      );

      await openBackup(tester);

      expect(find.byType(PhotosBackupPage), findsOneWidget);
      expect(
        find.byKey(const ValueKey('photos-backup-automatic')),
        findsNothing,
      );
    });

    testWidgets(
      'a_platform_with_no_schedule_to_ask_shows_none_even_when_offered',
      (tester) async {
        await arrange(tester);
        await tester.runAsync(() => enrol(alex));
        await start(
          tester,
          silentNetwork(),
          backupBuilder: (s, isCurrent) => PhotosBackup(
            session: s,
            directories: AccountDirectories(phone.accounts),
            httpClient: silentNetwork(),
            isCurrent: isCurrent,
            onAuthenticationFailure: (_) async {},
            offerAutomatic: true,
          ),
        );

        await openBackup(tester);

        expect(find.byType(PhotosBackupPage), findsOneWidget);
        expect(
          find.byKey(const ValueKey('photos-backup-automatic')),
          findsNothing,
        );
      },
    );

    testWidgets(
      'a_build_that_offers_it_shows_the_switch_on_the_backup_screen',
      (tester) async {
        await arrange(tester);
        await tester.runAsync(() => enrol(alex));
        await start(
          tester,
          silentNetwork(),
          backupBuilder: (s, isCurrent) => PhotosBackup(
            session: s,
            directories: AccountDirectories(phone.accounts),
            httpClient: silentNetwork(),
            isCurrent: isCurrent,
            onAuthenticationFailure: (_) async {},
            tasks: BackgroundTasks(),
            offerAutomatic: true,
          ),
        );

        await openBackup(tester);

        expect(
          find.byKey(const ValueKey('photos-backup-automatic')),
          findsOneWidget,
        );
        expect(find.text('Keep backing up automatically'), findsOneWidget);
      },
    );
  });
}
