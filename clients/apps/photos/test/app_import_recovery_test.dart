// The recovery from an ambiguous account wired into the real app (photos-share-import 2.12): the
// action in account details, its confirmation, and what each outcome says, over the real AppRoot,
// a real queue file and real staged bytes in a temp folder. Synthetic data, no network, no device.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_gate.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/share_import_setup.dart';
import 'package:photos/import/staging_area.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/sign_out_import_hook.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart';

import 'import/composition_support.dart' show CompositionWire;
import 'import/other_engine_support.dart';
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
  late CompositionWire wire;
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

  Widget app({ShareImportSetup? shareImport}) => StubeApp(
    httpClient: _Net(wire),
    openStorage: phone.open,
    secrets: phone.secrets,
    createSessionsWithHooks: (base, h) {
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
    wire = CompositionWire();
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

  // The ledger of [s] says an explicit sign-out has no definite outcome while its import exists.
  void ambiguousLedger(AccountSession s) =>
      phone.accountsSelectionFile.writeAsStringSync(
        jsonEncode({
          'account': s.record.accountKey,
          'pendingServer': null,
          'signOutAttempts': [
            {
              'attemptId': 'old',
              'accountKey': s.record.accountKey,
              'server': canonicalOrigin(s.record.server).toString(),
              'cause': 'explicit',
              'outcome': 'blocked',
            },
          ],
        }),
      );

  var tile = find.text('Remove unfinished imports');
  var intro = 'Remove unfinished imports?';

  // The action lives in Settings, like Backup and Shared photos.
  Future<void> openMenu(WidgetTester tester) async {
    if (find
        .byKey(const ValueKey<String>('photos-settings'))
        .evaluate()
        .isNotEmpty) {
      return;
    }
    await tester.tap(find.byTooltip(RegExp(r'^(Account|Konto)$')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
  }

  Future<void> shown(WidgetTester tester) async {
    await settleOrFail(
      tester,
      done: () =>
          find.byTooltip(RegExp(r'^(Account|Konto)$')).evaluate().isNotEmpty ||
          find
              .byKey(const ValueKey<String>('photos-settings'))
              .evaluate()
              .isNotEmpty,
      what: 'the account menu button',
    );
    // The offer comes once the account's gate has been settled.
    final clock = Stopwatch()..start();
    while (tile.evaluate().isEmpty) {
      await openMenu(tester);
      if (tile.evaluate().isNotEmpty) break;
      if (find.byType(BackButton).evaluate().isNotEmpty) {
        await tester.tap(find.byType(BackButton));
      }
      await elapse(tester);
      if (clock.elapsed > const Duration(seconds: 10)) {
        fail('timed out waiting for the recovery action');
      }
    }
  }

  Future<void> openDialog(WidgetTester tester) async {
    await shown(tester);
    await tester.tap(tile);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text(intro), findsOneWidget);
  }

  Future<void> remove(WidgetTester tester) async {
    await tester.tap(find.text('Remove'));
    await elapse(tester);
  }

  Future<void> said(WidgetTester tester, String words) => settleOrFail(
    tester,
    done: () => find.text(words).evaluate().isNotEmpty,
    what: words,
  );

  group('an ambiguous account', () {
    testWidgets('the_removal_is_asked_and_answered_in_german', (tester) async {
      tester.platformDispatcher.localesTestValue = const [Locale('de')];
      addTearDown(tester.platformDispatcher.clearLocalesTestValue);
      tile = find.text('Unfertige Importe entfernen');
      intro = 'Unfertige Importe entfernen?';
      addTearDown(() {
        tile = find.text('Remove unfinished imports');
        intro = 'Remove unfinished imports?';
      });
      await arrange(tester);
      await seed(tester, alex);
      ambiguousLedger(alex);
      await start(tester);

      await openDialog(tester);
      expect(
        find.textContaining('geht verloren und du müsstest es noch einmal'),
        findsOneWidget,
      );
      await tester.tap(find.text('Entfernen'));
      await elapse(tester);
      await said(tester, 'Unfertige Importe entfernt.');
      expect(Directory('${durableOf(alex).path}/import').existsSync(), isFalse);
    });

    testWidgets(
      'offers the action only for the account whose import is closed',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex);
        await start(tester);
        await elapse(tester);
        await openMenu(tester);
        expect(
          tile,
          findsNothing,
          reason: 'a clean account is offered nothing',
        );
      },
    );

    testWidgets(
      'says what is removed and what is not, and Cancel removes nothing',
      (tester) async {
        await arrange(tester);
        final staged = await seed(tester, alex);
        ambiguousLedger(alex);
        await start(tester);
        await openDialog(tester);

        final words =
            tester.widget<AlertDialog>(find.byType(AlertDialog)).content!
                as Text;
        expect(words.data, contains('unfinished import copies'));
        expect(words.data, contains('need sharing again'));
        expect(words.data, contains('originals on the phone are not touched'));
        expect(
          words.data,
          contains('photos already in your Stube library stay'),
        );
        expect(
          _files(stagingOf(alex)),
          staged,
          reason: 'nothing before Remove',
        );

        await tester.tap(find.text('Cancel'));
        await elapse(tester);

        expect(find.text(intro), findsNothing);
        expect(_files(stagingOf(alex)), staged);
        expect(queueOf(alex).existsSync(), isTrue);
        await openMenu(tester);
        expect(tile, findsOneWidget, reason: 'the offer stands');
      },
    );

    testWidgets(
      'Remove clears that account only, says so, and the offer goes',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex);
        final beas = await seed(tester, bea);
        ambiguousLedger(alex);
        await start(tester);
        await openDialog(tester);

        await remove(tester);
        await said(tester, 'Unfinished imports removed.');

        expect(
          Directory('${durableOf(alex).path}/import').existsSync(),
          isFalse,
        );
        expect(
          _files(stagingOf(bea)),
          beas,
          reason: 'another account is as it was',
        );
        await openMenu(tester);
        expect(tile, findsNothing, reason: 'the offer went with the folder');
      },
    );

    testWidgets(
      'a removal that cannot start says so, keeps the offer and can be tried again',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex);
        ambiguousLedger(alex);
        await start(tester);
        // The account's folder cannot be changed: the import cannot be detached from it.
        await tester.runAsync(
          () => Process.run('chmod', ['555', durableOf(alex).path]),
        );
        await openDialog(tester);

        await remove(tester);
        await said(
          tester,
          'Some unfinished imports could not be removed yet. Try again later.',
        );
        expect(queueOf(alex).existsSync(), isTrue);

        await tester.runAsync(
          () => Process.run('chmod', ['755', durableOf(alex).path]),
        );
        // The offer stands: the same action tries again.
        await elapse(tester);
        await openDialog(tester);
        await remove(tester);
        await said(tester, 'Unfinished imports removed.');
        expect(
          Directory('${durableOf(alex).path}/import').existsSync(),
          isFalse,
        );
      },
    );

    testWidgets(
      'the offer comes when the app returns to the front after another engine let go',
      (tester) async {
        await arrange(tester);
        await seed(tester, alex);
        ambiguousLedger(alex);
        final other = (await tester.runAsync(OtherEngine.start))!;
        addTearDown(() => tester.runAsync(other.kill));
        expect(
          await tester.runAsync(() => other.call('acquire', durableOf(alex))),
          'acquired',
        );
        await start(tester);
        await elapse(tester);
        await openMenu(tester);
        expect(tile, findsNothing, reason: 'another engine owns the account');
        await tester.pageBack();
        await elapse(tester);

        await tester.runAsync(() => other.call('release', durableOf(alex)));
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await elapse(tester);

        await shown(tester);
        expect(tile, findsOneWidget);
      },
    );

    testWidgets(
      'a folder a removal left behind is swept when the account is looked at',
      (tester) async {
        await arrange(tester);
        // What a removal killed after detaching leaves: no import, an owner, the renamed folder.
        final left = Directory(
          '${durableOf(alex).path}/import-removed-0123456789abcdef',
        )..createSync(recursive: true);
        File('${left.path}/staged').writeAsStringSync('copy');
        Directory('${durableOf(alex).path}/import-owner').createSync();
        File('${durableOf(alex).path}/import-owner/owner.sqlite')
            .writeAsBytesSync(const []);

        await start(tester);
        await settleOrFail(
          tester,
          done: () => !left.existsSync(),
          what: 'the leftover to be swept',
        );
      },
    );

    testWidgets(
      'a leftover that cannot be swept at first is swept when the app returns to the front',
      (tester) async {
        await arrange(tester);
        final left = Directory(
          '${durableOf(alex).path}/import-removed-0123456789abcdef',
        );
        final inner = Directory('${left.path}/inner')
          ..createSync(recursive: true);
        File('${inner.path}/staged').writeAsStringSync('copy');
        Directory('${durableOf(alex).path}/import-owner').createSync();
        File('${durableOf(alex).path}/import-owner/owner.sqlite')
            .writeAsBytesSync(const []);
        // Storage that refuses the delete.
        await tester.runAsync(() => Process.run('chmod', ['555', inner.path]));

        await start(tester);
        await elapse(tester);

        expect(
          left.existsSync(),
          isTrue,
          reason: 'the sweep could not delete it',
        );
        // It is not import data: the account is not closed by it.
        expect(
          await tester.runAsync(
            () => settleImportGate(
              durable: durableOf(alex),
              scope: scopeOf(alex),
              accountKey: alex.record.accountKey,
              ledger: AccountSelection(phone.accountsSelectionFile),
            ),
          ),
          ImportGate.clean,
        );

        await tester.runAsync(() => Process.run('chmod', ['755', inner.path]));
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await settleOrFail(
          tester,
          done: () => !left.existsSync(),
          what: 'the folder to be swept on the next look',
        );
      },
    );

    testWidgets(
      'another engine owning the account removes nothing and says so',
      (tester) async {
        await arrange(tester);
        final staged = await seed(tester, alex);
        ambiguousLedger(alex);
        await start(tester);
        await openDialog(tester);
        final other = (await tester.runAsync(OtherEngine.start))!;
        addTearDown(() => tester.runAsync(other.kill));
        expect(
          await tester.runAsync(() => other.call('acquire', durableOf(alex))),
          'acquired',
        );

        await remove(tester);
        await said(
          tester,
          'Stube Photos is busy with this account, so nothing was removed. Try again in a moment.',
        );

        expect(_files(stagingOf(alex)), staged);
      },
    );

    testWidgets('a newer sign-out attempt since the offer removes nothing', (
      tester,
    ) async {
      await arrange(tester);
      final staged = await seed(tester, alex);
      ambiguousLedger(alex);
      await start(tester);
      await openDialog(tester);
      // While the person reads the message, another sign-out attempt of the account is recorded.
      await tester.runAsync(
        () => AccountSelection(phone.accountsSelectionFile).beginSignOut(
          alex.record.accountKey,
          canonicalOrigin(alex.record.server).toString(),
          cause: SignOutCause.explicit,
        ),
      );

      await remove(tester);
      await said(
        tester,
        'Something changed for this account, so nothing was removed.',
      );

      expect(_files(stagingOf(alex)), staged);
      expect(queueOf(alex).existsSync(), isTrue);
    });
  });
}
