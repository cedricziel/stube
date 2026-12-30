// The Imports entry and its lifecycle (photos-share-import 4.4c): offered in the account menu
// only when the account's own import queue file holds a batch of the session's binding, over
// nothing but that file (no engine, no network), and gone with the session.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';

import 'import/queue_file_support.dart';
import 'support/app_fixture.dart';

const _secondServer = 'https://second.example.org';

/// The household of the fixture accounts' tokens.
const _household = 'stube:identity:household:h1';

/// A keystore whose delete can be held, to stand in the window between a server-confirmed
/// revocation and the token manager forgetting the household.
class _HoldingSecrets extends FakeSecrets {
  Completer<void>? holdDelete;
  Completer<void>? deleting;

  @override
  Future<void> delete(String key) async {
    if (deleting?.isCompleted == false) deleting!.complete();
    await holdDelete?.future;
    await super.delete(key);
  }
}

class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;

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
  late List<(File, AccountScope)> opens;
  late List<ImportQueue> queues;

  File queueOf(AccountSession s) => importQueueFileFor(
    AccountDirectories(phone.accounts)
        .durableFor(s.record.server, s.record.accountId),
  );

  AccountScope scopeOf(AccountSession s) =>
      backupScopeFor(s.record.server, s.record.accountId);

  Future<ImportQueue?> open(File file, AccountScope scope) async {
    opens.add((file, scope));
    final q = await openExistingImportQueue(file, scope);
    if (q != null) queues.add(q);
    return q;
  }

  Future<bool> closed(ImportQueue q) async {
    try {
      await q.batches();
      return false;
    } on Object {
      return true;
    }
  }

  // What a test changes to move the binding it injects; the app's own (the live token) is used
  // unless a test asks to inject.
  var generation = 1;
  var injectedHousehold = _household;
  var injectedGone = false;
  ImportSessionStamp? injected(AccountSession s) => injectedGone
      ? null
      : ImportSessionStamp(
          scope: scopeOf(s),
          household: injectedHousehold,
          tokenGeneration: generation,
          aclEpoch: 1,
        );

  Future<void> realFor(WidgetTester tester, Duration d) =>
      tester.runAsync(() => Future<void>.delayed(d)).then((_) => tester.pump());

  Widget app({required bool inject}) => StubeApp(
    httpClient: silentNetwork(),
    openStorage: phone.open,
    secrets: phone.secrets,
    createSessions: (base) => _Sessions(base, phone.secrets, [alex, bea]),
    libraryContentBuilder: (s) => ListView(
      key: const ValueKey<String>('photos-library-scroll'),
      children: [Text('Library for ${s.record.name}')],
    ),
    openImportQueue: open,
    importStamp: inject ? injected : null,
  );

  Future<void> start(WidgetTester tester, {bool inject = false}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app(inject: inject));
    await settle(
      tester,
      done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
    );
    await realFor(tester, const Duration(milliseconds: 150));
  }

  /// Opens Settings, unless a page opened from it was just left and it is still there.
  Future<void> openMenu(WidgetTester tester) async {
    if (find
        .byKey(const ValueKey<String>('photos-settings'))
        .evaluate()
        .isNotEmpty) {
      return;
    }
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
  }

  final importsEntry = find.widgetWithText(ListTile, 'Shared photos');

  setUp(() {
    opens = [];
    queues = [];
    generation = 1;
    injectedHousehold = _household;
    injectedGone = false;
  });

  Future<void> arrange(
    WidgetTester tester, {
    FakeSecrets? secrets,
    http.Client? tokenClient,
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
              secrets: secrets ?? phone.secrets,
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

  testWidgets('a phone with no queue file offers nothing and makes none', (
    tester,
  ) async {
    await arrange(tester);
    final before = phone.files();
    await start(tester);

    await openMenu(tester);

    expect(importsEntry, findsNothing);
    expect(opens, hasLength(1));
    expect(queueOf(alex).existsSync(), isFalse);
    expect(phone.files(), before);
  });

  testWidgets('a queue with no batch of the household is not offered', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('x', 'stube:identity:household:h2')],
      ),
    );
    await start(tester);

    await openMenu(tester);

    expect(importsEntry, findsNothing);
    await realFor(tester, const Duration(milliseconds: 100));
    expect(await tester.runAsync(() => closed(queues.single)), isTrue);
  });

  testWidgets(
    'a real batch is offered and shown read-only, then closed on leaving',
    (tester) async {
      await arrange(tester);
      await tester.runAsync(
        () => seedQueue(
          queueOf(alex),
          scopeOf(alex),
          batches: [('b1', _household), ('x', 'stube:identity:household:h2')],
        ),
      );
      await start(tester);

      await openMenu(tester);
      expect(importsEntry, findsOneWidget);
      await tester.tap(importsEntry);
      await tester.pumpAndSettle();
      await realFor(tester, const Duration(milliseconds: 100));
      await tester.pumpAndSettle();

      expect(find.byType(ImportQueueScreen), findsOneWidget);
      expect(find.byType(ImportProgressRow), findsOneWidget);
      expect(find.widgetWithText(TextButton, 'Cancel'), findsNothing);
      expect(find.widgetWithText(TextButton, 'Resume'), findsNothing);
      expect(opens.single.$1.path, queueOf(alex).path);
      expect(opens.single.$2, scopeOf(alex));

      await backToLibrary(tester);
      expect(find.byType(ImportQueueScreen), findsNothing);
      expect(find.text('Library for Alex'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('another account never sees the first one\'s imports and the '
      'first one\'s queue is closed', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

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
    await realFor(tester, const Duration(milliseconds: 150));
    await openMenu(tester);

    expect(importsEntry, findsNothing);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
    expect(queues, hasLength(1));
    expect(queueOf(bea).existsSync(), isFalse);
  });

  testWidgets('the app going away closes the queue it opened', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);
    expect(await tester.runAsync(() => closed(queues.single)), isFalse);

    await tester.pumpWidget(const SizedBox());
    await realFor(tester, const Duration(milliseconds: 100));

    expect(await tester.runAsync(() => closed(queues.single)), isTrue);
    expect(tester.takeException(), isNull);
  });

  Future<void> resume(WidgetTester tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump();
    await realFor(tester, const Duration(milliseconds: 150));
    await tester.pumpAndSettle();
  }

  Future<void> openImportsScreen(WidgetTester tester) async {
    await openMenu(tester);
    await tester.tap(importsEntry);
    await tester.pumpAndSettle();
    await realFor(tester, const Duration(milliseconds: 100));
    await tester.pumpAndSettle();
  }

  testWidgets('the live token\'s household is the binding: a batch of that '
      'household is offered and no other', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [
          ('mine', _household),
          ('theirs', 'stube:identity:household:h2'),
        ],
      ),
    );
    await start(tester);

    await openImportsScreen(tester);

    expect(find.byType(ImportProgressRow), findsOneWidget);
  });

  testWidgets('another household of the same session retires the screen and '
      'the entry, closes the queue and shows nothing of the old binding', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household), ('b2', 'stube:identity:household:h2')],
      ),
    );
    await start(tester, inject: true);
    await openImportsScreen(tester);
    expect(find.byType(ImportProgressRow), findsOneWidget);

    injectedHousehold = 'stube:identity:household:h2';
    await resume(tester);

    expect(find.byType(ImportQueueScreen), findsNothing);
    expect(find.byType(ImportProgressRow), findsNothing);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
    // The other household's own batch is a new holder over the same file.
    await openImportsScreen(tester);
    expect(find.byType(ImportProgressRow), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a token generation that moves retires the screen', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openImportsScreen(tester);
    expect(find.byType(ImportQueueScreen), findsOneWidget);

    generation = 2;
    await resume(tester);

    expect(find.byType(ImportQueueScreen), findsNothing);
    // The screen was opened from Settings, which is still there.
    await backToLibrary(tester);
    expect(find.text('Library for Alex'), findsOneWidget);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
  });

  testWidgets('a binding that goes away (signed out, revoked) retires the '
      'screen and hides the entry', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openImportsScreen(tester);
    expect(find.byType(ImportQueueScreen), findsOneWidget);

    injectedGone = true;
    await resume(tester);

    expect(find.byType(ImportQueueScreen), findsNothing);
    await openMenu(tester);
    expect(importsEntry, findsNothing);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
  });

  testWidgets('an entry in an open menu goes when its binding does', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);

    injectedGone = true;
    await resume(tester);

    expect(importsEntry, findsNothing);
  });

  testWidgets('a switch of account leaves no screen and no open queue of the '
      'first', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester);
    await openImportsScreen(tester);
    await backToLibrary(tester);
    await openMenu(tester);
    await tester.tap(
      find.byKey(ValueKey<String>('photos-account:Bea on $_shownSecondServer')),
    );
    await settle(
      tester,
      done: () => find.text('Library for Bea').evaluate().isNotEmpty,
    );
    await elapse(tester);
    await realFor(tester, const Duration(milliseconds: 150));

    expect(find.byType(ImportQueueScreen), findsNothing);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
  });

  testWidgets('a rebuild alone, with no resume, retires a screen whose binding '
      'moved', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openImportsScreen(tester);
    expect(find.byType(ImportQueueScreen), findsOneWidget);

    generation = 2;
    await tester.pumpWidget(app(inject: true));
    await tester.pumpAndSettle();

    expect(find.byType(ImportQueueScreen), findsNothing);
  });

  testWidgets(
    'a revocation the server confirmed hides the entry and retires the '
    'screen at once, while the household is still held, and never flaps '
    'back',
    (tester) async {
      var revoke = false;
      final secrets = _HoldingSecrets();
      await arrange(
        tester,
        secrets: secrets,
        tokenClient: MockClient(
          (_) async => revoke
              ? http.Response(
                  '{"error":"invalid_grant"}',
                  400,
                  headers: {'content-type': 'application/json'},
                )
              : http.Response('{}', 404),
        ),
      );
      await tester.runAsync(
        () => seedQueue(
          queueOf(alex),
          scopeOf(alex),
          batches: [('b1', _household)],
        ),
      );
      await start(tester);
      await openImportsScreen(tester);
      expect(find.byType(ImportQueueScreen), findsOneWidget);
      final reads = opens.length;

      // The server revokes; the keystore's delete is held, as a slow keystore does.
      revoke = true;
      late Future<String?> refreshing;
      await tester.runAsync(() async {
        // Gates the real token manager waits on are made in the real zone.
        secrets
          ..holdDelete = Completer<void>()
          ..deleting = Completer<void>();
        refreshing = alex.tokens.refresh();
        await secrets.deleting!.future.timeout(const Duration(seconds: 5));
      });

      // The window: revoked as far as the server goes, the household still in memory.
      expect(alex.tokens.serverConfirmedRevocation, isTrue);
      expect(alex.tokens.household, isNotNull);
      await resume(tester);
      expect(find.byType(ImportQueueScreen), findsNothing);
      await openMenu(tester);
      expect(importsEntry, findsNothing);
      expect(opens, hasLength(reads), reason: 'no new queue read is started');
      expect(await tester.runAsync(() => closed(queues.first)), isTrue);

      // The delete ends: the household clears and nothing comes back.
      await tester.runAsync(() async {
        secrets.holdDelete!.complete();
        await refreshing;
      });
      expect(alex.tokens.household, isNull);
      await resume(tester);
      expect(importsEntry, findsNothing);
      expect(find.byType(ImportQueueScreen), findsNothing);
      expect(opens, hasLength(reads));
    },
  );

  // A token endpoint that counts every request it gets and answers a household exchange.
  const h2 = 'stube:identity:household:h2';
  String segment(Map<String, Object?> json) =>
      base64Url.encode(utf8.encode(jsonEncode(json))).replaceAll('=', '');
  late List<Map<String, String>> tokenRequests;
  http.Client countingClient() => MockClient((request) async {
    tokenRequests.add(request.bodyFields);
    if (request.bodyFields['household'] == h2) {
      return http.Response(
        jsonEncode({
          'refresh_token': 'refresh-rotated',
          'access_token':
              'e30.${segment({'sub': 'alex', 'sid': 'session-1', 'hh': h2})}.sig',
          'expires_in': 3600,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    return http.Response('{}', 404);
  });

  Finder rows() => find.byType(ImportProgressRow);

  testWidgets('viewing makes no request: entry, screen, menu and resume never '
      'touch the token endpoint', (tester) async {
    tokenRequests = [];
    await arrange(tester, tokenClient: countingClient());
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester);

    await openImportsScreen(tester);
    await resume(tester);
    await backToLibrary(tester);
    await openMenu(tester);
    await resume(tester);

    expect(tokenRequests, isEmpty);
  });

  testWidgets('a household switch the token really made retires the old screen '
      'and shows only the new household, whatever the stored record says', (
    tester,
  ) async {
    tokenRequests = [];
    await arrange(tester, tokenClient: countingClient());
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('a1', _household), ('c1', h2), ('c2', h2)],
      ),
    );
    await start(tester);
    await openImportsScreen(tester);
    expect(rows(), findsOneWidget);
    expect(alex.record.household, _household);

    final switched = await tester.runAsync(
      () => alex.tokens.switchHousehold(h2),
    );
    expect(switched, HouseholdSwitch.switched);
    expect(alex.tokens.household, h2);
    // The stored record still names the old household: it is not the binding.
    expect(alex.record.household, _household);
    final requestsBefore = tokenRequests.length;
    await resume(tester);

    expect(find.byType(ImportQueueScreen), findsNothing);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
    await openImportsScreen(tester);
    expect(rows(), findsNWidgets(2));
    expect(tokenRequests, hasLength(requestsBefore));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a token whose household is gone offers nothing and shows '
      'nothing of the old one', (tester) async {
    tokenRequests = [];
    await arrange(tester, tokenClient: countingClient());
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('a1', _household)],
      ),
    );
    await start(tester);
    await openImportsScreen(tester);
    expect(rows(), findsOneWidget);

    await tester.runAsync(() async {
      await phone.secrets.delete(phone.secretKeyOf(alex.record.accountId));
      expect(await alex.tokens.switchHousehold(h2), HouseholdSwitch.failed);
    });
    expect(alex.tokens.household, isNull);
    // The stored record still names a household; it must not stand in.
    expect(alex.record.household, _household);
    await resume(tester);

    expect(find.byType(ImportQueueScreen), findsNothing);
    await openMenu(tester);
    expect(importsEntry, findsNothing);
  });

  testWidgets('a menu opened with the entry shown and a binding that moves '
      'before the tap does not push the old binding\'s screen', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household), ('b2', h2)],
      ),
    );
    await start(tester, inject: true);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);

    // No resume and no rebuild between the change and the tap.
    injectedHousehold = h2;
    await tester.tap(importsEntry);
    // The very next frame: not even a moment on screen.
    await tester.pump();
    expect(find.byType(ImportQueueScreen, skipOffstage: false), findsNothing);
    await tester.pumpAndSettle();
    await realFor(tester, const Duration(milliseconds: 100));
    await tester.pumpAndSettle();

    expect(find.byType(ImportQueueScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a menu opened with the entry shown and a binding that ends '
      'before the tap pushes nothing', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);

    injectedGone = true;
    await tester.tap(importsEntry);
    await tester.pump();
    expect(find.byType(ImportQueueScreen, skipOffstage: false), findsNothing);
    await tester.pumpAndSettle();

    expect(find.byType(ImportQueueScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the viewer offers no action: no Cancel, Resume or retry', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household), ('b2', _household)],
      ),
    );
    await start(tester);
    await openImportsScreen(tester);

    expect(rows(), findsNWidgets(2));
    for (final label in ['Cancel', 'Resume', 'Retry', 'Discard']) {
      expect(find.widgetWithText(TextButton, label), findsNothing);
      expect(find.widgetWithText(FilledButton, label), findsNothing);
      expect(find.widgetWithText(OutlinedButton, label), findsNothing);
    }
  });

  // The household whose batches exist in these tests; the app starts on the other one.
  const other = 'stube:identity:household:h2';

  // The account menu is the only place AppRoot puts the entry: it always supplies a Library, so
  // the details tile (the no-Library layout) is not reachable through the app. The open menu
  // is: a resume does not rebuild it, so it has to hear the holder change itself.
  testWidgets('an account menu that is already open gets the entry on a resume '
      'that moves to a household with batches, and loses it again', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(queueOf(alex), scopeOf(alex), batches: [('b2', other)]),
    );
    await start(tester, inject: true);
    await openMenu(tester);
    expect(importsEntry, findsNothing);

    injectedHousehold = other;
    await resume(tester);
    expect(importsEntry, findsOneWidget, reason: 'the open menu follows it');

    injectedHousehold = _household;
    await resume(tester);
    expect(importsEntry, findsNothing);
    expect(await tester.runAsync(() => closed(queues.first)), isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an open menu loses the entry when the binding ends on a '
      'resume', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);

    injectedGone = true;
    await resume(tester);
    expect(importsEntry, findsNothing);

    injectedGone = false;
    await resume(tester);
    expect(
      importsEntry,
      findsOneWidget,
      reason: 'and a binding that comes back',
    );
  });

  testWidgets('a resume with the same binding keeps the entry and the same '
      'holder: nothing is opened again', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(
        queueOf(alex),
        scopeOf(alex),
        batches: [('b1', _household)],
      ),
    );
    await start(tester, inject: true);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);
    final reads = opens.length;

    await resume(tester);
    await resume(tester);

    expect(importsEntry, findsOneWidget);
    expect(opens, hasLength(reads), reason: 'the same holder, not a new one');
    expect(await tester.runAsync(() => closed(queues.single)), isFalse);
  });
}
