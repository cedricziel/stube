// The Imports entry and its lifecycle (photos-share-import 4.4c): offered in the account menu
// only when the account's own import queue file holds a batch of the session's binding, over
// nothing but that file (no engine, no network), and gone with the session.

import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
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

void main() {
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

  ImportSessionStamp? stampOf(AccountSession s) => ImportSessionStamp(
    scope: scopeOf(s),
    household: 'h1',
    tokenGeneration: 1,
    aclEpoch: 1,
  );

  Future<void> realFor(WidgetTester tester, Duration d) =>
      tester.runAsync(() => Future<void>.delayed(d)).then((_) => tester.pump());

  Future<void> start(
    WidgetTester tester, {
    bool withStamp = true,
    bool production = false,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        createSessions: (base) => _Sessions(base, phone.secrets, [alex, bea]),
        libraryContentBuilder: (s) => ListView(
          key: const ValueKey<String>('photos-library-scroll'),
          children: [Text('Library for ${s.record.name}')],
        ),
        openImportQueue: production ? null : open,
        importStamp: withStamp ? stampOf : null,
      ),
    );
    await settle(
      tester,
      done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
    );
    await realFor(tester, const Duration(milliseconds: 150));
  }

  Future<void> openMenu(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
  }

  final importsEntry = find.widgetWithText(TextButton, 'Imports');

  setUp(() {
    opens = [];
    queues = [];
  });

  Future<void> arrange(WidgetTester tester) async {
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    final accounts = (await tester.runAsync(() async {
      final second = serverAt(_secondServer, name: 'Second server');
      final servers = [serverAt(home, name: 'Home server'), second];
      final manager = phone.sessions();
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

  testWidgets(
    'production has no binding yet, so nothing is opened or offered',
    (tester) async {
      await arrange(tester);
      await tester.runAsync(
        () => seedQueue(queueOf(alex), scopeOf(alex), batches: [('b1', 'h1')]),
      );
      await start(tester, withStamp: false, production: true);

      await openMenu(tester);

      expect(importsEntry, findsNothing);
      expect(opens, isEmpty);
    },
  );

  testWidgets('a queue with no batch of the household is not offered', (
    tester,
  ) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(queueOf(alex), scopeOf(alex), batches: [('x', 'h2')]),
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
          batches: [('b1', 'h1'), ('x', 'h2')],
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

      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(ImportQueueScreen), findsNothing);
      expect(find.text('Library for Alex'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('another account never sees the first one\'s imports and the '
      'first one\'s queue is closed', (tester) async {
    await arrange(tester);
    await tester.runAsync(
      () => seedQueue(queueOf(alex), scopeOf(alex), batches: [('b1', 'h1')]),
    );
    await start(tester);
    await openMenu(tester);
    expect(importsEntry, findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bea on $_secondServer'));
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
      () => seedQueue(queueOf(alex), scopeOf(alex), batches: [('b1', 'h1')]),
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
}
