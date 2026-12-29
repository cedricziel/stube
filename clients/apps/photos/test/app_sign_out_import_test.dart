// The durable import sign-out wired into the real app (photos-share-import sign-out fencing): the
// REAL `AccountSignOutHooks` the app builds its sessions with, run over the real AppRoot, a real
// queue file and real staged bytes in a temp folder, against a fake server. Synthetic data, no
// network, no device. Sharing stays off in the shipped app (no bridge is given there).

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' show MockClient;
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:photos/import/import_sign_out.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/share_import_setup.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/share_snapshot_feed.dart' show shareSignInId;
import 'package:photos/import/staging_area.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/sign_out_import_hook.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart';

import 'import/composition_support.dart' show CompositionWire;
import 'import/share_intake_support.dart' show FakeBridge;
import 'import/staging_support.dart' as staging;
import 'support/app_fixture.dart';

const _secondServer = 'https://second.example.org';
const _household = 'stube:identity:household:h1';

final class _Net extends http.BaseClient {
  _Net(this.wire);

  final http.Client wire;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (request.url.path.startsWith('/api/')) return wire.send(request);
    return Future.value(http.StreamedResponse(const Stream.empty(), 404));
  }
}

class _Sessions extends AccountSessions {
  _Sessions(
    Directory base,
    SecretStore secrets,
    this.sessions,
    AccountSignOutHooks hooks,
  ) : super(base: base, secrets: secrets, hooks: hooks);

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

const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));

List<String> _files(Directory d) => [
  if (d.existsSync())
    for (final e in d.listSync(recursive: true, followLinks: false))
      if (e is File) e.path,
]..sort();

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late Phone phone;
  late AccountSession alex;
  late AccountSession bea;
  late FakeBridge bridge;
  late CompositionWire wire;
  late List<ImportQueue> queues;
  late AccountSignOutHooks hooks;
  late SignOutRuns runs;

  AccountDirectories dirs() => AccountDirectories(phone.accounts);
  Directory durableOf(AccountSession s) =>
      dirs().durableFor(s.record.server, s.record.accountId);
  File queueOf(AccountSession s) => importQueueFileFor(durableOf(s));
  Directory stagingOf(AccountSession s) =>
      Directory('${durableOf(s).path}/import/staging');
  AccountScope scopeOf(AccountSession s) =>
      backupScopeFor(s.record.server, s.record.accountId);

  ImportSessionStamp? stampOf(AccountSession s) => ImportSessionStamp(
    scope: scopeOf(s),
    household: _household,
    tokenGeneration: 1,
    aclEpoch: 1,
  );

  ShareImportSetup setup() => ShareImportSetup(
    bridge: bridge,
    photosModuleOn: (_) => true,
    conditions: () async => _wifi,
    freeSpace: (_) async => 1 << 40,
    openWriter: (executor, scope, {conditions}) async {
      final q = await ImportQueue.open(executor, scope, conditions: conditions);
      queues.add(q);
      return q;
    },
    watchEvery: const Duration(milliseconds: 10),
    stopWait: const Duration(milliseconds: 200),
    newBatchId: () => 'b1',
    // These tests are not about the preparing screen: it would put a moment before Add.
    prepareAfter: const Duration(hours: 1),
  );

  Widget app({ShareImportSetup? shareImport}) => StubeApp(
    httpClient: _Net(wire),
    openStorage: phone.open,
    secrets: phone.secrets,
    createSessionsWithHooks: (base, h) {
      hooks = h;
      return _Sessions(base, phone.secrets, [alex, bea], h);
    },
    libraryContentBuilder: (s) => ListView(
      key: const ValueKey<String>('photos-library-scroll'),
      children: [Text('Library for ${s.record.name}')],
    ),
    importStamp: stampOf,
    shareImport: shareImport,
    signOutRuns: runs,
  );

  Future<void> start(WidgetTester tester, {ShareImportSetup? armed}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app(shareImport: armed));
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox());
      await elapse(tester);
    });
    await settleOrFail(
      tester,
      done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
      what: 'the library',
      timeout: const Duration(seconds: 10),
    );
    await elapse(tester);
  }

  Future<void> arrange(WidgetTester tester, {http.Client? tokenClient}) async {
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(() async {
      await Process.run('chmod', ['-R', '755', phone.root.path]);
      await phone.dispose();
    });
    final accounts = (await tester.runAsync(() async {
      final second = serverAt(_secondServer, name: 'Second server');
      final servers = [serverAt(home, name: 'Home server'), second];
      final manager = phone.sessions(tokenClient: tokenClient);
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

  setUp(() {
    bridge = FakeBridge()..active = null;
    wire = CompositionWire();
    queues = [];
    runs = SignOutRuns();
  });

  // Makes the queue file of [s] as another instance would have, with one batch and its staged
  // bytes; the file is closed again, so this process never opened it. Returns the staged files.
  Future<List<String>> seed(
    WidgetTester tester,
    AccountSession s, {
    String household = 'h1',
  }) async => (await tester.runAsync(() async {
    final file = queueOf(s);
    file.parent.createSync(recursive: true);
    final q = await ImportQueue.open(NativeDatabase(file), scopeOf(s));
    final t = DateTime.utc(2026, 1, 1);
    await q.createBatch(
      id: 'seed',
      owner: scopeOf(s),
      householdId: household,
      createdAt: t,
      confirmedAt: t,
    );
    await q.addItem(
      id: 'seed-i',
      batchId: 'seed',
      part: 'single',
      stagedName: 'seed-file',
      displayName: 'seed.jpg',
      mediaType: 'image/jpeg',
      size: 10,
    );
    final epoch = q.epoch;
    await q.close();
    final area = StagingArea(
      root: stagingOf(s),
      scope: scopeOf(s),
      epoch: epoch,
      freeSpace: () async => 1 << 40,
    );
    await staging.stage(area, 'seed', ['seed-file']);
    return _files(area.accountDirectory);
  }))!;

  // A sign-out carried out by hand the way the app carries one out: its attempt is begun in the
  // ledger, registered for the hook, the REAL hook runs, and the outcome is recorded. Nothing
  // else finishes anything; what the hook left is what the test looks at.
  Future<SignOutRecoveryAttempt> beginAttempt(
    AccountSession s, {
    SignOutCause cause = SignOutCause.explicit,
  }) async {
    final attempt = await AccountSelection(phone.accountsSelectionFile)
        .beginSignOut(
          s.record.accountKey,
          canonicalOrigin(s.record.server).toString(),
          cause: cause,
        );
    runs.register(SignOutRun(s, attempt));
    return attempt;
  }

  Future<bool> hookOnly(
    WidgetTester tester,
    AccountSession s, {
    SignOutCause cause = SignOutCause.explicit,
  }) async => (await tester.runAsync(() async {
    final attempt = await beginAttempt(s, cause: cause);
    final run = runs.forRecord(s.record)!;
    await hooks.cancelScheduledWork(s.record);
    final store = AccountSelection(phone.accountsSelectionFile);
    await store.updateSignOutStatus(
      attempt,
      SignOutRecoveryStatus.completed,
      importCleaned: run.importCleaned,
      covered: run.covered,
    );
    // The person signs in again: the chooser the sign-out left is consumed, the ledger is not.
    await store.selectAfterSignIn(s.record.accountKey);
    runs.finish(run);
    return importSignOutPending(durableOf(s));
  }))!;

  Future<bool> signOut(WidgetTester tester, AccountSession s) =>
      hookOnly(tester, s);

  // The queue of [s] as a later open finds it.
  Future<({int epoch, bool fenced, int batches})> look(
    WidgetTester tester,
    AccountSession s,
  ) async => (await tester.runAsync(() async {
    final q = await ImportQueue.open(NativeDatabase(queueOf(s)), scopeOf(s));
    try {
      return (
        epoch: q.epoch,
        fenced: await q.isFenced(),
        batches: (await q.batches()).length,
      );
    } finally {
      await q.close();
    }
  }))!;

  void arrive(int items) {
    bridge.items = items;
    for (var i = 0; i < items; i++) {
      bridge.declared[i] = 40;
    }
    bridge.active = NativeShare(shareId: 1, itemCount: items);
    bridge.controller.add(ShareArrived(bridge.active!));
  }

  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(
        tester,
        done: done,
        what: what,
        timeout: const Duration(seconds: 10),
      );

  final confirm = find.byKey(const ValueKey('share-confirm'));

  group('the real sign-out hook', () {
    testWidgets(
      'a persisted queue this run never opened is fenced and its bytes deleted',
      (tester) async {
        await arrange(tester);
        final seeded = await seed(tester, alex);
        expect(seeded, isNotEmpty);
        final beaSeeded = await seed(tester, bea);
        await start(tester);

        final pending = await signOut(tester, alex);

        expect(pending, isFalse, reason: 'the hook finished the cleanup');
        expect(_files(stagingOf(alex)), isEmpty);
        final after = await look(tester, alex);
        expect(after.epoch, 1);
        expect(after.fenced, isFalse);
        expect(after.batches, 0);
        // The account that did not sign out is as it was.
        expect(_files(stagingOf(bea)), beaSeeded);
        expect((await look(tester, bea)).batches, 1);
      },
    );

    testWidgets('an account with no queue gets none and nothing appears', (
      tester,
    ) async {
      await arrange(tester);
      await start(tester);
      Map<String, String> withoutSelection() => {
        for (final e in phone.files().entries)
          if (!e.key.endsWith('/selection.json') &&
              !e.key.endsWith('/selection.lock'))
            e.key: e.value,
      };
      final before = withoutSelection();

      final pending = await signOut(tester, alex);

      expect(pending, isFalse, reason: 'there was nothing to clean');
      // The sign-out is written in the ledger and nowhere else: no import folder appears.
      expect(withoutSelection(), before);
      expect(queueOf(alex).existsSync(), isFalse);
      expect(Directory('${durableOf(alex).path}/import').existsSync(), isFalse);
    });

    testWidgets(
      'a share on the sheet is retired, and its staged bytes and handle go',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        arrive(2);
        await until(tester, () => confirm.evaluate().isNotEmpty, 'the sheet');
        expect(_files(stagingOf(alex)), isNotEmpty);

        final pending = await signOut(tester, alex);
        await until(
          tester,
          () => confirm.evaluate().isEmpty,
          'the sheet to go',
        );

        expect(pending, isFalse, reason: 'the hook finished the cleanup');
        expect(_files(stagingOf(alex)), isEmpty);
        expect(
          wire.log.where(
            (r) => !(r.method == 'GET' && r.path == '/api/photos/v1/albums'),
          ),
          isEmpty,
          reason: 'nothing was uploaded, linked or aborted for it',
        );
        // The handle the app held is closed: it can be asked nothing.
        await tester.runAsync(
          () => expectLater(queues.single.batches(), throwsA(anything)),
        );
      },
    );

    testWidgets(
      'a running import is stopped, its progress retired, nothing more is sent',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        final release = wire.upload.hold((s) => s.method == 'PATCH');
        arrive(1);
        await until(tester, () => confirm.evaluate().isNotEmpty, 'the sheet');
        await tester.tap(confirm);
        await until(
          tester,
          () => find.byType(ImportProgressRow).evaluate().isNotEmpty,
          'the progress row',
        );
        await until(
          tester,
          () => wire.upload.held?.isCompleted ?? false,
          'the upload to be held',
        );

        final pending = await signOut(tester, alex);
        final sentAtSignOut = wire.log.length;
        release();
        await elapse(tester);

        expect(pending, isFalse, reason: 'the hook finished the cleanup');
        expect(find.byType(ImportQueueScreen), findsNothing);
        expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
        expect(wire.log.length, sentAtSignOut, reason: 'nothing late went out');
        expect(_files(stagingOf(alex)), isEmpty);
        expect((await look(tester, alex)).batches, 0);
      },
    );

    testWidgets(
      'signing another account out leaves the shown account running',
      (tester) async {
        await arrange(tester);
        final beaSeeded = await seed(tester, bea);
        await start(tester, armed: setup());
        arrive(1);
        await until(tester, () => confirm.evaluate().isNotEmpty, 'the sheet');

        final pending = await signOut(tester, bea);
        await elapse(tester);

        expect(pending, isFalse, reason: 'the hook finished the cleanup');
        expect(confirm, findsOneWidget, reason: "Alex's share stays");
        expect(_files(stagingOf(alex)), isNotEmpty);
        expect(await tester.runAsync(() => queues.single.isFenced()), isFalse);
        expect(beaSeeded, isNotEmpty);
        expect(_files(stagingOf(bea)), isEmpty);
      },
    );
  });

  group('a sign-out that could not fence the queue', () {
    // The queue file cannot be opened while this runs: a transient fault before any fence.
    Future<void> lock(WidgetTester tester, AccountSession s) =>
        tester.runAsync(() async {
          await Process.run('chmod', ['000', queueOf(s).path]);
        });
    Future<void> unlock(WidgetTester tester, AccountSession s) =>
        tester.runAsync(() async {
          await Process.run('chmod', ['644', queueOf(s).path]);
        });
    bool pending(AccountSession s) => importSignOutPending(durableOf(s));

    testWidgets(
      'the account stays blocked: a share is refused and nothing of the old queue is touched',
      (tester) async {
        await arrange(tester);
        final seeded = await seed(tester, alex);
        final beaSeeded = await seed(tester, bea);
        await start(tester, armed: setup());
        await lock(tester, alex);
        addTearDown(() => Process.run('chmod', ['644', queueOf(alex).path]));
        await hookOnly(tester, alex);
        expect(
          pending(alex),
          isTrue,
          reason: 'the intent outlives the failure',
        );
        // The start took up the queue the account already had; the sign-out is after that.
        final openedBefore = queues.length;
        final stagedBefore = _files(stagingOf(alex));
        expect(stagedBefore, seeded);

        arrive(2);
        await elapse(tester);
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 300)),
        );
        await elapse(tester);

        // No sheet, no staging of the new share, no request, no new queue handle: blocked.
        expect(confirm, findsNothing);
        expect(_files(stagingOf(alex)), stagedBefore);
        expect(
          wire.log.where(
            (r) => !(r.method == 'GET' && r.path == '/api/photos/v1/albums'),
          ),
          isEmpty,
        );
        expect(
          queues,
          hasLength(openedBefore),
          reason: 'no writer was opened for the account after the sign-out',
        );
        expect(pending(alex), isTrue);
        // The other account is not blocked and nothing of it changed.
        expect(pending(bea), isFalse);
        expect(_files(stagingOf(bea)), beaSeeded);
      },
    );

    testWidgets(
      'a cleanup that still cannot finish keeps the writer closed even for a readable queue',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex);
        await start(tester, armed: setup());
        // A staged entry that cannot be deleted: the fence is written, the cleanup is owed.
        final inner = Directory(
          '${Directory(_files(stagingOf(alex)).firstWhere((f) => f.contains('/seed/'))).parent.path}/inner',
        );
        await tester.runAsync(() async {
          inner.createSync();
          File('${inner.path}/f').writeAsStringSync('x');
          await Process.run('chmod', ['555', inner.path]);
        });
        addTearDown(() => Process.run('chmod', ['755', inner.path]));
        await hookOnly(tester, alex);
        expect(pending(alex), isTrue);
        final openedBefore = queues.length;

        arrive(2);
        await elapse(tester);
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 300)),
        );
        await elapse(tester);

        expect(confirm, findsNothing);
        expect(
          queues,
          hasLength(openedBefore),
          reason: 'no writer was opened while it is owed',
        );
        expect(pending(alex), isTrue);
        // The retry it made changed nothing that matters: still the old generation, fenced.
        final still = await look(tester, alex);
        expect(still.epoch, 0);
        expect(still.fenced, isTrue);
      },
    );

    testWidgets(
      'a sign-in after it finishes the cleanup first, then the account works on a fresh queue',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex);
        await start(tester, armed: setup());
        await lock(tester, alex);
        await hookOnly(tester, alex);
        await unlock(tester, alex);
        expect(pending(alex), isTrue);
        // The app restarts: new objects, the same files.
        await tester.pumpWidget(const SizedBox());
        await elapse(tester);
        expect(pending(alex), isTrue);

        queues.clear();
        await start(tester, armed: setup());
        // Cleanup (fence, delete, next generation) finishes before anything else is offered.
        var after = await look(tester, alex);
        for (var i = 0; i < 100 && (pending(alex) || after.batches != 0); i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 50)),
          );
          await tester.pump();
          after = await look(tester, alex);
        }
        expect(pending(alex), isFalse);
        expect(after.epoch, 1);
        expect(after.fenced, isFalse);
        expect(after.batches, 0);
        expect(_files(stagingOf(alex)), isEmpty);

        // A later explicit share makes its own, fresh queue entry normally.
        arrive(2);
        await until(tester, () => confirm.evaluate().isNotEmpty, 'the sheet');
        expect(
          await tester.runAsync(() => queues.single.batches()),
          isEmpty,
          reason: 'the old work is not resumed or shown',
        );
        expect(queues.single.epoch, 1);
      },
    );

    testWidgets(
      'the Imports entry is retired the moment the account signs out',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex, household: _household);
        await start(tester);
        final entry = find.widgetWithText(ListTile, 'Shared photos');
        // The holder reads the file after the frame: wait for the entry.
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 300)),
        );
        await tester.pump();
        await tester.tap(find.byTooltip('Account'));
        await tester.pumpAndSettle();
        expect(
          entry,
          findsOneWidget,
          reason: 'the account has an import to show',
        );
        await tester.tapAt(const Offset(10, 10));
        await tester.pumpAndSettle();

        // The sign-out starts; before its teardown is done the entry is already gone.
        late Future<void> done;
        await tester.runAsync(() async {
          await beginAttempt(alex);
          done = hooks.cancelScheduledWork(alex.record);
        });
        await tester.pump();
        await tester.tap(find.byTooltip('Account'));
        await tester.pumpAndSettle();
        expect(entry, findsNothing);
        await tester.runAsync(() => done);
      },
    );
  });

  group('an owed cleanup', () {
    testWidgets('is finished when the account is next shown, and not before', (
      tester,
    ) async {
      await arrange(tester);
      await seed(tester, alex);
      // A sign-out that could not delete a staged entry: the fence stands in the file.
      final locked = Directory(
        _files(stagingOf(alex)).firstWhere((f) => f.contains('/seed/')),
      ).parent;
      await tester.runAsync(() async {
        Directory('${locked.path}/inner').createSync();
        File('${locked.path}/inner/f').writeAsStringSync('x');
        await Process.run('chmod', ['555', '${locked.path}/inner']);
        // The explicit sign-out that left this behind completed, and nobody acknowledged it.
        final attempt = await AccountSelection(phone.accountsSelectionFile)
            .beginSignOut(
              alex.record.accountKey,
              canonicalOrigin(alex.record.server).toString(),
            );
        final store = AccountSelection(phone.accountsSelectionFile);
        await store.updateSignOutStatus(
          attempt,
          SignOutRecoveryStatus.completed,
        );
        await store.selectAfterSignIn(alex.record.accountKey);
        final owed = await ImportSignOut(
          durable: durableOf(alex),
          scope: scopeOf(alex),
        ).run();
        expect(owed.state, ImportSignOutState.owed);
        await Process.run('chmod', ['755', '${locked.path}/inner']);
      });
      expect((await look(tester, alex)).fenced, isTrue);
      expect(_files(stagingOf(alex)), isNotEmpty);

      await start(tester);
      var after = await look(tester, alex);
      for (var i = 0; i < 100 && after.fenced; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        await tester.pump();
        after = await look(tester, alex);
      }

      expect(after.fenced, isFalse, reason: 'finished once the account showed');
      expect(after.epoch, 1);
      expect(after.batches, 0);
      expect(_files(stagingOf(alex)), isEmpty);
    });
  });

  group('a server refusal (401) in the middle of an import', () {
    final revoked = MockClient(
      (r) async => http.Response(
        jsonEncode({'error': 'invalid_grant'}),
        400,
        headers: {'content-type': 'application/json'},
      ),
    );

    // The ledger entries of [s] as the file holds them.
    Future<List<Map<String, Object?>>> ledgerOf(
      WidgetTester tester,
      AccountSession s,
    ) async => (await tester.runAsync(() async {
      final json = jsonDecode(
        phone.accountsSelectionFile.readAsStringSync(),
      ) as Map<String, Object?>;
      return [
        for (final e in (json['signOutAttempts'] as List? ?? const []))
          if ((e as Map)['accountKey'] == s.record.accountKey)
            Map<String, Object?>.from(e),
      ];
    }))!;

    testWidgets(
      'keeps the staged bytes and the queue, writes no fence, and records an authFailure attempt',
      (tester) async {
        await arrange(tester, tokenClient: revoked);
        await start(tester, armed: setup());
        wire.reply = (r, n) => r.method == 'PATCH'
            ? http.Response(
                jsonEncode({
                  'type': 'urn:stube:problem:unauthenticated',
                  'title': 'Sign in required',
                  'status': 401,
                }),
                401,
                headers: {'content-type': 'application/problem+json'},
              )
            : null;
        arrive(1);
        await until(tester, () => confirm.evaluate().isNotEmpty, 'the sheet');
        // The lease is the running import's own claim; it goes when the import stops.
        List<String> kept() => [
          for (final f in _files(stagingOf(alex)))
            if (!f.endsWith('/lease')) f,
        ];
        final staged = kept();
        expect(staged, isNotEmpty);
        await tester.tap(confirm);
        await until(
          tester,
          () => find.textContaining('Signed out').evaluate().isNotEmpty,
          'the signed-out screen',
        );
        await elapse(tester);

        final entries = await ledgerOf(tester, alex);
        expect(entries, hasLength(1));
        expect(entries.single['cause'], 'authFailure');
        expect(
          entries.single['endedSignIn'],
          shareSignInId(alex.record.signInId!),
          reason: 'the extension names the sign-in this attempt ended',
        );
        expect(entries.single['outcome'], 'completed');
        expect(entries.single['acknowledged'], isNot(true));
        expect(importSignOutPending(durableOf(alex)), isFalse);
        expect(
          kept(),
          staged,
          reason: 'a 401 deletes nothing: the work waits for a new sign-in',
        );
        expect((await look(tester, alex)).fenced, isFalse);
        expect((await look(tester, alex)).batches, 1);
      },
    );
  });
}
