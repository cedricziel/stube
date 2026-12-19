// The Backup screen's entry and lifecycle (mobile-apps 18.1c): reachable from the account menu,
// bound to the pinned account's own ledger on this phone, and gone when that session ends.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_backup_page.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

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

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    sessions.removeWhere(
      (c) => c.record.accountKey == session.record.accountKey,
    );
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

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late Phone phone;
  late AccountSession alex;
  late AccountSession bea;
  late _Opens opens;

  File ledgerOf(AccountSession s) => File(
    '${AccountDirectories(phone.accounts).durableFor(s.record.server, s.record.accountId).path}/$backupLedgerFileName',
  );

  /// Gives [s] an enrolled device with [failed] failed items, as the backup engine will.
  Future<void> enrol(AccountSession s, {int failed = 0}) async {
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
    await ledger.close();
  }

  Future<void> start(WidgetTester tester, http.Client client) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: client,
        openStorage: phone.open,
        secrets: phone.secrets,
        createSessions: (base) => _Sessions(base, phone.secrets, [alex, bea]),
        libraryContentBuilder: (s) => ListView(
          key: const ValueKey<String>('photos-library-scroll'),
          children: [Text('Library for ${s.record.name}')],
        ),
        openBackupLedger: opens.open,
      ),
    );
    await settle(
      tester,
      done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
    );
  }

  Future<void> real_(WidgetTester tester, Duration d) =>
      tester.runAsync(() => Future<void>.delayed(d)).then((_) => tester.pump());

  Future<void> openBackup(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Backup'));
    // The page reads files, which only a real clock completes; it shows a spinner meanwhile.
    await tester.pump(const Duration(milliseconds: 400));
    await real_(tester, const Duration(milliseconds: 150));
    await tester.pump(const Duration(milliseconds: 400));
  }

  setUp(() => opens = _Opens());

  Future<void> arrange(WidgetTester tester, {http.Client? tokenClient}) async {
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
      final a =
          (await manager.adopt(servers.first, signedIn())) as SessionAdopted;
      final b = (await manager.adopt(
        second,
        signedIn(
          account: 'stube:identity:account:bea',
          name: 'Bea',
          refresh: 'refresh-bea',
          sid: 'session-bea',
        ),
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

  testWidgets(
    'a phone with no enrollment says it is not set up and writes nothing',
    (tester) async {
      await arrange(tester);
      final before = phone.files();
      await start(tester, silentNetwork());

      await openBackup(tester);

      expect(find.byType(PhotosBackupPage), findsOneWidget);
      expect(find.text('Backup is not set up on this phone'), findsOneWidget);
      expect(find.textContaining('up to date'), findsNothing);
      expect(opens.files, isEmpty);
      expect(ledgerOf(alex).existsSync(), isFalse);
      expect(phone.files(), before);

      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(PhotosBackupPage), findsNothing);
      expect(find.text('Library for Alex'), findsOneWidget);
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

      expect(find.text('Failed (2)'), findsOneWidget);
      expect(opens.files, [ledgerOf(alex).path]);
      expect(
        opens.scopes.single,
        backupScopeFor(alex.record.server, alex.record.accountId),
      );

      await tester.pageBack();
      await tester.pumpAndSettle();

      expect(find.byType(PhotosBackupPage), findsNothing);
      expect(
        await tester.runAsync(() => opens.closed(opens.ledgers.single)),
        isTrue,
      );
    },
  );

  testWidgets('another account never sees the first one’s enrollment', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(() => enrol(alex, failed: 2));
    await start(tester, silentNetwork());
    await openBackup(tester);
    await real_(tester, const Duration(milliseconds: 100));
    await tester.pageBack();
    await tester.pumpAndSettle();
    opens.files.clear();

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bea on $_secondServer'));
    await settle(
      tester,
      done: () => find.text('Library for Bea').evaluate().isNotEmpty,
    );
    await elapse(tester);
    await openBackup(tester);

    expect(find.text('Backup is not set up on this phone'), findsOneWidget);
    expect(find.textContaining('Failed ('), findsNothing);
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

      await tester.pageBack();
      await tester.pumpAndSettle();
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
        albumsAsked.complete();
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
    await tester.pumpAndSettle();
    await tester.tap(find.text('Load albums'));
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
    expect(find.text('Failed (1)'), findsOneWidget);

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
    expect(find.textContaining('Failed ('), findsNothing);
    expect(
      await tester.runAsync(() => opens.closed(opens.ledgers.single)),
      isTrue,
    );
    client.close();
  });
}
