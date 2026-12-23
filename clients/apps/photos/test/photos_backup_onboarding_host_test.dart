// The onboarding of one account, composed (mobile-apps 17.1): the real widget over the real
// ports, the real registrar, the real run start and the first-run launcher, with a synthetic
// library, a real ledger file in a temporary folder and the Files fake (every photo is already
// claimed there, so nothing is uploaded). The waits that matter are held by the test: the
// preparation of the run, and the link request of the first photo. No platform, no prompt, no
// device.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/foreground_backup.dart' show backupLockFile;
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_onboarding_host.dart';
import 'package:photos/photos_backup_onboarding_library.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'backup/support/fake_files_server.dart';
import 'support/app_fixture.dart' show FakeSecrets, settleOrFail;
import 'support/onboarding_library_fakes.dart'
    show HeldLocation, HeldRequester, HeldSettings;

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';

final _skip = find.byKey(const ValueKey('photos-backup-onboarding-skip'));
final _formSkip = find.byKey(const ValueKey('photos-backup-setup-skip'));
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));
final _fromAll = find.byKey(const ValueKey('photos-backup-setup-from-all'));
final _videos = find.text('Include videos');
final _startAgain = find.byKey(
  const ValueKey('photos-backup-onboarding-start-again'),
);
final _failedSetUp = find.textContaining('could not be set up');
final _failedStart = find.textContaining('first backup did not start');
final _widenedStart = find.textContaining('changed before its first backup');

Uint8List _bytes(String localId) => Uint8List.fromList([
  for (var i = 0; i < 12; i++)
    (localId.codeUnits.fold(i, (a, b) => a * 31 + b)) % 251,
]);

String _hashOf(String localId) =>
    (Blake3Hasher()..update(_bytes(localId))).finalizeHex();

LibraryAsset _asset(String id, LibraryKind kind, DateTime at) => LibraryAsset(
  localId: id,
  kind: kind,
  originalName: kind == LibraryKind.photo ? '$id.jpg' : '$id.mp4',
  modifiedAt: at,
  takenAt: at,
);

/// A library with bytes, that counts what is asked of it.
final class _Library implements LibrarySource {
  _Library(this.items);

  List<LibraryAsset> items;
  LibraryAccess level = LibraryAccess.full;
  var enumerations = 0;
  final opened = <String>[];

  @override
  Future<LibraryAccess> access() async => level;

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    yield* Stream.fromIterable(items);
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened.add(localId);
    return Stream.value(_bytes(localId));
  }
}

final class _Space implements StagingSpaceBridge {
  @override
  Future<int> freeBytes(String path) async => 100 << 30;
}

/// Counts the closes of a ledger database.
final class _Closes extends QueryInterceptor {
  var closes = 0;

  @override
  Future<void> close(QueryExecutor inner) {
    closes++;
    return super.close(inner);
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory locks;
  late AccountDirectories directories;
  late Directory durable;
  late AccountScope scope;
  late AccountSession session;
  late FakeFilesServer files;
  late FakeUploadServer uploads;
  late List<http.BaseRequest> requests;
  late http.Client network;
  late _Library source;
  late HeldLocation location;
  late HeldRequester requester;
  late HeldSettings settings;
  late List<BackupOnboardingOutcome> finished;
  late List<RunProgress> progress;
  late PhotosBackupOnboardingHost host;
  final ledgers = <_Closes>[];
  var current = true;
  var sessionEnd = Completer<void>();
  AccountScope? signedIn;
  String? household;
  // The next preparation waits here once its ledger is open.
  Completer<void>? holdPreparing;
  Completer<void>? preparing;
  // The first link request waits here.
  Completer<void>? holdLink;
  Completer<void>? linkReached;
  late DateTime now;

  Future<AccountSession> sessionFor() async {
    final manager = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: _account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await manager.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(subject: _account, sessionId: 'session-1'),
      server: _origin,
    );
    return AccountSession(
      record: AccountRecord(
        server: _origin,
        accountId: _account,
        household: _household,
      ),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: manager,
    );
  }

  PhotosBackupOnboardingHost makeHost({
    Future<String?> Function()? currentHousehold,
  }) => PhotosBackupOnboardingHost(
    session: session,
    directories: directories,
    library: PhotosBackupOnboardingLibrary(
      access: BackupAccessFlow(
        source: source,
        location: location,
        requester: requester,
      ),
      source: source,
      settings: settings,
      currentScope: () => signedIn,
    ),
    source: source,
    conditions: () async =>
        const DeviceConditions(network: NetworkState(link: NetworkLink.wifi)),
    isCurrent: () => current,
    sessionEnded: sessionEnd.future,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    uploadClient: network,
    currentHousehold: currentHousehold ?? () async => household,
    observer: progress.add,
    openLedger: (file, scope) async {
      final counting = _Closes();
      ledgers.add(counting);
      final ledger = await BackupLedger.open(
        NativeDatabase(file).interceptWith(counting),
        scope,
      );
      final hold = holdPreparing;
      if (hold != null) {
        holdPreparing = null;
        preparing!.complete();
        await hold.future;
      }
      return ledger;
    },
    stagingSpace: _Space(),
    sleep: (_) async {},
  );

  Future<void> waitFor(WidgetTester tester, Finder finder, String what) =>
      settleOrFail(
        tester,
        done: () => finder.evaluate().isNotEmpty,
        what: what,
      );

  Future<void> show(WidgetTester tester, {required Finder until}) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosBackupOnboarding(
            scope: scope,
            ports: host.ports,
            onFinished: finished.add,
          ),
        ),
      ),
    );
    await waitFor(tester, until, 'the first screen');
  }

  Future<void> submit(WidgetTester tester) async {
    await tester.tap(_submit);
    await tester.pump();
  }

  Future<void> finish(WidgetTester tester) => settleOrFail(
    tester,
    done: () => finished.isNotEmpty,
    what: 'the flow to finish',
  );

  void expectLedgersClosedOnce() {
    for (final ledger in ledgers) {
      expect(ledger.closes, 1, reason: 'every opened ledger closed once');
    }
  }

  Future<void> shut(WidgetTester tester) async {
    final closing = host.close();
    await tester.pump(const Duration(seconds: 1));
    await tester.runAsync(() => closing);
  }

  /// Closes the host the way the app would when the account goes: the run and its ledger.
  Future<void> closeHost(WidgetTester tester) async {
    await shut(tester);
    expect(host.launcher.running, isFalse);
    expectLedgersClosedOnce();
  }

  void hostTest(String name, Future<void> Function(WidgetTester) body) =>
      testWidgets(name, (tester) async {
        await body(tester);
        await closeHost(tester);
      });

  Future<void> runEnds(WidgetTester tester) => settleOrFail(
    tester,
    done: () {
      final phase = host.launcher.state.phase;
      return phase == FirstRunPhase.ended || phase == FirstRunPhase.failed;
    },
    what: 'the run to end',
  );

  Future<List<DeviceRow>> devicesOnDisk(WidgetTester tester) async =>
      (await tester.runAsync(() async {
        final ledger = await openExistingBackupLedger(
          File('${durable.path}/$backupLedgerFileName'),
          scope,
        );
        try {
          return await ledger.devices();
        } finally {
          await ledger.close();
        }
      }))!;

  bool nothingOnDisk() =>
      !Directory(directories.directoryFor(_origin, _account).path).existsSync();

  List<String> filed() => [
    for (final n in files.nodes.values)
      if (n.kind == 'file' && n.live) n.name,
  ]..sort();

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('host');
    locks = Directory('${dir.path}/locks')..createSync();
    directories = AccountDirectories(Directory('${dir.path}/app'));
    durable = directories.durableFor(_origin, _account);
    scope = backupScopeFor(_origin, _account);
    session = await sessionFor();
    files = FakeFilesServer();
    uploads = FakeUploadServer();
    requests = [];
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      final path = request.url.path;
      final target =
          path.startsWith('/api/files/') ||
              path == '/api/v1/shares' ||
              path == '/api/v1/share-links'
          ? files.client
          : uploads.client;
      return target.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = await body.toBytes(),
      );
    });
    now = DateTime.now();
    source = _Library([
      _asset('old', LibraryKind.photo, now.subtract(const Duration(days: 60))),
      _asset('new', LibraryKind.photo, now),
      _asset('clip', LibraryKind.video, now),
    ]);
    for (final id in ['old', 'new', 'clip']) {
      files.claimed.add(_hashOf(id));
      uploads.present.add(_hashOf(id));
    }
    holdLink = null;
    files.before = (request) async {
      final hold = holdLink;
      if (hold != null && request.body?['blob'] != null) {
        if (!linkReached!.isCompleted) linkReached!.complete();
        await hold.future;
      }
    };
    location = HeldLocation();
    requester = HeldRequester(() => source.level = LibraryAccess.full);
    settings = HeldSettings();
    signedIn = scope;
    household = _household;
    current = true;
    sessionEnd = Completer<void>();
    holdPreparing = null;
    finished = [];
    progress = [];
    ledgers.clear();
    host = makeHost();
  });
  tearDown(() async {
    unawaited(host.close());
    await dir.delete(recursive: true);
  });

  test('building the host touches nothing', () {
    host.ports;

    expect(source.enumerations, 0);
    expect(requests, isEmpty);
    expect(nothingOnDisk(), isTrue);
    expect(ledgers, isEmpty);
    expect(host.launcher.state.phase, FirstRunPhase.idle);
  });

  hostTest('registration, then an accepted run that does not hold the flow: '
      'progress and a terminal result', (tester) async {
    holdLink = Completer<void>();
    linkReached = Completer<void>();
    await show(tester, until: _submit);
    await tester.tap(
      find.byKey(const ValueKey('photos-backup-setup-from-today')),
    );
    await tester.pump();
    await submit(tester);
    await finish(tester);

    expect(finished, [BackupOnboardingOutcome.setUp]);
    expect(host.launcher.running, isTrue, reason: 'the run goes on');
    expect((await devicesOnDisk(tester)).single.name, 'Android device');
    await settleOrFail(
      tester,
      done: () => linkReached!.isCompleted,
      what: 'the run to reach Files',
    );
    expect(filed(), isEmpty, reason: 'the flow did not wait for the upload');
    expect(progress, isNotEmpty);

    holdLink!.complete();
    await runEnds(tester);

    final result = host.launcher.state.result as RunEnded;
    expect(
      (result.uploaded, result.stopReason),
      (2, null),
      reason: 'today\'s photo and video; the old photo is before the start day',
    );
    expect(filed(), ['clip.mp4', 'new.jpg']);
    expect(source.opened.toSet(), {'new', 'clip'});
    expect(progress.last.isFinal, isTrue);
    expect(host.launcher.state.progress, progress.last);
    expectLedgersClosedOnce();
    for (final r in requests) {
      expect(r.headers['authorization'], 'Bearer active-token');
    }
  });

  hostTest('the confirmed policy and start day are what the run uses', (
    tester,
  ) async {
    await show(tester, until: _submit);
    await tester.tap(_videos);
    await tester.tap(_fromAll);
    await tester.pump();

    await submit(tester);
    await finish(tester);
    await runEnds(tester);

    final setup = (await tester.runAsync(
      () => readBackupSetup(durable, scope),
    ))!;
    expect(setup.policy.includeVideos, isFalse);
    expect(setup.since, isNull);
    final result = host.launcher.state.result as RunEnded;
    expect(result.uploaded, 2);
    expect(filed(), ['new.jpg', 'old.jpg']);
    expect(source.opened.toSet(), {'new', 'old'}, reason: 'no video was read');
    expectLedgersClosedOnce();
  });

  group('access that grows while the run is being prepared', () {
    hostTest('refuses the launch, keeps the device and starts only when '
        'the person starts it knowing, without registering twice', (
      tester,
    ) async {
      source.level = LibraryAccess.limited;
      await show(tester, until: _submit);
      await tester.tap(_fromAll);
      await tester.pump();
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;

      await submit(tester);
      await settleOrFail(
        tester,
        done: () => preparing!.isCompleted,
        what: 'the preparation to be held',
      );
      expect(host.launcher.state.phase, FirstRunPhase.preparing);
      source.level = LibraryAccess.full; // everything became readable meanwhile
      release.complete();
      await waitFor(tester, _widenedStart, 'the registered state');

      expect(find.textContaining('all photos and videos'), findsOneWidget);
      expect(finished, isEmpty);
      expect(host.launcher.state.phase, FirstRunPhase.failed);
      expect(host.launcher.state.error, isA<OnboardingAccessBroadened>());
      expect(source.opened, isEmpty, reason: 'no run read the library');
      expect(filed(), isEmpty);
      expect(progress, isEmpty);
      expectLedgersClosedOnce();
      expect(ledgers, hasLength(1));
      expect(await devicesOnDisk(tester), hasLength(1));
      final folders = files.nodes.values.where(
        (n) => n.kind == 'folder' && n.name == 'Android device' && n.live,
      );
      expect(folders, hasLength(1));

      await tester.tap(_startAgain);
      await tester.pump();
      await finish(tester);
      await runEnds(tester);

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect((host.launcher.state.result as RunEnded).uploaded, 3);
      expect(await devicesOnDisk(tester), hasLength(1));
      expect(
        files.nodes.values.where(
          (n) => n.kind == 'folder' && n.name == 'Android device' && n.live,
        ),
        hasLength(1),
        reason: 'registered once',
      );
      expect(
        files.seen.where((r) => r.body?['blob'] != null),
        hasLength(3),
        reason: 'the run linked its three items, once',
      );
      expectLedgersClosedOnce();
      expect(ledgers, hasLength(2));
    });
  });

  group('a refused preparation', () {
    hostTest('is retried from the registered state without a second '
        'registration', (tester) async {
      var asks = 0;
      // The household can be told while registering, not when the run is prepared.
      await shut(tester);
      host = makeHost(
        currentHousehold: () async => ++asks <= 1 ? _household : null,
      );
      await show(tester, until: _submit);

      await submit(tester);
      await waitFor(tester, _failedStart, 'the registered state');

      expect(host.launcher.state.error, isA<BackupRunRefused>());
      expect(await devicesOnDisk(tester), hasLength(1));
      expect(source.opened, isEmpty);
      expect(finished, isEmpty);
      expect(ledgers, isEmpty, reason: 'refused before the ledger was opened');

      asks = 0; // the household can be told again
      await tester.tap(_startAgain);
      await tester.pump();
      await finish(tester);
      await runEnds(tester);

      expect(finished, [BackupOnboardingOutcome.setUp]);
      expect(await devicesOnDisk(tester), hasLength(1));
      expect(host.launcher.state.result, isA<RunEnded>());
      expectLedgersClosedOnce();
    });
  });

  group('the session ends', () {
    hostTest('while the run is being prepared: nothing starts, the ledger '
        'is released and the retry is refused too', (tester) async {
      await show(tester, until: _submit);
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;

      await submit(tester);
      await settleOrFail(
        tester,
        done: () => preparing!.isCompleted,
        what: 'the preparation to be held',
      );
      current = false;
      sessionEnd.complete();
      release.complete();
      await waitFor(tester, _failedStart, 'the registered state');

      expect(host.launcher.state.phase, FirstRunPhase.failed);
      expect(source.opened, isEmpty);
      expect(filed(), isEmpty);
      expect(finished, isEmpty);
      expectLedgersClosedOnce();
      expect(await devicesOnDisk(tester), hasLength(1));

      await tester.tap(_startAgain);
      await tester.pump();
      await waitFor(tester, _failedStart, 'the refused retry');
      expect(source.opened, isEmpty);
      expect(ledgers, hasLength(1), reason: 'nothing was prepared again');
    });

    hostTest('before the form is submitted: nothing is registered', (
      tester,
    ) async {
      await show(tester, until: _submit);

      current = false;
      await submit(tester);
      await waitFor(tester, _failedSetUp, 'the failed submit');

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(ledgers, isEmpty);
      expect(host.launcher.state.phase, FirstRunPhase.idle);
    });
  });

  group('the host guards its account and its life', () {
    BackupOnboardingSubmission submission(AccountScope of) =>
        BackupOnboardingSubmission(
          scope: of,
          choice: const BackupSetupChoice(
            deviceName: 'Pixel 8',
            policy: BackupPolicy(),
            since: null,
          ),
          access: const BackupAccess(media: LibraryAccess.full, location: true),
        );

    test('a registration for another account is refused', () async {
      final other = backupScopeFor(_origin, 'stube:identity:account:sam');
      signedIn = other;

      await expectLater(
        host.ports.registerDevice(submission(other)),
        throwsA(isA<BackupRegistrationFailure>()),
      );

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
    });

    test('a start for another account is refused', () async {
      final other = backupScopeFor(_origin, 'stube:identity:account:sam');
      signedIn = other;

      await expectLater(
        host.ports.startFirstRun(submission(other)),
        throwsA(
          isA<FirstRunRefused>().having(
            (e) => e.reason,
            'reason',
            FirstRunRefusal.otherAccount,
          ),
        ),
      );

      expect(ledgers, isEmpty);
      expect(requests, isEmpty);
    });

    test('a closed host registers and starts nothing', () async {
      await host.close();

      await expectLater(
        host.ports.registerDevice(submission(scope)),
        throwsA(isA<BackupRegistrationFailure>()),
      );
      await expectLater(
        host.ports.startFirstRun(submission(scope)),
        throwsA(isA<FirstRunRefused>()),
      );

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(ledgers, isEmpty);
    });

    test('closing while the registration waits for the household stops it '
        'before disk and network, the session still current', () async {
      final asked = Completer<void>();
      final answer = Completer<String?>();
      host = makeHost(
        currentHousehold: () {
          asked.complete();
          return answer.future;
        },
      );
      final registering = host.ports.registerDevice(submission(scope));
      final failure = expectLater(
        registering,
        throwsA(
          isA<BackupRegistrationFailure>().having(
            (e) => e.problem,
            'problem',
            BackupRegistrationProblem.sessionEnded,
          ),
        ),
      );
      await asked.future;
      expect(current, isTrue, reason: 'the session itself is still current');

      await host.close();
      answer.complete(_household);
      await failure;

      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(ledgers, isEmpty);
      expect(host.launcher.state.phase, FirstRunPhase.idle);
    });

    test('closing while a Files call is held stops the registration there: '
        'no later request, no first run, the setup recoverable and the lock '
        'free', () async {
      final reached = Completer<void>();
      final release = Completer<void>();
      var held = false;
      files.before = (request) async {
        if (held) return;
        held = true;
        reached.complete();
        await release.future;
      };
      final registering = host.ports.registerDevice(submission(scope));
      final failure = expectLater(
        registering,
        throwsA(
          isA<BackupRegistrationFailure>().having(
            (e) => e.problem,
            'problem',
            BackupRegistrationProblem.sessionEnded,
          ),
        ),
      );
      await reached.future;
      final sent = requests.length;
      expect(current, isTrue);

      await host.close();
      release.complete();
      await failure;
      await pumpEventQueue();

      expect(
        [for (final r in requests) '${r.method} ${r.url.path}'],
        hasLength(sent),
        reason: 'nothing after the held call',
      );
      expect(ledgers, isEmpty, reason: 'no run was prepared');
      expect(host.launcher.state.phase, FirstRunPhase.idle);
      final record = (await readBackupSetup(durable, scope))!;
      expect(record.state, BackupSetupState.pending);
      final lock = await BackupRun.tryStart(backupLockFile(durable));
      expect(lock, isNotNull, reason: 'the registration released its lock');
      await lock!.finish();

      // The setup the close interrupted is continued by the next host, once.
      host = makeHost();
      files.before = null;
      await host.ports.registerDevice(submission(scope));

      final setup = (await readBackupSetup(durable, scope))!;
      expect(setup.state, BackupSetupState.complete);
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      try {
        expect(await ledger.devices(), hasLength(1));
      } finally {
        await ledger.close();
      }
      expect(files.folderAt('Photos/Pixel 8'), isNotNull);
    });

    test('closing the host stops the run and releases its ledger', () async {
      await host.ports.registerDevice(submission(scope));
      holdLink = Completer<void>();
      linkReached = Completer<void>();
      await host.ports.startFirstRun(submission(scope));
      await linkReached!.future;
      expect(host.launcher.running, isTrue);

      final closing = host.close();
      holdLink!.complete();
      await closing;

      expect((host.launcher.state.result as RunEnded).stopReason, 'cancelled');
      expectLedgersClosedOnce();
      expect(ledgers, hasLength(1));
    });
  });

  group('skipping', () {
    hostTest('from the form does no work at all', (tester) async {
      await show(tester, until: _formSkip);
      final counted = source.enumerations;

      await tester.tap(_formSkip);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(source.enumerations, counted, reason: 'nothing more was scanned');
      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(ledgers, isEmpty);
      expect(source.opened, isEmpty);
      expect(host.launcher.state.phase, FirstRunPhase.idle);
      expect(requester.requests, 0);
    });

    hostTest('before being asked does no work at all', (tester) async {
      source.level = LibraryAccess.notDetermined;
      await show(tester, until: _skip);

      await tester.tap(_skip);
      await tester.pump();

      expect(finished, [BackupOnboardingOutcome.skipped]);
      expect(source.enumerations, 0);
      expect(requests, isEmpty);
      expect(nothingOnDisk(), isTrue);
      expect(requester.requests, 0);
      expect(host.launcher.state.phase, FirstRunPhase.idle);
    });
  });
}
