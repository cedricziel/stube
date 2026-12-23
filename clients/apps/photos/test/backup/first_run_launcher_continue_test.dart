// The first-run lifecycle for a confirmed Continue (mobile-apps 17.2): `launchContinue` takes the
// actual `BackupContinueSubmission`, prepares through an explicit continued callback, asks the
// required check about that very submission, and shares the single-flight lifecycle of the
// ordinary launch: no concurrent bypass, no silent switch, a session, cancel or close checked
// across every await and the prepared ledger closed once. Real session, real ledger file, real
// registration of a pending Continue; the servers are fakes and every wait is held by the test.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/first_run_launcher.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
final _t0 = DateTime.utc(2026, 3, 1);
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));

Uint8List _bytes(int n) => Uint8List.fromList([
  n >> 8 & 255,
  n & 255,
  for (var i = 2; i < 10; i++) (n * 7 + i) % 251,
]);

LibraryAsset _photo(int n) => LibraryAsset(
  localId: 'p$n',
  kind: LibraryKind.photo,
  originalName: 'IMG_$n.jpg',
  modifiedAt: _t0.add(Duration(days: n)),
  takenAt: _t0.add(Duration(days: n)),
);

final class _Library implements LibrarySource {
  var assetList = <LibraryAsset>[];
  var enumerations = 0;

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    yield* Stream.fromIterable(assetList);
  }

  @override
  Stream<List<int>> open(String localId, String resource) =>
      Stream.value(_bytes(int.parse(localId.substring(1))));
}

final class _Space implements StagingSpaceBridge {
  @override
  Future<int> freeBytes(String path) async => 100 << 30;
}

/// Counts the reads of the device table and the closes of the database, and can replace what
/// the [replaceRead]th read answers.
final class _DevicesGate extends QueryInterceptor {
  var reads = 0;
  var closes = 0;
  int? replaceRead;

  @override
  Future<void> close(QueryExecutor inner) {
    closes++;
    return super.close(inner);
  }

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    if (statement.contains('FROM "device"')) reads++;
    final real = await super.runSelect(executor, statement, args);
    if (statement.contains('FROM "device"') && reads == replaceRead) {
      return const [];
    }
    return real;
  }
}

/// What a caller's check throws to stop a launch.
final class _AccessGrew implements Exception {}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory locks;
  late AccountDirectories directories;
  late AccountScope scope;
  late AccountSession session;
  late FakeFilesServer files;
  late FakeUploadServer uploads;
  late List<http.BaseRequest> requests;
  late http.Client network;
  late _Library library;
  var current = true;
  var sessionEnd = Completer<void>();
  String? household = _household;
  var ids = 0;
  final gates = <_DevicesGate>[];
  final launchers = <FirstRunLauncher>[];
  late BackupOnboardingSubmission sub;
  late BackupContinueSubmission cont;

  // The Nth device read of the next opened ledger is answered with no rows.
  int? replaceNextRead;
  // The next preparation waits here once its ledger is open.
  Completer<void>? holdPreparing;
  Completer<void>? preparing;
  // The next upload request waits here.
  Completer<void>? holdUpload;
  Completer<void>? uploadReached;

  Future<BackupLedger> countingOpen(File file, AccountScope scope) async {
    final gate = _DevicesGate()..replaceRead = replaceNextRead;
    replaceNextRead = null;
    gates.add(gate);
    final ledger = await BackupLedger.open(
      NativeDatabase(file).interceptWith(gate),
      scope,
    );
    final hold = holdPreparing;
    if (hold != null) {
      holdPreparing = null;
      preparing!.complete();
      await hold.future;
    }
    return ledger;
  }

  Future<AccountSession> sessionFor() async {
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: _account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-active-token',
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
      tokens: tokens,
    );
  }

  late FakeNode annaFolder;

  /// A pending Continue of the folder `Photos/Anna`, which already holds `p1`, made by the real
  /// registration.
  Future<void> continueIt() async {
    final photos = files.addFolder('Photos', parent: files.root.id);
    annaFolder = files.addFolder('Anna', parent: photos.id);
    files.addFile(
      'Server 1.jpg',
      (Blake3Hasher()..update(_bytes(1))).finalizeHex(),
      parent: annaFolder.id,
    );
    await BackupRegistrar(
      session: session,
      directories: directories,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      httpClient: network,
      currentHousehold: () async => _household,
      newDeviceId: () => 'dev-${++ids}',
      clock: () => _t0,
      temporaryToken: () => '0123456789abcdef',
    ).prepareContinue(
      BackupContinueRequest(
        scope: scope,
        folder: ExistingDeviceFolder(id: annaFolder.id, name: 'Anna'),
        policy: const BackupPolicy(),
        since: null,
        access: const BackupAccess(media: LibraryAccess.full, location: true),
      ),
    );
    requests.clear();
  }

  BackupRunStart starter() => BackupRunStart(
    session: session,
    directories: directories,
    source: library,
    conditions: () async => _wifi,
    isCurrent: () => current,
    sessionEnded: sessionEnd.future,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    uploadClient: network,
    currentHousehold: () async => household,
    openLedger: countingOpen,
    stagingSpace: _Space(),
    clock: () => DateTime.utc(2026, 4, 1),
    sleep: (_) async {},
  );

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

  BackupContinueSubmission continueOf(
    AccountScope of, {
    BackupAccess access = const BackupAccess(
      media: LibraryAccess.full,
      location: true,
    ),
  }) => BackupContinueSubmission(
    scope: of,
    folder: ExistingDeviceFolder(id: annaFolder.id, name: 'Anna'),
    choice: const BackupSetupChoice(
      deviceName: 'Anna',
      policy: BackupPolicy(),
      since: null,
    ),
    access: access,
  );

  final preparedFor = <BackupContinueSubmission>[];
  final checkedFor = <BackupContinueSubmission>[];
  var ordinaryChecks = 0;
  var ordinaryPrepares = 0;

  FirstRunLauncher launcher({
    Future<PreparedBackup> Function(BackupContinueSubmission)? prepareContinue,
    Future<void> Function(BackupContinueSubmission)? beforeContinue,
    Future<PreparedBackup> Function()? prepare,
    bool configured = true,
    bool Function()? isCurrent,
    Future<void>? sessionEnded,
    RunObserver? observer,
  }) {
    final starting = starter();
    final made = FirstRunLauncher(
      scope: scope,
      prepare: () {
        ordinaryPrepares++;
        return (prepare ?? starting.prepare)();
      },
      beforeStart: (_) async => ordinaryChecks++,
      prepareContinue: configured
          ? (s) {
              preparedFor.add(s);
              return (prepareContinue ?? (_) => starting.prepareContinuing())(
                s,
              );
            }
          : null,
      beforeContinue: configured
          ? (s) async {
              checkedFor.add(s);
              await beforeContinue?.call(s);
            }
          : null,
      isCurrent: isCurrent ?? () => current,
      sessionEnded: sessionEnded ?? sessionEnd.future,
      observer: observer,
    );
    launchers.add(made);
    addTearDown(made.close);
    return made;
  }

  Future<Object> failureOf(Future<void> Function() action) async {
    try {
      await action();
    } on Object catch (e) {
      return e;
    }
    fail('expected the launch to be refused');
  }

  /// Holds the next request that links content to Files (the upload of a photo the server
  /// already holds) until the returned completer is completed.
  Completer<void> holdTheUpload() {
    holdUpload = Completer<void>();
    uploadReached = Completer<void>();
    files.before = (request) async {
      final hold = holdUpload;
      if (hold != null && request.body?['blob'] != null) {
        if (!uploadReached!.isCompleted) uploadReached!.complete();
        await hold.future;
      }
    };
    return holdUpload!;
  }

  void expectNothingLeaked() {
    for (final gate in gates) {
      expect(
        gate.closes,
        1,
        reason: 'every ledger that was opened closed once',
      );
    }
  }

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('first-run-continue');
    locks = Directory('${dir.path}/locks')..createSync();
    directories = AccountDirectories(Directory('${dir.path}/app'));
    scope = backupScopeFor(_origin, _account);
    session = await sessionFor();
    files = FakeFilesServer();
    uploads = FakeUploadServer();
    requests = [];
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      final path = request.url.path;
      if (path == '/api/v1/me/households') {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'items': [
                  if (household != null)
                    {
                      'id': household,
                      'name': 'Home',
                      'role': 'member',
                      'current': true,
                    },
                ],
                'next_cursor': null,
              }),
            ),
          ),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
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
    library = _Library();
    current = true;
    sessionEnd = Completer<void>();
    household = _household;
    ids = 0;
    preparedFor.clear();
    checkedFor.clear();
    ordinaryChecks = 0;
    ordinaryPrepares = 0;
    gates.clear();
    launchers.clear();
    replaceNextRead = null;
    holdPreparing = null;
    holdUpload = null;
    for (var n = 1; n < 10; n++) {
      files.claimed.add((Blake3Hasher()..update(_bytes(n))).finalizeHex());
    }
    await continueIt();
    sub = submission(scope);
    cont = continueOf(scope);
  });
  tearDown(() => dir.delete(recursive: true));

  File recordFile() => File(
    '${directories.durableFor(_origin, _account).path}/backup-setup.json',
  );

  group('an accepted continued launch', () {
    test('runs_the_continued_preparation_for_the_actual_submission', () async {
      library.assetList = [_photo(2), _photo(1)];
      final record = recordFile().readAsStringSync();
      final release = holdTheUpload();
      final first = launcher();

      await first.launchContinue(cont);
      await uploadReached!.future;

      expect(first.state.phase, FirstRunPhase.running);
      expect(preparedFor, [same(cont)], reason: 'the very submission');
      expect(checkedFor, [same(cont)]);
      expect((ordinaryPrepares, ordinaryChecks), (0, 0));
      expect(gates.single.closes, 0, reason: 'the run holds the ledger open');

      release.complete();
      await first.settled;

      final result = first.state.result as RunEnded;
      expect(
        (first.state.phase, result.uploaded, result.alreadyBackedUp),
        (FirstRunPhase.ended, 1, 1),
      );
      expect([for (final n in files.filesIn(annaFolder.id)) n.name]..sort(), [
        'IMG_2.jpg',
        'Server 1.jpg',
      ]);
      expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
      expect(recordFile().readAsStringSync(), record, reason: 'still pending');
      expectNothingLeaked();
    });

    test('the_ordinary_launch_never_uses_the_continued_callbacks', () async {
      final first = launcher();

      final refused = await failureOf(() => first.launch(sub));

      expect(refused, isA<BackupRunRefused>(), reason: 'a pending setup');
      expect(ordinaryPrepares, 1);
      expect(preparedFor, isEmpty);
      expect(checkedFor, isEmpty);
      expectNothingLeaked();
    });

    test('a_continued_launch_never_uses_the_ordinary_ones', () async {
      library.assetList = [_photo(1)];
      final first = launcher();

      await first.launchContinue(cont);
      await first.settled;

      expect((ordinaryPrepares, ordinaryChecks), (0, 0));
      expectNothingLeaked();
    });

    test('every_state_change_is_published_in_order', () async {
      library.assetList = [_photo(1)];
      final first = launcher();
      final phases = <FirstRunPhase>[];
      final sub1 = first.states.listen((s) => phases.add(s.phase));
      addTearDown(sub1.cancel);

      await first.launchContinue(cont);
      await first.settled;

      expect(phases.first, FirstRunPhase.preparing);
      expect(phases[1], FirstRunPhase.running);
      expect(phases.last, FirstRunPhase.ended);
    });

    test('the_run_can_be_cancelled_and_ends_as_cancelled', () async {
      library.assetList = [_photo(2)];
      final release = holdTheUpload();
      final first = launcher();
      await first.launchContinue(cont);
      await uploadReached!.future;

      first.cancel();
      release.complete();
      await first.settled;

      expect((first.state.result as RunEnded).stopReason, 'cancelled');
      expectNothingLeaked();
    });

    test('closing_stops_the_run_and_refuses_later_launches', () async {
      library.assetList = [_photo(2)];
      final release = holdTheUpload();
      final first = launcher();
      await first.launchContinue(cont);
      await uploadReached!.future;

      final closing = first.close();
      release.complete();
      await closing;
      final later = await failureOf(() => first.launchContinue(cont));

      expect((later as FirstRunRefused).reason, FirstRunRefusal.closed);
      expectNothingLeaked();
    });

    test('a_finished_run_leaves_room_for_the_next_launch', () async {
      library.assetList = [_photo(1)];
      final first = launcher();
      await first.launchContinue(cont);
      await first.settled;

      await first.launchContinue(cont);
      await first.settled;

      expect(preparedFor, hasLength(2), reason: 'a new preparation');
      expect(gates, hasLength(2));
      expectNothingLeaked();
    });
  });

  group('what is configured', () {
    test(
      'a_launcher_without_continued_callbacks_refuses_and_starts_nothing',
      () async {
        final first = launcher(configured: false);

        final refused = await failureOf(() => first.launchContinue(cont));

        expect(
          (refused as FirstRunRefused).reason,
          FirstRunRefusal.continueUnavailable,
        );
        expect(first.state.phase, FirstRunPhase.idle);
        expect(ordinaryPrepares, 0);
        expect(requests, isEmpty);
      },
    );

    test('the_two_callbacks_come_together', () {
      FirstRunLauncher build({bool prepare = false, bool check = false}) =>
          FirstRunLauncher(
            scope: scope,
            prepare: () => throw StateError('unused'),
            beforeStart: (_) async {},
            prepareContinue: prepare ? (_) => throw StateError('unused') : null,
            beforeContinue: check ? (_) async {} : null,
            isCurrent: () => true,
            sessionEnded: Completer<void>().future,
          );

      expect(() => build(prepare: true), throwsArgumentError);
      expect(() => build(check: true), throwsArgumentError);
      build(prepare: true, check: true).close();
    });

    test('a_submission_of_another_account_starts_nothing', () async {
      final first = launcher();
      final other = continueOf(
        backupScopeFor(_origin, 'stube:identity:account:sam'),
      );

      final refused = await failureOf(() => first.launchContinue(other));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.otherAccount);
      expect(preparedFor, isEmpty);
      expect(checkedFor, isEmpty);
      expect(requests, isEmpty);
      expect(first.state.phase, FirstRunPhase.idle);
    });
  });

  group('one at a time, whatever the kind', () {
    test('the_same_submission_joins_while_it_is_preparing', () async {
      library.assetList = [_photo(1)];
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();

      final one = first.launchContinue(cont);
      await preparing!.future;
      final two = first.launchContinue(cont);
      release.complete();
      await Future.wait<void>([one, two]);
      await first.settled;

      expect(preparedFor, hasLength(1), reason: 'one preparation');
      expect(gates, hasLength(1));
      expectNothingLeaked();
    });

    test('another_continued_submission_is_busy_not_a_switch', () async {
      library.assetList = [_photo(2)];
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();
      final other = continueOf(scope);

      final launching = first.launchContinue(cont);
      await preparing!.future;
      final whilePreparing = await failureOf(() => first.launchContinue(other));
      release.complete();
      await launching;
      final whileRunning = await failureOf(() => first.launchContinue(other));
      await first.launchContinue(cont);
      await first.settled;

      expect((whilePreparing as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect((whileRunning as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect(preparedFor, hasLength(1));
      expect(checkedFor, hasLength(1));
      expectNothingLeaked();
    });

    test('an_ordinary_launch_cannot_bypass_a_continued_one', () async {
      library.assetList = [_photo(2)];
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();

      final launching = first.launchContinue(cont);
      await preparing!.future;
      final whilePreparing = await failureOf(() => first.launch(sub));
      release.complete();
      await launching;
      final whileRunning = await failureOf(() => first.launch(sub));
      await first.settled;

      expect((whilePreparing as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect((whileRunning as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect(ordinaryPrepares, 0);
      expectNothingLeaked();
    });

    test('a_continued_launch_cannot_bypass_an_ordinary_one', () async {
      final reached = Completer<void>();
      final gate = Completer<void>();
      final first = launcher(
        prepare: () async {
          reached.complete();
          await gate.future;
          throw StateError('the ordinary preparation fails');
        },
      );

      final ordinary = failureOf(() => first.launch(sub));
      await reached.future;
      final refused = await failureOf(() => first.launchContinue(cont));
      gate.complete();
      await ordinary;

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect(preparedFor, isEmpty);
      expect(checkedFor, isEmpty);
      expectNothingLeaked();
    });

    test('after_a_failure_either_kind_starts_anew', () async {
      library.assetList = [_photo(1)];
      var fail = true;
      final first = launcher(
        beforeContinue: (_) async {
          if (fail) throw _AccessGrew();
        },
      );
      expect(
        await failureOf(() => first.launchContinue(cont)),
        isA<_AccessGrew>(),
      );
      fail = false;

      await first.launchContinue(cont);
      await first.settled;

      expect((first.state.result as RunEnded).alreadyBackedUp, 1);
      expectNothingLeaked();
    });
  });

  group('guards at every step', () {
    test('a_session_that_is_over_is_refused_before_preparing', () async {
      current = false;
      final first = launcher();

      final refused = await failureOf(() => first.launchContinue(cont));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(preparedFor, isEmpty);
      expect(requests, isEmpty);
    });

    test('a_session_lost_after_the_preparation_is_not_accepted', () async {
      final first = launcher(
        prepareContinue: (_) async {
          final prepared = await starter().prepareContinuing();
          current = false;
          return prepared;
        },
      );

      final refused = await failureOf(() => first.launchContinue(cont));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(checkedFor, isEmpty, reason: 'the caller was not asked');
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('a_prepared_run_of_another_account_is_not_accepted', () async {
      final first = launcher(
        prepareContinue: (_) async {
          final prepared = await starter().prepareContinuing();
          return PreparedBackup(
            scope: backupScopeFor(_origin, 'stube:identity:account:sam'),
            backup: prepared.backup,
            release: prepared.close,
          );
        },
      );

      final refused = await failureOf(() => first.launchContinue(cont));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.otherAccount);
      expect(checkedFor, isEmpty);
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('a_preparation_that_throws_is_reported_and_retryable', () async {
      library.assetList = [_photo(1)];
      var calls = 0;
      final first = launcher(
        prepareContinue: (_) {
          if (++calls == 1) throw StateError('no');
          return starter().prepareContinuing();
        },
      );

      final error = await failureOf(() => first.launchContinue(cont));
      expect(error, isA<StateError>());
      expect(first.state.phase, FirstRunPhase.failed);

      await first.launchContinue(cont);
      await first.settled;
      expect(first.state.phase, FirstRunPhase.ended);
      expectNothingLeaked();
    });

    test(
      'the_required_check_refuses_with_its_own_error_and_closes_once',
      () async {
        final first = launcher(
          beforeContinue: (_) async => throw _AccessGrew(),
        );

        final error = await failureOf(() => first.launchContinue(cont));

        expect(error, isA<_AccessGrew>());
        expect(first.state.phase, FirstRunPhase.failed);
        expect(first.state.error, isA<_AccessGrew>());
        expect(requests, isEmpty);
        expect(library.enumerations, 0);
        expectNothingLeaked();
      },
    );

    test('the_check_judges_each_submission_on_its_own', () async {
      library.assetList = [_photo(1)];
      final first = launcher(
        beforeContinue: (s) async {
          if (s.access.media != LibraryAccess.full) throw _AccessGrew();
        },
      );
      final limited = continueOf(
        scope,
        access: const BackupAccess(
          media: LibraryAccess.limited,
          location: true,
        ),
      );

      expect(
        await failureOf(() => first.launchContinue(limited)),
        isA<_AccessGrew>(),
      );
      await first.launchContinue(cont);
      await first.settled;

      expect(checkedFor, [same(limited), same(cont)]);
      expect((first.state.result as RunEnded).alreadyBackedUp, 1);
      expectNothingLeaked();
    });

    for (final what in ['cancelling', 'the session ending', 'closing']) {
      test('$what during the check refuses the launch', () async {
        final checking = Completer<void>();
        final reached = Completer<void>();
        final first = launcher(
          beforeContinue: (_) async {
            reached.complete();
            await checking.future;
          },
        );

        final launching = failureOf(() => first.launchContinue(cont));
        await reached.future;
        Future<void>? closing;
        switch (what) {
          case 'cancelling':
            first.cancel();
          case 'the session ending':
            current = false;
            sessionEnd.complete();
          default:
            closing = first.close();
        }
        checking.complete();
        final refused = await launching;
        await closing;

        expect((refused as FirstRunRefused).reason, switch (what) {
          'cancelling' => FirstRunRefusal.cancelled,
          'the session ending' => FirstRunRefusal.sessionEnded,
          _ => FirstRunRefusal.closed,
        });
        expect(requests, isEmpty);
        expect(library.enumerations, 0);
        expectNothingLeaked();
      });
    }

    test('the_session_ending_while_preparing_closes_the_ledger_once', () async {
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();

      final launching = failureOf(() => first.launchContinue(cont));
      await preparing!.future;
      current = false;
      sessionEnd.complete();
      release.complete();
      final refused = await launching;

      expect(refused, anyOf(isA<FirstRunRefused>(), isA<BackupRunRefused>()));
      expect(checkedFor, isEmpty);
      expectNothingLeaked();
    });
  });
}
