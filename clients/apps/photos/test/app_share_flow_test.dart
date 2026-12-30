// The share intake wired into the real app (photos-share-import 4.2 and 4.3): a synthetic
// payload through a fake platform channel, over the real AppRoot, its real routes, the real
// gate, staging, confirmation route, queue file and engine, against a fake server. No real
// transfer, no device, no network; the shipped app is not armed (no bridge is given).

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' show MockClient;
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/app_root.dart' show AppRoot, AppRootState;
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_news.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/inbox_takeover.dart';
import 'package:photos/import/share_eligibility.dart'
    show EligibleAccount, Staged;
import 'package:photos/import/share_import_setup.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/share_sheet.dart';
import 'package:photos/import/staging_area.dart'
    show StagingArea, StagingBounds;
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/texts/share_words.dart';
import 'package:stube_core/stube_core.dart';

import 'import/composition_support.dart' show CompositionWire, Req;
import 'import/other_engine_support.dart';
import 'import/share_intake_support.dart' show FakeBridge, isRoot, lock, unlock;
import 'support/album_session.dart';
import 'support/app_fixture.dart';

const _secondServer = 'https://second.example.org';

// The household of the fixture accounts' tokens.
const _household = 'stube:identity:household:h1';

// Only the server's API is answered: the app's own discovery and sign-in traffic is not.
final class _Net extends http.BaseClient {
  _Net(this.wire);

  final http.Client wire;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (countsNewAlbums(request)) return Future.value(noNewAlbums());
    if (request.url.path.startsWith('/api/')) return wire.send(request);
    return Future.value(http.StreamedResponse(const Stream.empty(), 404));
  }
}

class _Sessions extends AccountSessions {
  _Sessions(
    Directory base,
    SecretStore secrets,
    this.sessions, [
    this.signedOut = const [],
  ]) : super(
         base: base,
         secrets: secrets,
         hooks: const AccountSignOutHooks.none(),
       );

  final List<AccountSession> sessions;

  /// Accounts whose sign-in is over: the app shows their sign-in and offers [sessions] to open.
  final List<AccountRecord> signedOut;

  /// While set, the restore of the accounts waits for it (a cold start that is still opening).
  Completer<void>? restoreGate;

  @override
  Future<RestoreResult> restore(List<Server> servers) async {
    await restoreGate?.future;
    return RestoreResult(sessions: sessions, signedOut: signedOut);
  }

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

const _oneDone = RunProgress(
  runId: 1,
  phase: RunPhase.transferring,
  itemsFound: 1,
  itemsTotal: null,
  itemsDone: 1,
  itemsSkipped: 0,
  itemsFailed: 0,
  itemsWaiting: 0,
  itemsActive: 0,
  alreadyBackedUp: 0,
  bytesDone: 0,
  bytesTotal: null,
  stopReason: null,
);

/// The items of the sheet on screen; it names none of them.
Iterable<String> sharedNames(WidgetTester tester) => tester
    .widget<ShareConfirmationSheet>(find.byType(ShareConfirmationSheet))
    .items
    .map((item) => item.name);

final _shownSecondServer = _secondServer.replaceFirst('https://', '');

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late Phone phone;
  late AccountSession alex;
  var countNewAlbums = true;
  late AccountSession bea;
  late FakeBridge bridge;
  late CompositionWire wire;
  late List<ImportQueue> queues;
  var photosOn = true;
  var conditions = _wifi;
  var freeSpace = 1 << 40;
  var generation = 1;
  var injectedHousehold = _household;
  var bindingGone = false;
  var stampThrowsOnce = false;
  var noAccounts = false;
  var alexSignedOut = false;
  Completer<void>? restoreGate;
  Completer<void>? holdOpen;
  var opening = false;
  OpenImportQueue? openImports;

  AccountDirectories dirs() => AccountDirectories(phone.accounts);

  Directory durableOf(AccountSession s) =>
      dirs().durableFor(s.record.server, s.record.accountId);

  File queueOf(AccountSession s) => importQueueFileFor(durableOf(s));

  Directory stagingOf(AccountSession s) =>
      Directory('${durableOf(s).path}/import/staging');

  AccountScope scopeOf(AccountSession s) =>
      backupScopeFor(s.record.server, s.record.accountId);

  ImportSessionStamp boundStamp(AccountSession s) => ImportSessionStamp(
    scope: scopeOf(s),
    household: injectedHousehold,
    tokenGeneration: generation,
    aclEpoch: 1,
  );

  ImportSessionStamp? stampOf(AccountSession s) {
    if (stampThrowsOnce) {
      stampThrowsOnce = false;
      throw StateError('the binding could not be read');
    }
    return bindingGone ? null : boundStamp(s);
  }

  // How soon the app asks again for the token that gives a cold start its household.
  var bindingRetry = const Duration(milliseconds: 200);
  var bindingRetryLongest = const Duration(seconds: 2);

  ShareImportSetup setup({
    StagingBounds bounds = const StagingBounds(),
    int holdRetries = 5,
    Duration prepareAfter = const Duration(hours: 1),
    Duration settleAfterSwap = Duration.zero,
    int resumeRetries = 12,
    Duration resumeEvery = const Duration(seconds: 5),
    ShareInboxOf? inbox,
  }) => ShareImportSetup(
    bridge: bridge,
    inbox: inbox,
    bounds: bounds,
    photosModuleOn: (_) => photosOn,
    conditions: () async => conditions,
    freeSpace: (_) async => freeSpace,
    openWriter: (executor, scope, {conditions}) async {
      opening = true;
      await holdOpen?.future;
      final q = await ImportQueue.open(executor, scope, conditions: conditions);
      queues.add(q);
      return q;
    },
    watchEvery: const Duration(milliseconds: 10),
    stopWait: const Duration(milliseconds: 200),
    newBatchId: () => 'b1',
    holdEvery: const Duration(milliseconds: 100),
    holdRetries: holdRetries,
    prepareAfter: prepareAfter,
    settleAfterSwap: settleAfterSwap,
    resumeEvery: resumeEvery,
    resumeRetries: resumeRetries,
  );

  Widget app({ShareImportSetup? shareImport}) => StubeApp(
    countNewAlbums: countNewAlbums,
    httpClient: _Net(wire),
    openStorage: phone.open,
    secrets: phone.secrets,
    createSessions: (base) => _Sessions(
      base,
      phone.secrets,
      noAccounts
          ? const []
          : alexSignedOut
          ? [bea]
          : [alex, bea],
      alexSignedOut ? [alex.record] : const [],
    )..restoreGate = restoreGate,
    libraryContentBuilder: (s) => ListView(
      key: const ValueKey<String>('photos-library-scroll'),
      children: [Text('Library for ${s.record.name}')],
    ),
    importStamp: stampOf,
    bindingRetryEvery: bindingRetry,
    bindingRetryLongest: bindingRetryLongest,
    shareImport: shareImport,
    openImportQueue: openImports,
  );

  Future<void> mount(WidgetTester tester, {ShareImportSetup? armed}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app(shareImport: armed));
    // The app going away ends what it armed; its close is real I/O that the test waits out.
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox());
      await elapse(tester);
    });
  }

  Future<void> start(WidgetTester tester, {ShareImportSetup? armed}) async {
    await mount(tester, armed: armed);
    await settle(
      tester,
      done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
    );
    await elapse(tester);
  }

  // [tokenClient] answers the accounts' token requests; [expired] signs them in with an access
  // token that is already over, as after a cold start: the first use of it refreshes.
  Future<void> arrange(
    WidgetTester tester, {
    http.Client? tokenClient,
    bool expired = false,
  }) async {
    // A count of new albums asks for a token too; where a test times the token
    // requests of the share, it is the only other asker.
    countNewAlbums = tokenClient == null;
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    final accounts = (await tester.runAsync(() async {
      final second = serverAt(_secondServer, name: 'Second server');
      final servers = [serverAt(home, name: 'Home server'), second];
      final manager = phone.sessions(tokenClient: tokenClient);
      final lifetime = expired ? Duration.zero : const Duration(hours: 1);
      await phone.accounts.create(recursive: true);
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save(servers);
      final a = (await manager.adopt(
        servers.first,
        signedIn(lifetime: lifetime),
      )) as SessionAdopted;
      final b = (await manager.adopt(
        second,
        signedIn(
          account: 'stube:identity:account:bea',
          name: 'Bea',
          refresh: 'refresh-bea',
          sid: 'session-bea',
          lifetime: lifetime,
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
    bindingRetry = const Duration(milliseconds: 200);
    bindingRetryLongest = const Duration(seconds: 2);
    bridge = FakeBridge()..active = null;
    wire = CompositionWire();
    queues = [];
    photosOn = true;
    conditions = _wifi;
    freeSpace = 1 << 40;
    generation = 1;
    injectedHousehold = _household;
    bindingGone = false;
    stampThrowsOnce = false;
    noAccounts = false;
    alexSignedOut = false;
    restoreGate = null;
    holdOpen = null;
    opening = false;
    openImports = null;
  });

  // A share of [items] items arrives as the platform announces it.
  void arrive(int items, {int size = 40}) {
    bridge.items = items;
    for (var i = 0; i < items; i++) {
      bridge.declared[i] = size;
    }
    bridge.active = NativeShare(shareId: 1, itemCount: items);
    bridge.controller.add(ShareArrived(bridge.active!));
  }

  Future<void> until(
    WidgetTester tester,
    bool Function() done,
    String what, {
    Duration timeout = const Duration(seconds: 10),
  }) => settleOrFail(tester, done: done, what: what, timeout: timeout);

  final confirm = find.byKey(const ValueKey('share-confirm'));
  final dismiss = find.byKey(const ValueKey('share-dismiss'));

  Future<void> openSheet(
    WidgetTester tester, {
    int items = 2,
    Duration timeout = const Duration(seconds: 10),
  }) async {
    arrive(items);
    await until(
      tester,
      () => confirm.evaluate().isNotEmpty,
      'the confirmation sheet',
      timeout: timeout,
    );
  }

  Future<void> addAndWait(WidgetTester tester) async {
    await tester.tap(confirm);
    await until(
      tester,
      () => find.byType(ImportProgressRow).evaluate().isNotEmpty,
      'the progress row',
    );
  }

  // What the app sent to the server, not counting the read of the person's own albums that the
  // open sheet makes for its album choice (a GET, authorized as the session, changes nothing).
  Future<bool> closed(ImportQueue q) async {
    try {
      await q.batches();
      return false;
    } on Object {
      return true;
    }
  }

  List<Req> sent() => [
    for (final r in wire.log)
      if (!(r.method == 'GET' && r.path == '/api/photos/v1/albums')) r,
  ];

  // An earlier run of the app: a share staged and confirmed, then the app stopped.
  Future<void> confirmedByAnEarlierRun(WidgetTester tester) async {
    await tester.runAsync(() async {
      final earlier = FakeBridge()
        ..items = 1
        ..declared[0] = 40
        ..active = NativeShare(shareId: 1, itemCount: 1);
      final previous = ImportSession(
        session: alex,
        durable: durableOf(alex),
        scope: scopeOf(alex),
        stamp: () => boundStamp(alex),
        bridge: earlier,
        httpClient: wire,
        conditions: () async => conditions,
        freeSpace: (_) async => freeSpace,
        onAuthenticationFailure: (_) async {},
        ledger: AccountSelection(phone.accountsSelectionFile),
        photosModuleOn: (_) => true,
        newBatchId: () => 'b1',
        stopWait: const Duration(milliseconds: 200),
      );
      final comp = (await previous.open())!;
      await previous.queue!.recordLandingFolder(
        owner: scopeOf(alex),
        householdId: _household,
        folderId: wire.folder,
        name: 'Shared to Stube',
        now: DateTime.now().toUtc(),
      );
      final staged = await comp.intake.stage(
        earlier.active!,
        EligibleAccount(scope: scopeOf(alex), household: _household),
        generation,
      );
      await comp.intake.confirm((staged as Staged).share);
      await previous.end();
      await earlier.dispose();
    });
  }

  group('armed', () {
    testWidgets(
      'a shared payload goes through intake, confirmation and the engine to a progress row',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());

        await openSheet(tester);

        // The sheet is the only thing that happened: nothing was sent, no batch exists.
        expect(sharedNames(tester), contains('IMG_0.jpg'));
        expect(sharedNames(tester), contains('IMG_1.jpg'));
        expect(find.text('Alex'), findsOneWidget);
        expect(find.text('Home server · Current household'), findsOneWidget);
        expect(sent(), isEmpty);
        expect(bridge.log, containsAllInOrder(['markEligible', 'describe']));
        expect(bridge.log.where((c) => c == 'copyItem'), hasLength(2));
        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(await tester.runAsync(() => queues.single.batches()), isEmpty);

        await addAndWait(tester);

        expect(find.byType(ImportQueueScreen), findsOneWidget);
        await until(
          tester,
          () => wire.log.any((r) => r.path == '/api/v1/blobs/check'),
          'the engine to reach the server',
        );
        await until(
          tester,
          () =>
              queues.isNotEmpty &&
              queues.single.isClosing == false &&
              wire.where('POST', '/api/files/v1/files').isNotEmpty,
          'the file to be linked',
        );
        expect(wire.log.every((r) => r.auth), isTrue);
        expect(tester.takeException(), isNull);
      },
    );

    testWidgets(
      'a running share holds the foreground service, and a finished one lets it go',
      (tester) async {
        const run = MethodChannel('dev.stube.photos/run');
        final held = <String>[];
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(run, (
          call,
        ) async {
          if (call.method != 'show') {
            held.add('${call.method} ${(call.arguments as Map)['owner']}');
          }
          return call.method == 'hold' ? true : null;
        });
        addTearDown(
          () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            run,
            null,
          ),
        );
        await arrange(tester);
        await start(tester, armed: setup());
        final release = wire.upload.hold((s) => s.method == 'PATCH');
        await openSheet(tester, items: 1);
        // Nothing runs while the sheet asks.
        expect(held, isEmpty);

        await addAndWait(tester);
        await until(
          tester,
          () => wire.upload.held?.isCompleted ?? false,
          'the upload to be held on the server',
        );
        expect(held, ['hold share']);

        await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
        await until(
          tester,
          () => held.contains('release share'),
          'the share to let the service go',
        );
        expect(held, ['hold share', 'release share']);
        release();
        await elapse(tester);
      },
    );

    testWidgets('a running share asks Android to go on with it', (
      tester,
    ) async {
      const tasks = MethodChannel('dev.stube.photos/background_tasks');
      final asked = <Object?>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(tasks, (
        call,
      ) async {
        if (call.method == 'scheduleShares') asked.add(call.arguments);
        return null;
      });
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          tasks,
          null,
        ),
      );
      await arrange(tester);
      await start(tester, armed: setup());
      await openSheet(tester, items: 1);
      expect(asked, isEmpty);

      await addAndWait(tester);
      await until(tester, () => asked.isNotEmpty, 'the work to be asked for');

      expect(asked.first, {'anyNetwork': false});

      // Android's work asks the live app whether it is still needed.
      Future<Object?> unfinished() async {
        const codec = StandardMethodCodec();
        final reply = Completer<ByteData?>();
        await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
          'dev.stube.photos/share_work',
          codec.encodeMethodCall(const MethodCall('unfinished')),
          reply.complete,
        );
        return codec.decodeEnvelope((await reply.future)!);
      }

      // Two accounts are signed in here, so the other's share is not known.
      expect(await unfinished(), isTrue);
    });

    testWidgets(
      'a type that is only a family never reaches the server as a media type',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        // What a platform may hand on: a whole family, nothing, and one concrete type.
        bridge
          ..types[0] = 'image/*'
          ..types[1] = ''
          ..types[2] = 'image/png';

        // Different bytes for each, so none is a copy of another.
        bridge
          ..items = 3
          ..declared[0] = 40
          ..declared[1] = 41
          ..declared[2] = 42
          ..active = const NativeShare(shareId: 1, itemCount: 3);
        bridge.controller.add(ShareArrived(bridge.active!));
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the confirmation sheet',
        );
        await addAndWait(tester);
        await until(
          tester,
          () => wire.fileBodies.length >= 3,
          'the three files to be created',
          timeout: const Duration(seconds: 30),
        );

        final byName = {
          for (final b in wire.fileBodies) b['name']: b['media_type'],
        };
        expect(byName.length, 3);
        expect(
          byName.values,
          unorderedEquals(<Object?>[null, null, 'image/png']),
          reason: 'no wildcard and no empty type is sent; the server decides by name',
        );
        expect(
          wire.fileBodies.any(
            (b) =>
                b.containsKey('media_type') &&
                '${b['media_type']}'.contains('*'),
          ),
          isFalse,
        );
      },
    );

    testWidgets(
      'Cancel on the sheet deletes the staged copies and sends nothing',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);
        expect(stagingOf(alex).existsSync(), isTrue);

        await tester.tap(dismiss);
        await until(
          tester,
          () => confirm.evaluate().isEmpty,
          'the sheet to close',
        );

        expect(sent(), isEmpty);
        expect(find.byType(ImportQueueScreen), findsNothing);
        expect(await tester.runAsync(() => queues.single.batches()), isEmpty);
        final left = await tester.runAsync(
          () async => stagingOf(alex)
              .listSync(recursive: true)
              .whereType<File>()
              .where(
                (f) =>
                    !f.path.endsWith('/manifest') && !f.path.endsWith('/lease'),
              )
              .toList(),
        );
        expect(left, isEmpty);
      },
    );

    testWidgets(
      'Cancel on the live progress row stops the run and aborts the upload',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        final release = wire.upload.hold((s) => s.method == 'PATCH');
        await openSheet(tester, items: 1);
        await addAndWait(tester);
        await until(
          tester,
          () => wire.upload.held?.isCompleted ?? false,
          'the upload to be held on the server',
        );
        final cancel = find.widgetWithText(TextButton, 'Cancel');
        expect(cancel, findsOneWidget);

        await tester.tap(cancel);
        await until(
          tester,
          () => wire.deletes >= 1,
          'the abort to reach the server',
        );
        release();
        await elapse(tester);

        expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
        expect(
          await tester
              .runAsync(() => queues.single.items('b1'))
              .then((rows) => rows!.every((r) => r.state != 'done')),
          isTrue,
        );
      },
    );

    testWidgets('a module that is off stages nothing and makes nothing', (
      tester,
    ) async {
      await arrange(tester);
      photosOn = false;
      await start(tester, armed: setup());
      final before = phone.files();

      arrive(2);
      await elapse(tester);
      await until(
        tester,
        () => bridge.log.contains('finish'),
        'the share to be finished',
      );

      expect(bridge.log, isNot(contains('markEligible')));
      expect(bridge.log, isNot(contains('describe')));
      expect(bridge.log, isNot(contains('copyItem')));
      expect(bridge.providerCalls, 0);
      expect(wire.log, isEmpty);
      expect(confirm, findsNothing);
      expect(queues, isEmpty);
      expect(queueOf(alex).existsSync(), isFalse);
      expect(phone.files(), before);
    });

    testWidgets('a share held at start is taken once the account shows', (
      tester,
    ) async {
      await arrange(tester);
      bridge.items = 1;
      bridge.declared[0] = 40;
      bridge.active = const NativeShare(shareId: 1, itemCount: 1);

      await start(tester, armed: setup());
      await until(
        tester,
        () => confirm.evaluate().isNotEmpty,
        'the sheet for the share held at start',
      );

      expect(sharedNames(tester), contains('IMG_0.jpg'));
      expect(sent(), isEmpty);
    });

    testWidgets('a share over the item cap is cut at the cap', (tester) async {
      await arrange(tester);
      await start(
        tester,
        armed: setup(bounds: const StagingBounds(maxItems: 3)),
      );

      await openSheet(tester, items: 5);

      expect(bridge.copies, hasLength(3));
      expect(sharedNames(tester), contains('IMG_2.jpg'));
      expect(sharedNames(tester), isNot(contains('IMG_3.jpg')));
      expect(sent(), isEmpty);
    });

    testWidgets('a share over the byte budget stages what fits and no more', (
      tester,
    ) async {
      await arrange(tester);
      await start(
        tester,
        armed: setup(bounds: const StagingBounds(maxBytes: 100)),
      );

      await openSheet(tester, items: 3);

      expect(sharedNames(tester), contains('IMG_0.jpg'));
      expect(sharedNames(tester), contains('IMG_1.jpg'));
      expect(sharedNames(tester), isNot(contains('IMG_2.jpg')));
      expect(sent(), isEmpty);
    });

    testWidgets('a phone without room stages nothing and shows no sheet', (
      tester,
    ) async {
      await arrange(tester);
      freeSpace = 0;
      await start(tester, armed: setup());

      arrive(2);
      await until(
        tester,
        () => bridge.log.contains('finish'),
        'the share to end',
      );
      await elapse(tester);

      expect(confirm, findsNothing);
      expect(sent(), isEmpty);
    });
  });

  group('a provider that is slow', () {
    // Items whose copy waits for the test to let it go.
    Completer<void> slowCopy() {
      final release = Completer<void>();
      final real = bridge.onCopy;
      bridge.onCopy = (index, directory, name) async {
        if (index == 0) await release.future;
        return real?.call(index, directory, name);
      };
      return release;
    }

    final preparing = find.text('Preparing the shared items…');

    testWidgets(
      'a share that takes a while shows the preparing screen, which becomes the sheet',
      (tester) async {
        await arrange(tester);
        final release = slowCopy();
        await start(
          tester,
          armed: setup(prepareAfter: const Duration(milliseconds: 100)),
        );

        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );
        expect(find.text('0 of 2 items checked'), findsOneWidget);
        expect(find.text('Cancel'), findsOneWidget);
        expect(confirm, findsNothing);

        release.complete();
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the confirmation sheet',
        );

        expect(preparing, findsNothing, reason: 'one screen, not two');
        expect(sharedNames(tester), contains('IMG_0.jpg'));
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'cancelling the preparing screen stops the platform and leaves nothing behind',
      (tester) async {
        await arrange(tester);
        final release = slowCopy();
        await start(
          tester,
          armed: setup(prepareAfter: const Duration(milliseconds: 100)),
        );

        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );
        await tester.tap(find.text('Cancel'));
        await tester.pumpAndSettle();
        expect(bridge.log, contains('cancel'));
        expect(preparing, findsNothing);

        release.complete();
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to end',
        );
        await elapse(tester);

        expect(confirm, findsNothing);
        final left = await tester.runAsync(
          () async => stagingOf(alex)
              .listSync(recursive: true)
              .whereType<File>()
              .where(
                (f) =>
                    !f.path.endsWith('/manifest') && !f.path.endsWith('/lease'),
              )
              .toList(),
        );
        expect(left, isEmpty, reason: 'what was copied is deleted');
        expect(sent(), isEmpty);
      },
    );

    const cancelKey = ValueKey('share-preparing-cancel');
    const addWhilePreparing = ValueKey('share-preparing-add');

    testWidgets(
      'Cancel and Add keep their places when the sheet replaces the preparing screen, and Add waits a moment',
      (tester) async {
        await arrange(tester);
        final release = slowCopy();
        await start(
          tester,
          armed: setup(
            prepareAfter: const Duration(milliseconds: 100),
            settleAfterSwap: const Duration(seconds: 3),
          ),
        );

        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );
        final cancelAt = tester.getCenter(find.byKey(cancelKey));
        final addAt = tester.getCenter(find.byKey(addWhilePreparing));
        expect(
          tester.widget<FilledButton>(find.byKey(addWhilePreparing)).onPressed,
          isNull,
        );

        release.complete();
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the confirmation sheet',
        );

        expect(
          tester.getCenter(dismiss),
          cancelAt,
          reason: 'Cancel is where it was',
        );
        expect(tester.getCenter(confirm), addAt, reason: 'Add is where it was');
        // A press that was meant for the other button, right after the swap: no confirmation.
        expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
        await tester.tapAt(addAt);
        await tester.pump();
        expect(sent(), isEmpty);
        expect(confirm, findsOneWidget, reason: 'the sheet stays');

        await tester.pump(const Duration(seconds: 3));
        await addAndWait(tester);
        expect(find.byType(ImportProgressRow), findsOneWidget);
      },
    );

    testWidgets(
      'a share that is ready before the preparing screen is due shows none, then or later',
      (tester) async {
        await arrange(tester);
        await start(
          tester,
          armed: setup(prepareAfter: const Duration(seconds: 30)),
        );

        arrive(2);
        var sawPreparing = false;
        await until(tester, () {
          sawPreparing |= preparing.evaluate().isNotEmpty;
          return confirm.evaluate().isNotEmpty;
        }, 'the confirmation sheet');

        // The timer died with the staging: it does not put the preparing screen on a sheet later.
        await tester.pump(const Duration(seconds: 31));
        expect(sawPreparing || preparing.evaluate().isNotEmpty, isFalse);
        expect(
          tester.widget<FilledButton>(confirm).onPressed,
          isNotNull,
          reason: 'Add does not wait',
        );
      },
    );

    for (final (name, close) in <(String, Future<void> Function(WidgetTester))>[
      ('back', (t) => t.binding.handlePopRoute()),
      ('a tap outside', (t) => t.tapAt(const Offset(195, 20))),
      ('a drag down', (t) => t.fling(preparing, const Offset(0, 500), 2000)),
    ]) {
      testWidgets('$name on the preparing screen is Cancel', (tester) async {
        await arrange(tester);
        final release = slowCopy();
        await start(
          tester,
          armed: setup(prepareAfter: const Duration(milliseconds: 100)),
        );
        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );

        await close(tester);
        await tester.pumpAndSettle();

        expect(bridge.log, contains('cancel'));
        expect(preparing, findsNothing);
        release.complete();
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to end',
        );
        await elapse(tester);
        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      });
    }

    testWidgets(
      'the session ending while the preparing screen is up closes it and adds nothing',
      (tester) async {
        await arrange(tester);
        final release = slowCopy();
        await start(
          tester,
          armed: setup(
            prepareAfter: const Duration(milliseconds: 100),
            holdRetries: 40,
          ),
        );
        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );

        // The session ends under the sheet (the app's binding is gone).
        bindingGone = true;
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await until(
          tester,
          () => preparing.evaluate().isEmpty,
          'the preparing screen to close',
        );

        expect(preparing, findsNothing);
        expect(bridge.log, contains('cancel'));
        release.complete();
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to end',
        );
        await elapse(tester);
        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      },
    );

    // Copies that cannot be deleted: an entry in the batch that cannot be removed.
    void blockBatch(String directory) {
      final inner = Directory('$directory/inner')..createSync();
      File('${inner.path}/f').writeAsStringSync('x');
      lock(inner.path);
      addTearDown(() => unlock(inner.path));
    }

    testWidgets(
      'a Cancel during a copy whose copies cannot be deleted says they are removed later',
      (tester) async {
        if (isRoot()) return;
        await arrange(tester);
        final release = Completer<void>();
        // As the platform answers a copy that was cancelled under it.
        bridge.onCopy = (index, directory, name) async {
          blockBatch(directory);
          await release.future;
          return const NativeCancelled();
        };
        await start(
          tester,
          armed: setup(prepareAfter: const Duration(milliseconds: 100)),
        );
        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );

        await tester.tap(find.byKey(cancelKey));
        release.complete();
        await until(
          tester,
          () => find
              .text(const EnglishShareWords().copiesStay)
              .evaluate()
              .isNotEmpty,
          'the words that say the copies are removed later',
        );

        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'a Cancel that came after the last copy, whose copies cannot be deleted, says so too',
      (tester) async {
        if (isRoot()) return;
        await arrange(tester);
        final release = Completer<void>();
        bridge.onCopy = (index, directory, name) async {
          if (index == 0) await release.future;
          if (index == 1) blockBatch(directory);
          return null;
        };
        await start(
          tester,
          armed: setup(prepareAfter: const Duration(milliseconds: 100)),
        );
        arrive(2);
        await until(
          tester,
          () => preparing.evaluate().isNotEmpty,
          'the preparing screen',
        );

        await tester.tap(find.byKey(cancelKey));
        release.complete();
        await until(
          tester,
          () => find
              .text(const EnglishShareWords().copiesStay)
              .evaluate()
              .isNotEmpty,
          'the words that say the copies are removed later',
        );

        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'when only some items took too long, the sentence stays the general one',
      (tester) async {
        await arrange(tester);
        bridge
          ..leftOut[0] = 'timeout'
          ..leftOut[1] = 'not_media';
        await start(tester, armed: setup());

        arrive(2);
        await until(
          tester,
          () => find
              .text(
                'None of the shared items could be added. Nothing was sent.',
              )
              .evaluate()
              .isNotEmpty,
          'the general words',
        );

        expect(find.textContaining('took too long'), findsNothing);
      },
    );

    testWidgets('when every item took too long, the person is told so', (
      tester,
    ) async {
      await arrange(tester);
      bridge
        ..leftOut[0] = 'timeout'
        ..leftOut[1] = 'timeout';
      await start(tester, armed: setup());

      arrive(2);
      await until(
        tester,
        () => find
            .text('The shared items took too long to open. Nothing was sent.')
            .evaluate()
            .isNotEmpty,
        'the words that say it took too long',
      );

      expect(confirm, findsNothing);
      expect(sent(), isEmpty);
    });
  });

  group('another engine of the app owns the account', () {
    const waiting =
        'Stube Photos is busy with this account. The shared items are waiting.';
    const gaveUp =
        'Stube Photos is still busy with this account. Nothing was sent. Share the '
        'items again in a moment.';
    late OtherEngine other;

    Future<void> otherOwns(WidgetTester tester) async {
      other = (await tester.runAsync(OtherEngine.start))!;
      addTearDown(() => tester.runAsync(other.kill));
      expect(
        await tester.runAsync(() => other.call('acquire', durableOf(alex))),
        'acquired',
      );
    }

    testWidgets(
      'a share is held and told about, and is taken once the other engine lets go',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await otherOwns(tester);

        arrive(2);
        await until(
          tester,
          () => find.text(waiting).evaluate().isNotEmpty,
          'the person to be told the share is waiting',
        );

        expect(bridge.log, isNot(contains('finish')), reason: 'still held');
        expect(bridge.log, isNot(contains('markEligible')));
        expect(bridge.providerCalls, 0);
        expect(queues, isEmpty);
        expect(sent(), isEmpty);

        await tester.runAsync(() => other.call('release', durableOf(alex)));
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet once the account is free',
        );

        expect(sharedNames(tester), contains('IMG_0.jpg'));
        expect(sent(), isEmpty);
      },
    );

    Future<void> switchToBea(WidgetTester tester) async {
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await until(
        tester,
        () => find.text('Library for Bea').evaluate().isNotEmpty,
        'the other account to show',
      );
    }

    const changed = 'The account changed, so the shared items were not added.';

    testWidgets(
      'a share waiting for one account is ended, not offered to the account the app switches to',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 40));
        await otherOwns(tester);

        arrive(2);
        await until(
          tester,
          () => find.text(waiting).evaluate().isNotEmpty,
          'the share to be waiting',
        );
        await switchToBea(tester);
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to be ended',
        );
        await until(
          tester,
          () => find.text(changed).evaluate().isNotEmpty,
          'the account-changed words',
          timeout: const Duration(seconds: 20),
        );
        await elapse(tester);

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(confirm, findsNothing, reason: 'no sheet opens for Bea');
        expect(bridge.log, isNot(contains('markEligible')));
        expect(bridge.providerCalls, 0);
        expect(queueOf(bea).existsSync(), isFalse);
        expect(stagingOf(bea).existsSync(), isFalse);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'a share waiting for an account whose binding is lost is ended, even when a poll came meanwhile',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 40));
        await otherOwns(tester);

        arrive(2);
        await until(
          tester,
          () => find.text(waiting).evaluate().isNotEmpty,
          'the share to be waiting',
        );
        // The same account loses the household it was bound to, and the app asks the platform
        // again (a return to the front polls).
        injectedHousehold = 'stube:identity:household:h2';
        generation++;
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to be ended',
        );
        await until(
          tester,
          () => find.text(changed).evaluate().isNotEmpty,
          'the account-changed words',
          timeout: const Duration(seconds: 20),
        );
        await elapse(tester);

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(confirm, findsNothing);
        expect(bridge.log, isNot(contains('markEligible')));
        expect(bridge.providerCalls, 0);
        expect(queueOf(alex).existsSync(), isFalse);
        expect(stagingOf(alex).existsSync(), isFalse);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'a new share that arrives while the account switches is taken for the new account',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 40));
        await otherOwns(tester);

        arrive(2);
        await until(
          tester,
          () => find.text(waiting).evaluate().isNotEmpty,
          'the share to be waiting',
        );
        // The platform now holds a newer share behind the old one: finishing the old one hands
        // it over. (The fake does not check ids on finish; the real intake does.)
        bridge
          ..items = 1
          ..declared[0] = 40
          ..waiting.add(const NativeShare(shareId: 2, itemCount: 1));
        bridge.controller.add(
          const ShareArrived(NativeShare(shareId: 2, itemCount: 1)),
        );
        await switchToBea(tester);
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet for the newer share',
          timeout: const Duration(seconds: 20),
        );

        await until(
          tester,
          () => find.text(changed).evaluate().isNotEmpty,
          'the old share to be ended with the account-changed words',
          timeout: const Duration(seconds: 20),
        );

        // The old share (ended as moved) and the new one (finished by its own staging).
        expect(bridge.log.where((c) => c == 'finish'), hasLength(2));
        expect(sharedNames(tester), contains('IMG_0.jpg'));
        expect(
          sharedNames(tester),
          isNot(contains('IMG_1.jpg')),
          reason: 'the old share is gone',
        );
        expect(queueOf(bea).existsSync(), isTrue);
        expect(queueOf(alex).existsSync(), isFalse);
        expect(queues.single.scope, scopeOf(bea));
      },
    );

    testWidgets(
      'a share the other engine never lets go of is ended with words, once',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 2));
        await otherOwns(tester);
        Set<String> filesOnPhone() => {
          for (final e in phone.root.listSync(recursive: true))
            if (e is File) e.path,
        };
        final before = filesOnPhone();

        arrive(2);
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to be ended',
        );
        await until(
          tester,
          () => find.text(gaveUp).evaluate().isNotEmpty,
          'the share to be ended with words',
          timeout: const Duration(seconds: 20),
        );

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(bridge.log, isNot(contains('markEligible')));
        expect(bridge.providerCalls, 0);
        expect(confirm, findsNothing);
        expect(queues, isEmpty);
        expect(sent(), isEmpty);
        expect(filesOnPhone(), before, reason: 'nothing was made or deleted');
      },
    );

    testWidgets(
      'a share the other engine is copying is left alone when the wait runs out, and nothing is said of it',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 2));
        await otherOwns(tester);
        bridge.copiedElsewhere = true;

        arrive(2);
        await until(
          tester,
          () => bridge.log.contains('release'),
          'the wait to run out',
        );
        await elapse(tester);

        expect(
          bridge.log,
          isNot(contains('finish')),
          reason: 'not ours to end',
        );
        expect(bridge.active, isNotNull, reason: 'still held for its copier');
        expect(find.text(gaveUp), findsNothing);
        expect(
          find.text(waiting),
          findsOneWidget,
          reason: 'told once, while it waited',
        );
        expect(bridge.log, isNot(contains('markEligible')));
        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'a share whose copier is gone is ended by the engine that is left, once its wait ran out',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 2));
        // The engine that copied the share went away and gave it back: nothing copies it any more,
        // so the engine that is left asks to release it, and it ends.
        await otherOwns(tester);

        arrive(2);
        await until(
          tester,
          () => bridge.log.contains('release'),
          'the engine to give the share up',
        );
        await until(
          tester,
          () => find.text(gaveUp).evaluate().isNotEmpty,
          'the words of a share that was ended',
          timeout: const Duration(seconds: 20),
        );

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(
          bridge.log.indexOf('release'),
          lessThan(bridge.log.indexOf('finish')),
        );
      },
    );

    testWidgets(
      'a share that ended meanwhile is not spoken of by the engine that waited for it',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup(holdRetries: 2));
        await otherOwns(tester);
        bridge.releasedElsewhere = true;

        arrive(2);
        await until(
          tester,
          () => bridge.log.contains('release'),
          'the wait to run out',
        );
        await elapse(tester);

        expect(find.text(gaveUp), findsNothing);
        expect(find.textContaining('Nothing was sent'), findsNothing);
      },
    );
  });

  group('isolation', () {
    testWidgets(
      'a binding that goes (sign-out, revoked token) under an open sheet dismisses it and sends nothing',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);

        bindingGone = true;
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await until(
          tester,
          () => confirm.evaluate().isEmpty,
          'the sheet to close',
        );
        await elapse(tester);

        expect(sent(), isEmpty);
        expect(find.byType(ImportQueueScreen), findsNothing);
        expect(queueOf(bea).existsSync(), isFalse);
        expect(stagingOf(bea).existsSync(), isFalse);
      },
    );

    testWidgets('a household that moves under an open sheet ends it', (
      tester,
    ) async {
      await arrange(tester);
      await start(tester, armed: setup());
      await openSheet(tester);

      injectedHousehold = 'stube:identity:household:h2';
      generation++;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await until(
        tester,
        () => confirm.evaluate().isEmpty,
        'the sheet to close',
      );

      expect(sent(), isEmpty);
    });

    testWidgets(
      'a share that arrives while the other account shows is taken for that account only',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await tester.tap(find.byTooltip('Account'));
        await tester.pumpAndSettle();
        await tester.tap(
          find.byKey(
            ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
          ),
        );
        await until(
          tester,
          () => find.text('Library for Bea').evaluate().isNotEmpty,
          'the other account to show',
        );
        await elapse(tester);

        await openSheet(tester, items: 1);

        expect(queueOf(alex).existsSync(), isFalse);
        expect(stagingOf(alex).existsSync(), isFalse);
        expect(queueOf(bea).existsSync(), isTrue);
        expect(queues.single.scope, scopeOf(bea));
      },
    );
  });

  group('a late answer is never taken for another session', () {
    Future<void> switchToBea(WidgetTester tester) async {
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await until(
        tester,
        () => find.text('Library for Bea').evaluate().isNotEmpty,
        'the other account to show',
      );
      await elapse(tester);
    }

    testWidgets('switching account while a share is read cancels it', (
      tester,
    ) async {
      await arrange(tester);
      final reading = Completer<void>();
      final entered = Completer<void>();
      bridge.onDescribe = () {
        entered.complete();
        return reading.future;
      };
      await start(tester, armed: setup());

      arrive(2);
      await until(tester, () => entered.isCompleted, 'the read of the names');
      expect(bridge.log, isNot(contains('cancel')));

      await switchToBea(tester);
      await until(
        tester,
        () => bridge.log.contains('cancel'),
        'the platform to be told to stop',
      );
      reading.complete();
      await elapse(tester);

      expect(confirm, findsNothing);
      expect(sent(), isEmpty);
    });

    void expectUntouched(WidgetTester tester) {
      expect(bridge.log, isNot(contains('markEligible')));
      expect(bridge.log, isNot(contains('describe')));
      expect(bridge.log, isNot(contains('copyItem')));
      expect(bridge.providerCalls, 0);
      expect(confirm, findsNothing);
      expect(find.byType(ImportQueueScreen), findsNothing);
      expect(wire.log, isEmpty);
      expect(queueOf(alex).existsSync(), isFalse);
      expect(queueOf(bea).existsSync(), isFalse);
      expect(stagingOf(alex).existsSync(), isFalse);
      expect(stagingOf(bea).existsSync(), isFalse);
      expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
    }

    testWidgets(
      'a held activeShare answered after an account switch stages nothing for either account',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        final release = Completer<void>();
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2)
          ..onActiveShare = () => release.future;
        final asked = bridge.log.where((c) => c == 'activeShare').length;
        bridge.controller.add(ShareArrived(bridge.active!));
        await until(
          tester,
          () => bridge.log.where((c) => c == 'activeShare').length > asked,
          'activeShare to be asked',
        );

        await switchToBea(tester);
        release.complete();
        await elapse(tester);

        expectUntouched(tester);
      },
    );

    testWidgets(
      'a held activeShare answered after the binding is gone stages nothing',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        final release = Completer<void>();
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2)
          ..onActiveShare = () => release.future;
        final asked = bridge.log.where((c) => c == 'activeShare').length;
        bridge.controller.add(ShareArrived(bridge.active!));
        await until(
          tester,
          () => bridge.log.where((c) => c == 'activeShare').length > asked,
          'activeShare to be asked',
        );

        bindingGone = true;
        release.complete();
        await elapse(tester);

        expectUntouched(tester);
      },
    );

    testWidgets(
      'a household that moves while the import opens discards the share',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        holdOpen = Completer<void>();
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2);
        bridge.controller.add(ShareArrived(bridge.active!));
        await until(tester, () => opening, 'the import to start opening');

        injectedHousehold = 'stube:identity:household:h2';
        generation++;
        holdOpen!.complete();
        await elapse(tester);

        expect(bridge.log, isNot(contains('markEligible')));
        expect(bridge.log, isNot(contains('describe')));
        expect(bridge.providerCalls, 0);
        expect(confirm, findsNothing);
        expect(wire.log, isEmpty);
        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(await tester.runAsync(() => closed(queues.single)), isTrue);
      },
    );

    testWidgets(
      'a binding that moves right after staging is retired without a sheet or a send',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        bridge.onFinish = () async {
          injectedHousehold = 'stube:identity:household:h2';
          generation++;
        };

        arrive(2);
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'staging to end',
        );
        await elapse(tester);

        expect(confirm, findsNothing);
        expect(find.byType(ImportQueueScreen), findsNothing);
        expect(sent(), isEmpty);
        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(await tester.runAsync(() => closed(queues.single)), isTrue);
      },
    );

    testWidgets(
      'a failure after the share was delegated to staging ends it once and says nothing was sent only before Add',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        bridge.onFinish = () async => stampThrowsOnce = true;

        arrive(2);
        await until(
          tester,
          () => find
              .text(const EnglishShareWords().failed(confirmed: false))
              .evaluate()
              .isNotEmpty,
          'the failure to be told',
        );

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(
          find.text(const EnglishShareWords().failed(confirmed: true)),
          findsNothing,
        );
        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'staging in flight when the account switches is retired and never shown or sent',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        final inCopy = Completer<void>();
        final release = Completer<void>();
        bridge.onCopy = (index, directory, name) async {
          if (!inCopy.isCompleted) inCopy.complete();
          await release.future;
          return null;
        };
        arrive(2);
        await until(tester, () => inCopy.isCompleted, 'staging to be copying');

        await switchToBea(tester);
        release.complete();
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the retired share to end',
        );
        await elapse(tester);

        expect(confirm, findsNothing);
        expect(find.byType(ImportQueueScreen), findsNothing);
        expect(sent(), isEmpty);
        expect(queueOf(bea).existsSync(), isFalse);
        expect(stagingOf(bea).existsSync(), isFalse);
        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
      },
    );
  });

  group('a cold start', () {
    int asks() => bridge.log.where((c) => c == 'activeShare').length;
    int marks() => bridge.log.where((c) => c == 'markEligible').length;

    testWidgets(
      'does not take a held share before the accounts are restored, and takes it once for the account that shows',
      (tester) async {
        await arrange(tester);
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2);
        restoreGate = Completer<void>();
        await mount(tester, armed: setup());
        bridge.controller.add(ShareArrived(bridge.active!));
        await elapse(tester);

        expect(asks(), 0);
        expect(bridge.log, isNot(contains('finish')));
        expect(bridge.active, isNotNull);
        expect(queueOf(alex).existsSync(), isFalse);

        restoreGate!.complete();
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet once the account shows',
        );
        bridge.controller.add(
          ShareArrived(
            bridge.active ?? const NativeShare(shareId: 1, itemCount: 2),
          ),
        );
        await elapse(tester);

        expect(marks(), 1);
        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(queues.single.scope, scopeOf(alex));
        expect(queueOf(bea).existsSync(), isFalse);
      },
    );

    final signInFirst = const EnglishShareWords().signInFirst;

    testWidgets(
      'a share made while a signed-in account can be opened says to open it or sign in, and the sheet comes when it opens',
      (tester) async {
        await arrange(tester);
        alexSignedOut = true;
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2);
        await mount(tester, armed: setup());
        await until(
          tester,
          () => find
              .text(const EnglishShareWords().openOrSignIn)
              .evaluate()
              .isNotEmpty,
          'the words that say to open an account or sign in',
        );
        expect(find.text(signInFirst), findsNothing);
        expect(find.textContaining('Open Bea'), findsOneWidget);
        expect(confirm, findsNothing);

        await tester.tap(find.textContaining('Open Bea'));
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet once an account opens',
        );

        expect(
          find.text(const EnglishShareWords().openOrSignIn),
          findsNothing,
          reason: 'the notice goes when an account opens',
        );
        expect(queues.single.scope, scopeOf(bea));
      },
    );

    testWidgets('on a German phone the notice about a held share is German', (
      tester,
    ) async {
      tester.platformDispatcher.localesTestValue = const [Locale('de')];
      addTearDown(tester.platformDispatcher.clearLocalesTestValue);
      await arrange(tester);
      alexSignedOut = true;
      bridge
        ..items = 2
        ..active = const NativeShare(shareId: 1, itemCount: 2);
      await mount(tester, armed: setup());

      await until(
        tester,
        () => find
            .text('Öffne zuerst ein Konto oder melde dich an.')
            .evaluate()
            .isNotEmpty,
        'the German words',
      );
    });

    testWidgets(
      'a share made while signed out says to sign in first, once, and leaves it held',
      (tester) async {
        await arrange(tester);
        noAccounts = true;
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2);
        await mount(tester, armed: setup());
        await until(
          tester,
          () => find.text(signInFirst).evaluate().isNotEmpty,
          'the words that say to sign in first',
        );
        bridge.controller.add(ShareArrived(bridge.active!));
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await elapse(tester);
        await elapse(tester);

        expect(
          find.text(signInFirst),
          findsOneWidget,
          reason: 'once per share',
        );
        expect(
          bridge.log,
          everyElement('activeShare'),
          reason: 'only asked what is held',
        );
        expect(bridge.active, isNotNull, reason: 'held for the sign-in');
        expect(wire.log, isEmpty);
        expect(queueOf(alex).existsSync(), isFalse);
        expect(queueOf(bea).existsSync(), isFalse);
        expect(queues, isEmpty);
      },
    );

    // A signed-out screen that offers Bea, a share held, and the sign-in notice shown for it.
    Future<void> signedOutWithBea(WidgetTester tester) async {
      await arrange(tester);
      alexSignedOut = true;
      bridge
        ..items = 2
        ..active = const NativeShare(shareId: 1, itemCount: 2);
      await mount(tester, armed: setup());
      await until(
        tester,
        () => find
            .text(const EnglishShareWords().openOrSignIn)
            .evaluate()
            .isNotEmpty,
        'the words that say to open an account or sign in',
      );
    }

    ScaffoldMessengerState messenger(WidgetTester tester) =>
        ScaffoldMessenger.of(tester.element(find.byType(Scaffold).first));

    testWidgets(
      'an account that opens after the notice timed out neither throws nor hides another notice',
      (tester) async {
        await signedOutWithBea(tester);
        // The browser sign-in takes longer than the notice stays up, and something else is said.
        await tester.pump(const Duration(seconds: 6));
        await tester.pump(const Duration(seconds: 1));
        expect(find.text(const EnglishShareWords().openOrSignIn), findsNothing);
        messenger(tester).showSnackBar(
          const SnackBar(
            content: Text('Another notice'),
            duration: Duration(minutes: 1),
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(seconds: 1));
        expect(find.text('Another notice'), findsOneWidget);

        await tester.tap(find.textContaining('Open Bea'));
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet once the account opens',
        );

        expect(tester.takeException(), isNull);
        expect(find.text('Another notice'), findsOneWidget);
      },
    );

    testWidgets(
      'a notice queued behind another one is dropped when an account opens, and the other stays',
      (tester) async {
        await arrange(tester);
        alexSignedOut = true;
        bridge
          ..items = 2
          ..active = null;
        await mount(tester, armed: setup());
        await until(
          tester,
          () => find.textContaining('Open Bea').evaluate().isNotEmpty,
          'the page that offers Bea',
        );
        messenger(tester).showSnackBar(
          const SnackBar(
            content: Text('Another notice'),
            duration: Duration(minutes: 1),
          ),
        );
        await tester.pump();
        // The share arrives while that notice is up: ours waits behind it.
        bridge.active = const NativeShare(shareId: 1, itemCount: 2);
        bridge.controller.add(ShareArrived(bridge.active!));
        await elapse(tester);
        expect(find.text('Another notice'), findsOneWidget);
        expect(find.text(const EnglishShareWords().openOrSignIn), findsNothing);

        await tester.tap(find.textContaining('Open Bea'));
        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet once the account opens',
        );
        expect(
          find.text('Another notice'),
          findsOneWidget,
          reason: 'not ours to close',
        );
        messenger(tester).hideCurrentSnackBar();
        for (var i = 0; i < 20; i++) {
          await tester.pump(const Duration(milliseconds: 100));
        }

        expect(tester.takeException(), isNull);
        expect(
          find.text(const EnglishShareWords().openOrSignIn),
          findsNothing,
          reason: 'it never shows once an account has opened',
        );
      },
    );

    testWidgets(
      'a share made while the accounts are still being restored says nothing',
      (tester) async {
        await arrange(tester);
        restoreGate = Completer<void>();
        bridge
          ..items = 2
          ..active = const NativeShare(shareId: 1, itemCount: 2);
        await mount(tester, armed: setup());
        bridge.controller.add(ShareArrived(bridge.active!));
        await elapse(tester);
        await elapse(tester);

        expect(find.text(signInFirst), findsNothing);
        expect(bridge.log, isEmpty);
        restoreGate!.complete();
      },
    );

    testWidgets(
      'takes up what the person confirmed before the app stopped, once, with no new share',
      (tester) async {
        await arrange(tester);
        await confirmedByAnEarlierRun(tester);
        expect(wire.log, isEmpty, reason: 'the earlier run sent nothing');
        bridge.active = null;

        await start(tester, armed: setup());
        await until(
          tester,
          () => wire.where('POST', '/api/files/v1/files').isNotEmpty,
          'the confirmed work to be linked',
        );
        await elapse(tester);

        expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
        expect(wire.upload.uploadCount, 1);
        expect(confirm, findsNothing, reason: 'no share was announced');
      },
    );

    // What the iPhone extension leaves for alex when the person confirmed a share, in a fresh App
    // Group folder; the account has no queue file yet.
    ShareInbox extensionShare() {
      final group = Directory.systemTemp.createTempSync('group-');
      addTearDown(() => group.deleteSync(recursive: true));
      final inbox = ShareInbox(Directory('${group.path}/share-inbox'));
      final scope = scopeOf(alex);
      final batch = Directory('${inbox.accountDirectory(scope).path}/ext-1')
        ..createSync(recursive: true);
      File('${batch.path}/i0').writeAsBytesSync(List.filled(40, 0x5a));
      File('${batch.path}/manifest.json').writeAsStringSync(
        jsonEncode({
          'v': 1,
          'batch_id': 'ext-1',
          'owner':
              '${StagingArea.keyOf(scope.server)}/${StagingArea.keyOf(scope.account)}',
          'phase': 'confirmed',
          'created_at': 1798027200000,
          'confirmed_at': 1798027260000,
          'household_id': _household,
          'items': [
            {
              'id': 'i0',
              'display_name': 'IMG_1.heic',
              'group_id': null,
              'media_type': 'image/heic',
              'part': 'single',
              'size': 40,
            },
          ],
          'origin': 'share-extension',
          'sign_in': 'sign-in-1',
          'choices': {
            'ack': null,
            'album': null,
            'cellular': false,
            'role': null,
          },
        }),
      );
      expect(queueOf(alex).existsSync(), isFalse);
      return inbox;
    }

    testWidgets(
      'takes up what the iPhone extension confirmed for the account, though the account never shared before',
      (tester) async {
        await arrange(tester);
        bridge.active = null;
        final inbox = extensionShare();
        final batch = Directory(
          '${inbox.accountDirectory(scopeOf(alex)).path}/ext-1',
        );

        await start(tester, armed: setup(inbox: () async => inbox));
        await until(
          tester,
          () => wire.where('POST', '/api/files/v1/files').isNotEmpty,
          'the extension share to be linked',
        );
        await elapse(tester);

        expect(wire.upload.uploadCount, 1);
        expect(batch.existsSync(), isFalse, reason: 'moved out of the inbox');
      },
    );

    testWidgets(
      'the first share an install takes from the extension shows the Imports entry and the tray at once, with no restart',
      (tester) async {
        await arrange(tester);
        bridge.active = null;
        final inbox = extensionShare();
        final release = wire.upload.holdForTheTest((s) => s.method == 'PATCH');

        await start(tester, armed: setup(inbox: () async => inbox));
        await until(
          tester,
          () => wire.upload.held?.isCompleted ?? false,
          'the extension share to be on its way',
        );
        await elapse(tester);
        expect(
          find.byKey(const ValueKey('import-tray-row')),
          findsOneWidget,
          reason: 'the strip of shares in progress',
        );
        await tester.tap(find.byTooltip('Account'));
        await tester.pumpAndSettle();
        await until(
          tester,
          () => find
              .widgetWithText(ListTile, 'Shared photos')
              .evaluate()
              .isNotEmpty,
          'the Imports entry',
        );

        release();
        await elapse(tester);
      },
    );

    group('while another engine owns the account', () {
      late OtherEngine other;

      Future<void> otherOwns(WidgetTester tester) async {
        other = (await tester.runAsync(OtherEngine.start))!;
        addTearDown(() => tester.runAsync(other.kill));
        expect(
          await tester.runAsync(() => other.call('acquire', durableOf(alex))),
          'acquired',
        );
      }

      Future<void> lets(WidgetTester tester) =>
          tester.runAsync(() => other.call('release', durableOf(alex)))
              as Future<void>;

      // The resume asks again every 50 ms for [retries] tries.
      ShareImportSetup resuming({int retries = 12}) => setup(
        resumeEvery: const Duration(milliseconds: 50),
        resumeRetries: retries,
      );

      // Several intervals of the retry, and then some.
      Future<void> pastIntervals(WidgetTester tester, [int rounds = 4]) async {
        for (var i = 0; i < rounds; i++) {
          await elapse(tester);
        }
      }

      testWidgets(
        'confirmed work is taken up once the other engine lets go, with no new share',
        (tester) async {
          await arrange(tester);
          await confirmedByAnEarlierRun(tester);
          bridge.active = null;
          await otherOwns(tester);

          // A budget the waiting below does not use up.
          await start(tester, armed: resuming(retries: 400));
          await elapse(tester);
          expect(
            wire.log,
            isEmpty,
            reason: 'the other engine owns the account',
          );
          expect(queues, isEmpty);

          await lets(tester);
          await until(
            tester,
            () => wire.where('POST', '/api/files/v1/files').isNotEmpty,
            'the confirmed work to be linked',
          );
          await elapse(tester);

          expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
          expect(wire.upload.uploadCount, 1);
          expect(confirm, findsNothing, reason: 'no share was announced');
        },
      );

      testWidgets(
        'giving up is not final: returning to the front tries again, and many returns run one resume',
        (tester) async {
          await arrange(tester);
          await confirmedByAnEarlierRun(tester);
          bridge.active = null;
          await otherOwns(tester);

          await start(tester, armed: resuming(retries: 2));
          // Far past the whole budget (2 tries, 50 ms apart) with the other engine still owning
          // the account: the resume has given up.
          await pastIntervals(tester);
          await lets(tester);
          // Past several more intervals: a loop still running would have taken the work by now.
          await pastIntervals(tester);
          expect(
            wire.log,
            isEmpty,
            reason: 'it gave up; nothing came by itself',
          );
          expect(queues, isEmpty);

          for (var i = 0; i < 3; i++) {
            tester.binding.handleAppLifecycleStateChanged(
              AppLifecycleState.resumed,
            );
          }
          await until(
            tester,
            () => wire.where('POST', '/api/files/v1/files').isNotEmpty,
            'the confirmed work to be linked after a return to the front',
          );
          await elapse(tester);

          expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
          expect(wire.upload.uploadCount, 1);
          expect(queues, hasLength(1), reason: 'one import, one queue');
        },
      );

      testWidgets('no resume is left running once the app went', (
        tester,
      ) async {
        await arrange(tester);
        await confirmedByAnEarlierRun(tester);
        bridge.active = null;
        await otherOwns(tester);
        await start(tester, armed: resuming(retries: 400));
        await elapse(tester);

        await tester.pumpWidget(const SizedBox());
        await elapse(tester);
        await lets(tester);
        await pastIntervals(tester);

        expect(queues, isEmpty, reason: 'nothing opened after the app went');
        expect(wire.log, isEmpty);
      });

      testWidgets(
        'no resume is left running once the session ended with the app still running',
        (tester) async {
          await arrange(tester);
          await confirmedByAnEarlierRun(tester);
          bridge.active = null;
          await otherOwns(tester);
          await start(tester, armed: resuming(retries: 400));
          await elapse(tester);

          // The person moves to the other account while a retry is pending.
          await tester.tap(find.byTooltip('Account'));
          await tester.pumpAndSettle();
          await tester.tap(
            find.byKey(
              ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
            ),
          );
          await until(
            tester,
            () => find.text('Library for Bea').evaluate().isNotEmpty,
            'the other account to show',
          );
          await lets(tester);
          await pastIntervals(tester);

          expect(
            queues,
            isEmpty,
            reason: 'nothing opened for the account left',
          );
          expect(wire.log, isEmpty, reason: 'nothing was sent');
        },
      );
    });

    testWidgets('does not make a queue for an account that never shared', (
      tester,
    ) async {
      await arrange(tester);
      await start(tester, armed: setup());

      expect(queueOf(alex).existsSync(), isFalse);
      expect(queues, isEmpty);
      expect(wire.log, isEmpty);
    });
  });

  group('review findings of the share wiring', () {
    Future<void> openMenu(WidgetTester tester) async {
      // Back from what a row opened lands on Settings, which is already the menu.
      final settings = find.byKey(const ValueKey<String>('photos-settings'));
      if (settings.evaluate().isNotEmpty) return;
      await tester.tap(find.byTooltip('Account'));
      await tester.pumpAndSettle();
    }

    final importsEntry = find.widgetWithText(ListTile, 'Shared photos');

    Future<void> goBack(WidgetTester tester) async {
      await tester.pageBack();
      await tester.pumpAndSettle();
      await elapse(tester);
    }

    Future<void> rebuild(WidgetTester tester) async {
      tester.element(find.byType(AppRoot)).markNeedsBuild();
      await tester.pump();
      await elapse(tester);
    }

    Future<void> switchToBea(WidgetTester tester) async {
      await openMenu(tester);
      await tester.tap(
        find.byKey(
          ValueKey<String>('photos-account:Bea on $_shownSecondServer'),
        ),
      );
      await until(
        tester,
        () => find.text('Library for Bea').evaluate().isNotEmpty,
        'the other account to show',
      );
      await elapse(tester);
    }

    // Makes the deletion of the staged share fail: an entry in it that cannot be removed.
    Future<void> blockDiscard(WidgetTester tester) async {
      await tester.runAsync(() async {
        final batch = stagingOf(alex)
            .listSync(recursive: true)
            .whereType<Directory>()
            .firstWhere((d) => d.path.endsWith('/b1'));
        final inner = Directory('${batch.path}/inner')..createSync();
        File('${inner.path}/f').writeAsStringSync('x');
        await Process.run('chmod', ['555', inner.path]);
        addTearDown(() => Process.run('chmod', ['755', inner.path]));
      });
    }

    Future<void> unblockDiscard(WidgetTester tester) async {
      await tester.runAsync(() async {
        for (final d in stagingOf(alex).listSync(recursive: true)) {
          if (d is Directory && d.path.endsWith('/inner')) {
            await Process.run('chmod', ['755', d.path]);
          }
        }
      });
    }

    Future<void> endSession(WidgetTester tester) async {
      bindingGone = true;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump();
    }

    // Imports opened while the cold start is still taking up the confirmed work: the holder offers
    // it read-only, and the engine that runs it is published later.
    group('Imports opened before the cold-start engine is published', () {
      final cancel = find.widgetWithText(TextButton, 'Cancel');
      final resumeButton = find.widgetWithText(TextButton, 'Resume');

      Future<void> coldStartHeld(WidgetTester tester) async {
        await arrange(tester);
        await confirmedByAnEarlierRun(tester);
        bridge.active = null;
        holdOpen = Completer<void>();
        await start(tester, armed: setup());
        await until(tester, () => opening, 'the import to be opening');
      }

      Future<void> openImportsScreen(WidgetTester tester) async {
        await openMenu(tester);
        await until(
          tester,
          () => importsEntry.evaluate().isNotEmpty,
          'the Imports entry',
        );
        await tester.tap(importsEntry);
        await tester.pumpAndSettle();
        await elapse(tester);
        expect(find.byType(ImportQueueScreen), findsOneWidget);
      }

      testWidgets(
        'the open screen takes the engine once it is published: current progress and working controls, no reopening',
        (tester) async {
          await coldStartHeld(tester);
          final release = wire.upload.holdForTheTest(
            (s) => s.method == 'PATCH',
          );
          await openImportsScreen(tester);
          final shown = tester.element(find.byType(ImportQueueScreen));
          expect(cancel, findsNothing, reason: 'no engine yet: read-only');
          expect(resumeButton, findsNothing);

          holdOpen!.complete();
          await until(
            tester,
            () => wire.upload.held?.isCompleted ?? false,
            'the resumed upload to reach the server',
          );
          await until(
            tester,
            () => cancel.evaluate().isNotEmpty,
            'the screen to take the engine',
          );

          expect(
            identical(tester.element(find.byType(ImportQueueScreen)), shown),
            isTrue,
            reason: 'the same screen, not a reopened one',
          );
          expect(find.byType(ImportProgressRow), findsOneWidget);
          await tester.tap(cancel);
          await until(
            tester,
            () => wire.deletes >= 1,
            'the abort to reach the server',
          );
          release();
          await elapse(tester);
          expect(
            wire.upload.seen.where((r) => r.method == 'PATCH'),
            hasLength(1),
            reason: 'one send: the screen took the engine, it did not start another',
          );
          expect(wire.upload.uploadCount, 1);
          expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
        },
      );

      testWidgets(
        'a screen popped before the publication stays gone and nothing is sent for it',
        (tester) async {
          await coldStartHeld(tester);
          final release = wire.upload.holdForTheTest(
            (s) => s.method == 'PATCH',
          );
          await openImportsScreen(tester);
          await goBack(tester);
          expect(find.byType(ImportQueueScreen), findsNothing);
          // The holder's source is the holder's: leaving the screen did not close it.
          await openMenu(tester);
          await tester.tap(importsEntry);
          await tester.pumpAndSettle();
          await elapse(tester);
          expect(find.byType(ImportProgressRow), findsOneWidget);
          await goBack(tester);

          holdOpen!.complete();
          await until(
            tester,
            () => wire.upload.held?.isCompleted ?? false,
            'the resumed upload to reach the server',
          );
          await elapse(tester);

          expect(find.byType(ImportQueueScreen), findsNothing);
          expect(tester.takeException(), isNull);
          release();
          await elapse(tester);
          expect(
            wire.upload.seen.where((r) => r.method == 'PATCH'),
            hasLength(1),
          );
        },
      );

      testWidgets(
        'a sign-out while it waits retires the screen and the publication changes nothing',
        (tester) async {
          await coldStartHeld(tester);
          await openImportsScreen(tester);

          await endSession(tester);
          await elapse(tester);
          expect(find.byType(ImportQueueScreen), findsNothing);
          holdOpen!.complete();
          await elapse(tester);
          await elapse(tester);

          expect(find.byType(ImportQueueScreen), findsNothing);
          expect(tester.takeException(), isNull);
          expect(wire.upload.seen.where((r) => r.method == 'PATCH'), isEmpty);
        },
      );

      testWidgets(
        'another household while it waits retires the screen and the publication changes nothing',
        (tester) async {
          await coldStartHeld(tester);
          await openImportsScreen(tester);

          injectedHousehold = 'stube:identity:household:h2';
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
          await tester.pump();
          await elapse(tester);
          expect(find.byType(ImportQueueScreen), findsNothing);
          holdOpen!.complete();
          await elapse(tester);
          await elapse(tester);

          expect(find.byType(ImportQueueScreen), findsNothing);
          expect(tester.takeException(), isNull);
          expect(wire.upload.seen.where((r) => r.method == 'PATCH'), isEmpty);
        },
      );
    });

    group('Imports after the first Add (no restart)', () {
      testWidgets(
        'the entry appears after the first Add, with the live Cancel of the same engine',
        (tester) async {
          await arrange(tester);
          await start(tester, armed: setup());
          final release = wire.upload.hold((s) => s.method == 'PATCH');
          await openSheet(tester, items: 1);
          await addAndWait(tester);
          await until(
            tester,
            () => wire.upload.held?.isCompleted ?? false,
            'the upload to be held on the server',
          );

          await goBack(tester);
          await openMenu(tester);
          expect(importsEntry, findsOneWidget);
          await tester.tap(importsEntry);
          await tester.pumpAndSettle();
          await elapse(tester);

          expect(find.byType(ImportProgressRow), findsOneWidget);
          final cancel = find.widgetWithText(TextButton, 'Cancel');
          expect(cancel, findsOneWidget);
          await tester.tap(cancel);
          await until(
            tester,
            () => wire.deletes >= 1,
            'the abort to reach the server',
          );
          release();
          await elapse(tester);
          expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
        },
      );

      testWidgets(
        'an empty lookup that is still pending when the first Add lands does not hide the entry',
        (tester) async {
          await arrange(tester);
          final answer = Completer<void>();
          var lookups = 0;
          openImports = (file, scope) async {
            if (lookups++ == 0) {
              // Looked at the empty phone before the share; its answer is only late.
              await answer.future;
              return null;
            }
            return openExistingImportQueue(file, scope);
          };
          await start(tester, armed: setup());
          await openSheet(tester, items: 1);
          await addAndWait(tester);
          expect(lookups, 1, reason: 'the first lookup is still pending');

          answer.complete();
          await elapse(tester);
          await goBack(tester);
          await openMenu(tester);

          expect(importsEntry, findsOneWidget);
          expect(lookups, greaterThanOrEqualTo(2));
        },
      );

      testWidgets('the menu never creates a writer', (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openMenu(tester);
        await elapse(tester);

        expect(importsEntry, findsNothing);
        expect(queueOf(alex).existsSync(), isFalse);
        expect(queues, isEmpty);
      });
    });

    group('a held share is polled for the actual session and binding', () {
      void hold() {
        bridge.items = 1;
        bridge.declared[0] = 40;
        bridge.active = const NativeShare(shareId: 1, itemCount: 1);
      }

      testWidgets(
        'unbound at the first poll, bound later without a resume: taken',
        (tester) async {
          await arrange(tester);
          bindingGone = true;
          hold();
          await start(tester, armed: setup());
          await elapse(tester);
          expect(confirm, findsNothing);

          bindingGone = false;
          await rebuild(tester);

          await until(
            tester,
            () => confirm.evaluate().isNotEmpty,
            'the sheet once the binding exists',
          );
        },
      );

      testWidgets(
        'a cold start whose token is refreshed after the first look: the share is shown, with no other trigger',
        (tester) async {
          final refreshing = Completer<void>();
          await arrange(
            tester,
            expired: true,
            tokenClient: MockClient((_) async {
              await refreshing.future;
              // The household is known once the refresh answered.
              bindingGone = false;
              return http.Response(
                jsonEncode({
                  'access_token': 'refreshed-token',
                  'refresh_token': 'rotated-token',
                  'expires_in': 3600,
                }),
                200,
                headers: {'content-type': 'application/json'},
              );
            }),
          );
          bindingGone = true;
          hold();
          await start(tester, armed: setup());
          await elapse(tester);
          expect(confirm, findsNothing, reason: 'no household yet');

          refreshing.complete();

          await until(
            tester,
            () => confirm.evaluate().isNotEmpty,
            'the sheet once the refresh gave the household',
          );
        },
      );

      testWidgets(
        'a cold start that is offline takes the held share when the network returns, with no resume',
        (tester) async {
          var online = false;
          var asked = 0;
          await arrange(
            tester,
            expired: true,
            tokenClient: MockClient((_) async {
              asked++;
              if (!online) throw http.ClientException('offline');
              bindingGone = false;
              return http.Response(
                jsonEncode({
                  'access_token': 'refreshed-token',
                  'refresh_token': 'rotated-token',
                  'expires_in': 3600,
                }),
                200,
                headers: {'content-type': 'application/json'},
              );
            }),
          );
          bindingGone = true;
          hold();
          await start(tester, armed: setup());
          await until(tester, () => asked > 0, 'the first try of the token');
          expect(confirm, findsNothing, reason: 'offline: no household');

          online = true;

          await until(
            tester,
            () => confirm.evaluate().isNotEmpty,
            'the sheet once the network is back, without a resume',
          );
        },
      );

      // The token request counts itself and answers [answer].
      MockClient failingToken(
        List<int> asked,
        http.Response Function() answer,
      ) => MockClient((_) async {
        asked.add(1);
        return answer();
      });

      // The first token request is made after the Library shows, not before: wait for it instead of
      // reading the count after a fixed number of frames, which a loaded runner does not reach.
      Future<void> firstAsk(WidgetTester tester, List<int> asked) =>
          until(tester, () => asked.isNotEmpty, 'the first token request');

      Future<void> passFakeTime(WidgetTester tester, Duration time) async {
        for (var left = time; left > Duration.zero;) {
          const step = Duration(milliseconds: 250);
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 20)),
          );
          await tester.pump(step);
          left -= step;
        }
      }

      // Lets fake time pass until the server is asked once more than [before] times, and fails when
      // that takes longer than [within]. A fixed span can end before the answer to the last request
      // was handled in real time (the next wait is armed only then); a limit below the unreset wait
      // still tells a restarted wait from one that kept doubling.
      Future<void> askedAgain(
        WidgetTester tester,
        List<int> asked,
        int before, {
        required Duration within,
      }) async {
        const step = Duration(seconds: 1);
        for (var left = within; asked.length <= before; left -= step) {
          if (left <= Duration.zero) {
            fail('not asked again within ${within.inSeconds} s');
          }
          await passFakeTime(tester, step);
        }
      }

      testWidgets(
        'a server that answers with an error is asked again after twice the wait, not after the first',
        (tester) async {
          bindingRetry = const Duration(seconds: 5);
          bindingRetryLongest = const Duration(minutes: 1);
          final asked = <int>[];
          await arrange(
            tester,
            expired: true,
            tokenClient: failingToken(asked, () => http.Response('', 503)),
          );
          bindingGone = true;
          hold();
          await start(tester, armed: setup());
          await firstAsk(tester, asked);
          expect(asked, hasLength(1));

          await passFakeTime(tester, const Duration(seconds: 6));
          expect(
            asked,
            hasLength(1),
            reason: 'not after 5 s: the wait doubled',
          );

          await passFakeTime(tester, const Duration(seconds: 12));
          expect(asked, hasLength(2), reason: 'after the doubled wait');
        },
      );

      testWidgets('a return starts the waits again from the first', (
        tester,
      ) async {
        bindingRetry = const Duration(seconds: 5);
        bindingRetryLongest = const Duration(minutes: 10);
        final asked = <int>[];
        await arrange(
          tester,
          expired: true,
          tokenClient: failingToken(asked, () => http.Response('', 503)),
        );
        bindingGone = true;
        hold();
        await start(tester, armed: setup());
        // Waits so far: 10 s, then 20 s: the third ask comes after about 30 s.
        for (var i = 0; i < 40 && asked.length < 3; i++) {
          await passFakeTime(tester, const Duration(seconds: 2));
        }
        expect(asked.length, greaterThanOrEqualTo(3));
        // Let the third answer be handled, so the next wait (40 s) is armed.
        await elapse(tester);

        final beforeReturn = asked.length;
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        // Without the return the next request comes after 40 s.
        await askedAgain(
          tester,
          asked,
          beforeReturn,
          within: const Duration(seconds: 30),
        );

        // The first wait again is 10 s; the next one would have been 40 s.
        await askedAgain(
          tester,
          asked,
          asked.length,
          within: const Duration(seconds: 30),
        );
      });

      testWidgets(
        'another account that shows starts the waits again from the first',
        (tester) async {
          bindingRetry = const Duration(seconds: 5);
          bindingRetryLongest = const Duration(minutes: 10);
          final asked = <int>[];
          await arrange(
            tester,
            expired: true,
            tokenClient: failingToken(asked, () => http.Response('', 503)),
          );
          bindingGone = true;
          await start(tester, armed: setup());
          for (var i = 0; i < 40 && asked.length < 3; i++) {
            await passFakeTime(tester, const Duration(seconds: 2));
          }
          expect(asked.length, greaterThanOrEqualTo(3));
          await elapse(tester);

          final beforeSwitch = asked.length;
          await switchToBea(tester);
          await askedAgain(
            tester,
            asked,
            beforeSwitch,
            within: const Duration(seconds: 30),
          );

          await askedAgain(
            tester,
            asked,
            asked.length,
            within: const Duration(seconds: 30),
          );
        },
      );

      testWidgets(
        'nothing is asked of the server while the app is in the background, and the return asks again',
        (tester) async {
          bindingRetry = const Duration(seconds: 5);
          final asked = <int>[];
          var online = false;
          await arrange(
            tester,
            expired: true,
            tokenClient: MockClient((_) async {
              asked.add(1);
              if (!online) throw http.ClientException('offline');
              bindingGone = false;
              return http.Response(
                jsonEncode({
                  'access_token': 'refreshed-token',
                  'refresh_token': 'rotated-token',
                  'expires_in': 3600,
                }),
                200,
                headers: {'content-type': 'application/json'},
              );
            }),
          );
          bindingGone = true;
          hold();
          await start(tester, armed: setup());
          await firstAsk(tester, asked);

          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.paused,
          );
          final before = asked.length;
          await passFakeTime(tester, const Duration(seconds: 7));
          expect(
            asked.length,
            before,
            reason: 'no timer runs in the background',
          );

          online = true;
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
          await until(
            tester,
            () => confirm.evaluate().isNotEmpty,
            'the sheet after the return',
          );
        },
      );

      testWidgets(
        'a return that asks for the token again does not leave an older retry to ask a second time',
        (tester) async {
          bindingRetry = const Duration(seconds: 5);
          final asked = <int>[];
          var online = false;
          await arrange(
            tester,
            expired: true,
            tokenClient: MockClient((_) async {
              asked.add(1);
              if (!online) throw http.ClientException('offline');
              bindingGone = false;
              return http.Response(
                jsonEncode({
                  'access_token': 'refreshed-token',
                  'refresh_token': 'rotated-token',
                  'expires_in': 3600,
                }),
                200,
                headers: {'content-type': 'application/json'},
              );
            }),
          );
          bindingGone = true;
          hold();
          await start(tester, armed: setup());
          await firstAsk(tester, asked);
          final first = asked.length;

          // The retry is pending (200 ms); the return asks at once and succeeds.
          online = true;
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
          await until(
            tester,
            () => confirm.evaluate().isNotEmpty,
            'the sheet after the return',
          );
          await passFakeTime(tester, const Duration(seconds: 7));

          expect(asked.length, first + 1, reason: 'only the return asked');
        },
      );

      testWidgets('another account that shows is polled for itself', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await elapse(tester);
        expect(confirm, findsNothing);
        hold();

        await switchToBea(tester);

        await until(
          tester,
          () => confirm.evaluate().isNotEmpty,
          'the sheet for the other account',
        );
        expect(queueOf(bea).existsSync(), isTrue);
        expect(queueOf(alex).existsSync(), isFalse);
      });

      int asks() => bridge.log.where((c) => c == 'activeShare').length;

      testWidgets(
        'a resume that brings a new binding polls it once, and the rebuild after it does not poll again',
        (tester) async {
          await arrange(tester);
          await start(tester, armed: setup());
          await elapse(tester);
          expect(asks(), 1);

          generation++;
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
          await tester.pump();
          await elapse(tester);
          expect(asks(), 2, reason: 'the resume polled the new binding');

          for (var i = 0; i < 3; i++) {
            await rebuild(tester);
          }

          expect(asks(), 2, reason: 'the binding was recorded by the resume');
        },
      );

      testWidgets('a changed account polls once for its own binding', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await elapse(tester);
        expect(asks(), 1);

        await switchToBea(tester);
        for (var i = 0; i < 3; i++) {
          await rebuild(tester);
        }

        expect(asks(), 2);
      });

      testWidgets('rebuilds of a polled session ask the platform once', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await elapse(tester);
        final asked = bridge.log.where((c) => c == 'activeShare').length;
        expect(asked, 1);

        for (var i = 0; i < 4; i++) {
          await rebuild(tester);
        }

        expect(bridge.log.where((c) => c == 'activeShare'), hasLength(asked));
      });
    });

    group('a session that ends under an open sheet', () {
      testWidgets(
        'closes the sheet and frees the flow even when deleting the copies fails',
        (tester) async {
          await arrange(tester);
          await start(tester, armed: setup());
          await openSheet(tester);
          await blockDiscard(tester);
          final before = bridge.log.where((c) => c == 'activeShare').length;

          await endSession(tester);
          await until(
            tester,
            () => confirm.evaluate().isEmpty,
            'the sheet to close',
          );
          await elapse(tester);

          expect(sent(), isEmpty);
          expect(
            find.text(
              'The account changed, so the shared items were not added.',
            ),
            findsOneWidget,
          );
          expect(find.textContaining('removed'), findsNothing);
          // The copies that could not be deleted are still there, and nothing says otherwise.
          expect(
            await tester.runAsync(
              () async =>
                  stagingOf(alex)
                      .listSync(recursive: true)
                      .any((e) => e.path.endsWith('/inner/f')),
            ),
            isTrue,
          );
          // The flow is free: a share that arrives later is looked at again.
          bindingGone = false;
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
          await tester.pump();
          await elapse(tester);
          expect(
            bridge.log.where((c) => c == 'activeShare').length,
            greaterThan(before),
          );
        },
      );

      testWidgets(
        'a Cancel that is deleting when the session ends is over at once, and its late result changes nothing',
        (tester) async {
          await arrange(tester);
          await start(tester, armed: setup());
          await openSheet(tester);
          await blockDiscard(tester);

          await tester.tap(dismiss);
          await tester.pump();
          await endSession(tester);
          await until(
            tester,
            () => confirm.evaluate().isEmpty,
            'the sheet to close',
          );
          await elapse(tester);

          expect(confirm, findsNothing);
          expect(find.textContaining("Couldn't remove"), findsNothing);
          expect(sent(), isEmpty);
        },
      );

      testWidgets('closes its own route only, never an unrelated one', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);
        await blockDiscard(tester);
        Navigator.of(tester.element(confirm)).push<void>(
          MaterialPageRoute<void>(
            settings: const RouteSettings(name: 'test.unrelated'),
            builder: (_) => const Scaffold(body: Text('UNRELATED')),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.text('UNRELATED'), findsOneWidget);

        await endSession(tester);
        await elapse(tester);
        await tester.pumpAndSettle();

        expect(find.text('UNRELATED'), findsOneWidget);
        // Taking the unrelated route away shows no sheet under it: the sheet's own route is gone.
        Navigator.of(tester.element(find.text('UNRELATED'))).pop();
        await tester.pumpAndSettle();
        expect(find.text('UNRELATED'), findsNothing);
        expect(confirm, findsNothing);
      });

      testWidgets(
        'a live session keeps the normal Cancel retry after a failed deletion',
        (tester) async {
          await arrange(tester);
          await start(tester, armed: setup());
          await openSheet(tester);
          await blockDiscard(tester);

          await tester.tap(dismiss);
          await until(
            tester,
            () => find.textContaining("Couldn't remove").evaluate().isNotEmpty,
            'the problem to show',
          );
          expect(confirm, findsOneWidget, reason: 'the sheet stays open');

          await unblockDiscard(tester);
          await tester.tap(dismiss);
          await until(
            tester,
            () => confirm.evaluate().isEmpty,
            'the sheet to close',
          );
          expect(sent(), isEmpty);
        },
      );
    });

    group('a session that ends while the app is building', () {
      // The app's root asks for its import as it builds; the binding being gone ends it there.
      Future<void> endInBuild(WidgetTester tester) async {
        bindingGone = true;
        tester
            .element(find.byType(AppRoot, skipOffstage: false))
            .markNeedsBuild();
        await tester.pump();
      }

      testWidgets('closes the sheet after the frame with no framework error', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);

        await endInBuild(tester);
        expect(tester.takeException(), isNull);
        await until(
          tester,
          () => confirm.evaluate().isEmpty,
          'the sheet to close',
        );
        await elapse(tester);

        expect(tester.takeException(), isNull);
        expect(sent(), isEmpty);
        expect(find.byType(ImportQueueScreen), findsNothing);
      });

      testWidgets('closes it although the copies cannot be deleted', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);
        await blockDiscard(tester);

        await endInBuild(tester);
        expect(tester.takeException(), isNull);
        await until(
          tester,
          () => confirm.evaluate().isEmpty,
          'the sheet to close',
        );
        await elapse(tester);

        expect(tester.takeException(), isNull);
        expect(find.textContaining("Couldn't remove"), findsNothing);
        expect(sent(), isEmpty);
      });

      testWidgets('removes its own covered route and never the one on top', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);
        Navigator.of(tester.element(confirm)).push<void>(
          MaterialPageRoute<void>(
            settings: const RouteSettings(name: 'test.unrelated'),
            builder: (_) => const Scaffold(body: Text('UNRELATED')),
          ),
        );
        await tester.pumpAndSettle();

        await endInBuild(tester);
        await elapse(tester);
        await tester.pumpAndSettle();

        expect(tester.takeException(), isNull);
        expect(find.text('UNRELATED'), findsOneWidget);
        Navigator.of(tester.element(find.text('UNRELATED'))).pop();
        await tester.pumpAndSettle();
        expect(find.text('UNRELATED'), findsNothing);
        expect(confirm, findsNothing);
      });
    });

    group('items that are not a photo or video', () {
      testWidgets('the sheet says which were left out, apart from the cap', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        bridge
          ..names[1] = 'report.pdf'
          ..leftOut[1] = 'not_media';

        await openSheet(tester, items: 2);

        expect(
          find.text(
            '1 item is not a photo or video and was left out: report.pdf',
          ),
          findsOneWidget,
        );
        expect(confirm, findsOneWidget);
        expect(find.textContaining('over the limit'), findsNothing);
      });

      testWidgets(
        'an item the provider says nothing of is not called a non-photo',
        (tester) async {
          await arrange(tester);
          await start(tester, armed: setup());
          bridge
            ..names[1] = 'mystery'
            ..leftOut[1] = 'type_unknown';

          await openSheet(tester, items: 2);

          expect(
            find.text(
              '1 item could not be identified and was left out: mystery',
            ),
            findsOneWidget,
          );
          expect(find.textContaining('not a photo or video'), findsNothing);
        },
      );
    });

    group('what the platform cut and what could not be copied', () {
      testWidgets(
        'the sheet counts the platform\'s cut with the staging cap\'s',
        (tester) async {
          await arrange(tester);
          await start(
            tester,
            armed: setup(bounds: const StagingBounds(maxItems: 3)),
          );
          bridge
            ..items = 5
            ..declared.addAll({0: 40, 1: 41, 2: 42, 3: 43, 4: 44})
            ..active = const NativeShare(shareId: 1, itemCount: 5, leftOut: 20);
          bridge.controller.add(ShareArrived(bridge.active!));
          await until(tester, () => confirm.evaluate().isNotEmpty, 'the sheet');

          expect(
            find.text(
              '22 more items are over the limit for one share and were left out.',
            ),
            findsOneWidget,
          );
        },
      );

      testWidgets('an item that could not be read or had no room is named', (
        tester,
      ) async {
        await arrange(tester);
        await start(tester, armed: setup());
        bridge
          ..names[1] = 'broken.jpg'
          ..names[2] = 'huge.mov'
          ..onCopy = (index, directory, name) async => switch (index) {
            1 => const NativeUnreadable('denied'),
            2 => const NativeBudgetStop('no_space'),
            _ => null,
          };

        await openSheet(tester, items: 3);

        expect(
          find.text('1 item could not be read and was left out: broken.jpg'),
          findsOneWidget,
        );
        expect(
          find.text('Not enough space on this phone for 1 item: huge.mov'),
          findsOneWidget,
        );
      });
    });

    group('items past the cap', () {
      testWidgets('are counted on the sheet before Add', (tester) async {
        await arrange(tester);
        await start(
          tester,
          armed: setup(bounds: const StagingBounds(maxItems: 3)),
        );

        await openSheet(tester, items: 5);

        expect(
          find.text(
            '2 more items are over the limit for one share and were left out.',
          ),
          findsOneWidget,
        );
        expect(confirm, findsOneWidget);
        expect(find.textContaining('not a photo or video'), findsNothing);
      });

      testWidgets('a share within the cap shows no such notice', (
        tester,
      ) async {
        await arrange(tester);
        await start(
          tester,
          armed: setup(bounds: const StagingBounds(maxItems: 3)),
        );

        await openSheet(tester, items: 3);

        expect(find.textContaining('over the limit'), findsNothing);
      });
    });
  });

  group('failures', () {
    testWidgets(
      'a platform that fails while staging ends the share once and says so',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        bridge.onMarkEligible = () async => throw StateError('platform');

        arrive(2);
        await until(
          tester,
          () => bridge.log.contains('finish'),
          'the share to be ended',
        );
        await elapse(tester);

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(confirm, findsNothing);
        expect(sent(), isEmpty);
      },
    );

    testWidgets(
      'an import that cannot open ends the share once, before Add, and promises only that nothing was sent',
      (tester) async {
        await arrange(tester);
        final broken = ShareImportSetup(
          bridge: bridge,
          photosModuleOn: (_) => true,
          conditions: () async => _wifi,
          freeSpace: (_) async => freeSpace,
          openWriter: (executor, scope, {conditions}) async =>
              throw StateError('disk'),
          watchEvery: const Duration(milliseconds: 10),
        );
        await start(tester, armed: broken);

        arrive(2);
        await until(
          tester,
          () => find
              .text(const EnglishShareWords().failed(confirmed: false))
              .evaluate()
              .isNotEmpty,
          'the failure to be told',
        );

        expect(bridge.log.where((c) => c == 'finish'), hasLength(1));
        expect(bridge.providerCalls, 0);
        expect(sent(), isEmpty);
      },
    );

    test('the words after Add promise nothing about what was sent', () {
      expect(
        const EnglishShareWords().failed(confirmed: false),
        contains('Nothing was sent'),
      );
      expect(
        const EnglishShareWords().failed(confirmed: true),
        isNot(contains('Nothing was sent')),
      );
      expect(
        const EnglishShareWords().failed(confirmed: true),
        contains('Shared photos'),
      );
    });

    testWidgets(
      'the app going away under a run that is waiting on the server ends without hanging',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        final release = wire.upload.hold((s) => s.method == 'PATCH');
        await openSheet(tester, items: 1);
        await addAndWait(tester);
        await until(
          tester,
          () => wire.upload.held?.isCompleted ?? false,
          'the upload to be held on the server',
        );

        final requests = wire.log.length;
        await tester.pumpWidget(const SizedBox());
        await elapse(tester);

        // The upload request is still held on the server: the end of the session waited only the
        // bound for the run and closed the queue anyway.
        var isClosed = false;
        for (var i = 0; i < 80 && !isClosed; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 25)),
          );
          await tester.pump(const Duration(milliseconds: 50));
          isClosed = (await tester.runAsync(() => closed(queues.single)))!;
        }
        expect(isClosed, isTrue);
        release();
        await elapse(tester);
        expect(wire.log.length, requests);
        expect(wire.where('POST', '/api/files/v1/files'), isEmpty);
        expect(tester.takeException(), isNull);
      },
    );
  });

  group('progress at the front (photos-share-import 4.13)', () {
    final tray = find.byKey(const ValueKey('import-tray-row'));

    Future<void> goBack(WidgetTester tester) async {
      await tester.pageBack();
      await tester.pumpAndSettle();
      await elapse(tester);
    }

    testWidgets(
      'after the person leaves the progress screen one row still shows the running share, opens Imports, and goes when the share is cancelled',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester, items: 1);
        final release = wire.upload.holdForTheTest((s) => s.method == 'PATCH');
        await addAndWait(tester);
        await until(
          tester,
          () => wire.upload.held?.isCompleted ?? false,
          'the upload to reach the server',
        );

        await goBack(tester);

        expect(find.byType(ImportQueueScreen), findsNothing);
        expect(tray, findsOneWidget, reason: 'the share is still going up');
        expect(find.text('Uploading'), findsOneWidget);
        expect(find.text('0 of 1 added'), findsOneWidget);

        await tester.tap(tray);
        await tester.pumpAndSettle();
        await elapse(tester);
        expect(find.byType(ImportQueueScreen), findsOneWidget);

        await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
        await until(
          tester,
          () => wire.deletes >= 1,
          'the abort to reach the server',
        );
        release();
        await elapse(tester);
        await goBack(tester);

        expect(tray, findsNothing, reason: 'nothing is open any more');
        expect(find.text('Uploading'), findsNothing);
        expect(tester.takeException(), isNull);
      },
    );

    testWidgets(
      'a share that waits for the network says so and keeps its row',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester);
        conditions = const DeviceConditions(
          network: NetworkState(link: NetworkLink.none),
        );
        await addAndWait(tester);
        await until(
          tester,
          () => find
              .textContaining('Waiting for a connection')
              .evaluate()
              .isNotEmpty,
          'the engine to pause',
        );
        await goBack(tester);

        expect(tray, findsOneWidget);
        expect(find.text('Paused'), findsOneWidget);
        expect(find.text('Waiting for a connection.'), findsOneWidget);
      },
    );

    testWidgets('nothing shows before a share was added', (tester) async {
      await arrange(tester);
      await start(tester, armed: setup());

      expect(tray, findsNothing);
    });
  });

  group('the Library is told of what a backup added', () {
    AppRootState root(WidgetTester tester) =>
        tester.state<AppRootState>(find.byType(AppRoot));

    testWidgets('after a run of the account on screen told of it', (
      tester,
    ) async {
      await arrange(tester);
      await start(tester, armed: setup());
      final account = alex.record.accountKey;

      await tester.runAsync(() async {
        tellingBackupNews(null, account)(_oneDone);
        await Future<void>.delayed(const Duration(milliseconds: 50));
      });
      await tester.pump(NewPhotosPacer.settle);

      expect(root(tester).newPhotosRequests, 1);
    });

    testWidgets('not after a run of another account', (tester) async {
      await arrange(tester);
      await start(tester, armed: setup());

      await tester.runAsync(() async {
        tellingBackupNews(null, 'another')(_oneDone);
        await Future<void>.delayed(const Duration(milliseconds: 50));
      });
      await tester.pump(NewPhotosPacer.late);

      expect(root(tester).newPhotosRequests, 0);
    });
  });

  group('the Library looks again when a share has changed it (4.14)', () {
    AppRootState root(WidgetTester tester) =>
        tester.state<AppRootState>(find.byType(AppRoot));

    testWidgets(
      'what the engine says about the library makes the Library look again, once per telling',
      (tester) async {
        await arrange(tester);
        await start(tester, armed: setup());
        await openSheet(tester, items: 1);
        wire.upload.holdForTheTest((s) => s.method == 'PATCH');
        await addAndWait(tester);
        final engine = root(tester).shareEngine;
        expect(engine, isNotNull, reason: 'the share made the import');
        final before = root(tester).newPhotosRequests;

        engine!.tellLibraryForTest('b1');
        await tester.pump();

        expect(root(tester).newPhotosRequests, before + 1);
        engine.tellLibraryForTest('b1');
        await tester.pump();
        expect(root(tester).newPhotosRequests, before + 2);
      },
    );

    testWidgets('nothing looks again before a share was added', (tester) async {
      await arrange(tester);
      await start(tester, armed: setup());

      expect(root(tester).shareEngine, isNull);
      expect(root(tester).newPhotosRequests, 0);
    });

    testWidgets('after the import ended, a late telling changes nothing', (
      tester,
    ) async {
      await arrange(tester);
      await start(tester, armed: setup());
      await openSheet(tester, items: 1);
      wire.upload.holdForTheTest((s) => s.method == 'PATCH');
      await addAndWait(tester);
      final engine = root(tester).shareEngine!;
      final before = root(tester).newPhotosRequests;

      bindingGone = true;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump();
      await elapse(tester);
      engine.tellLibraryForTest('b1');
      await tester.pump();

      expect(root(tester).newPhotosRequests, before);
      expect(tester.takeException(), isNull);
    });
  });
}
