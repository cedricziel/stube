// The first-run lifecycle behind onboarding (mobile-apps 17.1): a launch is accepted only after
// `BackupRunStart.prepare` succeeded and the session is still current, hands back without
// awaiting the uploads, keeps the run and its error observable, and closes the prepared ledger
// exactly once on every exit. Real session, real ledger file, real registration; the servers are
// fakes and every wait the launcher depends on is held by the test.
import 'dart:async';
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

  Future<void> register() async {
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
    ).register(
      BackupRegistrationRequest(
        scope: scope,
        deviceName: 'Pixel 8',
        policy: const BackupPolicy(),
        since: null,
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

  var prepares = 0;
  FirstRunLauncher launcher({
    Future<PreparedBackup> Function()? prepare,
    FirstRunCheck? beforeStart,
    bool Function()? isCurrent,
    Future<void>? sessionEnded,
    RunObserver? observer,
  }) {
    final starting = starter();
    final made = FirstRunLauncher(
      scope: scope,
      prepare: () {
        prepares++;
        return (prepare ?? starting.prepare)();
      },
      beforeStart: beforeStart ?? (_) async {},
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

  List<String> filed() => [
    for (final n in files.nodes.values)
      if (n.kind == 'file' && n.live) n.name,
  ];

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('first-run');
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
    prepares = 0;
    gates.clear();
    launchers.clear();
    replaceNextRead = null;
    holdPreparing = null;
    holdUpload = null;
    for (var n = 1; n < 10; n++) {
      files.claimed.add((Blake3Hasher()..update(_bytes(n))).finalizeHex());
    }
    sub = submission(scope);
    await register();
  });
  tearDown(() => dir.delete(recursive: true));

  group('an accepted launch', () {
    test('hands_back_while_the_upload_is_held_and_the_run_goes_on', () async {
      library.assetList = [_photo(1)];
      final release = holdTheUpload();
      final seen = <RunProgress>[];
      final first = launcher(observer: seen.add);

      await first.launch(sub);
      await uploadReached!.future;

      expect(first.state.phase, FirstRunPhase.running);
      expect(first.running, isTrue);
      expect(gates.single.closes, 0, reason: 'the run holds the ledger open');
      expect(filed(), isEmpty);

      release.complete();
      await first.settled;

      final result = first.state.result as RunEnded;
      expect((first.state.phase, result.uploaded), (FirstRunPhase.ended, 1));
      expect(filed(), ['IMG_1.jpg']);
      expect(
        seen.last.isFinal,
        isTrue,
        reason: 'the host observer saw the run',
      );
      expect(first.state.progress, seen.last);
      expect(first.running, isFalse);
      expectNothingLeaked();
    });

    test('every_state_change_is_published_in_order', () async {
      library.assetList = [_photo(1)];
      final first = launcher();
      final phases = <FirstRunPhase>[];
      final listening = first.states.listen((s) => phases.add(s.phase));
      addTearDown(listening.cancel);

      await first.launch(sub);
      await first.settled;
      await pumpEventQueue();

      expect(phases.first, FirstRunPhase.preparing);
      expect(phases.toSet(), {
        FirstRunPhase.preparing,
        FirstRunPhase.running,
        FirstRunPhase.ended,
      });
      expect(phases.last, FirstRunPhase.ended);
      expect(
        phases.indexOf(FirstRunPhase.running),
        lessThan(phases.lastIndexOf(FirstRunPhase.ended)),
      );
    });

    test('a_second_launch_while_the_first_is_preparing_joins_it', () async {
      library.assetList = [_photo(1)];
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();

      final one = first.launch(sub);
      await preparing!.future;
      expect(first.state.phase, FirstRunPhase.preparing);
      final two = first.launch(sub);
      release.complete();
      await Future.wait([one, two]);
      await first.settled;

      expect(prepares, 1, reason: 'one preparation');
      expect(gates, hasLength(1), reason: 'one ledger was opened');
      expect((first.state.result as RunEnded).uploaded, 1);
      expect(
        files.seen.where((r) => r.body?['blob'] != null),
        hasLength(1),
        reason: 'one upload',
      );
      expectNothingLeaked();
    });

    test('a_second_launch_while_the_run_goes_starts_nothing', () async {
      library.assetList = [_photo(1)];
      final release = holdTheUpload();
      final first = launcher();
      await first.launch(sub);
      await uploadReached!.future;

      await first.launch(sub);

      expect(prepares, 1);
      expect(gates, hasLength(1));
      release.complete();
      await first.settled;
      expect((first.state.result as RunEnded).uploaded, 1);
      expectNothingLeaked();
    });

    test('the_run_can_be_cancelled_and_ends_as_cancelled', () async {
      library.assetList = [_photo(1)];
      final release = holdTheUpload();
      final first = launcher();
      await first.launch(sub);
      await uploadReached!.future;

      first.cancel();
      release.complete();
      await first.settled;

      final result = first.state.result as RunEnded;
      expect(result.stopReason, 'cancelled');
      expect(first.state.phase, FirstRunPhase.ended);
      expectNothingLeaked();
    });

    test('the_session_ending_stops_the_run_and_closes_the_ledger', () async {
      library.assetList = [_photo(1)];
      final release = holdTheUpload();
      final first = launcher();
      await first.launch(sub);
      await uploadReached!.future;

      current = false;
      sessionEnd.complete();
      release.complete();
      await first.settled;

      expect(
        first.state.phase,
        anyOf(FirstRunPhase.ended, FirstRunPhase.failed),
      );
      expect(first.running, isFalse);
      expectNothingLeaked();
    });

    test(
      'a_late_run_error_is_kept_for_the_host_and_the_ledger_closed',
      () async {
        library.assetList = [_photo(1)];
        // open 1, enrollment 1, run start 1: the run's own read is the fourth.
        replaceNextRead = 4;
        final first = launcher();

        await first.launch(sub);
        await first.settled;

        expect(first.state.phase, FirstRunPhase.failed);
        expect(first.state.error, isA<LedgerUnknownDevice>());
        expect(first.state.result, isNull);
        expect(first.running, isFalse);
        expect(requests, isEmpty, reason: 'nothing was sent');
        expectNothingLeaked();

        // The same launcher can be launched again after the failure.
        await first.launch(sub);
        await first.settled;
        expect((first.state.result as RunEnded).uploaded, 1);
        expect(gates, hasLength(2));
        expectNothingLeaked();
      },
    );

    test('a_finished_run_leaves_room_for_the_next_launch', () async {
      library.assetList = [_photo(1)];
      final first = launcher();
      await first.launch(sub);
      await first.settled;

      library.assetList = [_photo(1), _photo(2)];
      await first.launch(sub);
      await first.settled;

      expect((first.state.result as RunEnded).uploaded, 1);
      expect(prepares, 2);
      expectNothingLeaked();
    });
  });

  group('a refused launch', () {
    test('throws_what_prepare_refused_and_a_retry_succeeds', () async {
      library.assetList = [_photo(1)];
      household = null;
      final first = launcher();

      final refused = await failureOf(() => first.launch(sub));

      expect(refused, isA<BackupRunRefused>());
      expect(
        (refused as BackupRunRefused).refusal,
        BackupRunRefusal.householdUnknown,
      );
      expect(first.state.phase, FirstRunPhase.failed);
      expect(first.state.error, refused);
      expect(first.running, isFalse);
      expect(requests, isEmpty);
      expect(library.enumerations, 0);
      expectNothingLeaked();

      household = _household;
      await first.launch(sub);
      await first.settled;

      expect((first.state.result as RunEnded).uploaded, 1);
      expect(first.state.error, isNull, reason: 'the retry cleared the error');
      expectNothingLeaked();
    });

    test('the_session_ending_while_preparing_closes_the_ledger_once', () async {
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();

      final launching = failureOf(() => first.launch(sub));
      await preparing!.future;
      current = false;
      release.complete();
      final refused = await launching;

      expect(refused, isA<BackupRunRefused>());
      expect(
        (refused as BackupRunRefused).refusal,
        BackupRunRefusal.sessionEnded,
      );
      expect(first.state.phase, FirstRunPhase.failed);
      expect(requests, isEmpty);
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('a_session_lost_after_the_preparation_is_not_accepted', () async {
      library.assetList = [_photo(1)];
      final start = starter();
      final first = launcher(
        prepare: () async {
          final prepared = await start.prepare();
          current = false;
          return prepared;
        },
      );

      final refused = await failureOf(() => first.launch(sub));

      expect(refused, isA<FirstRunRefused>());
      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(first.state.phase, FirstRunPhase.failed);
      expect(first.running, isFalse);
      expect(requests, isEmpty);
      expect(library.enumerations, 0, reason: 'no run was started');
      expectNothingLeaked();
    });

    test(
      'a_session_that_ended_after_the_preparation_is_not_accepted',
      () async {
        final start = starter();
        final first = launcher(
          prepare: () async {
            final prepared = await start.prepare();
            sessionEnd.complete();
            await pumpEventQueue();
            return prepared;
          },
        );

        final refused = await failureOf(() => first.launch(sub));

        expect(
          (refused as FirstRunRefused).reason,
          FirstRunRefusal.sessionEnded,
        );
        expectNothingLeaked();
      },
    );

    test(
      'cancelling_while_preparing_refuses_the_launch_and_closes_once',
      () async {
        holdPreparing = Completer<void>();
        preparing = Completer<void>();
        final release = holdPreparing!;
        final first = launcher();

        final launching = failureOf(() => first.launch(sub));
        await preparing!.future;
        first.cancel();
        release.complete();
        final refused = await launching;

        expect((refused as FirstRunRefused).reason, FirstRunRefusal.cancelled);
        expect(first.state.phase, FirstRunPhase.failed);
        expect(requests, isEmpty);
        expect(library.enumerations, 0);
        expectNothingLeaked();
      },
    );

    test('the_check_before_the_start_refuses_with_its_own_error', () async {
      library.assetList = [_photo(1)];
      final error = _AccessGrew();
      var asked = 0;
      var ledgersHeld = 0;
      final first = launcher(
        beforeStart: (_) async {
          asked++;
          ledgersHeld = gates.where((g) => g.closes == 0).length;
          throw error;
        },
      );

      final refused = await failureOf(() => first.launch(sub));

      expect(refused, same(error), reason: 'the original typed exception');
      expect((asked, ledgersHeld), (1, 1), reason: 'asked once, ledger held');
      expect(first.state.phase, FirstRunPhase.failed);
      expect(first.state.error, same(error));
      expect(first.running, isFalse);
      expect(requests, isEmpty);
      expect(library.enumerations, 0, reason: 'no run was started');
      expectNothingLeaked();

      final retry = launcher();
      await retry.launch(sub);
      await retry.settled;
      expect((retry.state.result as RunEnded).uploaded, 1);
      expectNothingLeaked();
    });

    test('a_held_prepare_cannot_cross_a_check_that_fails_later', () async {
      library.assetList = [_photo(1)];
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      var grown = false;
      final first = launcher(
        beforeStart: (_) async {
          if (grown) throw _AccessGrew();
        },
      );

      final launching = failureOf(() => first.launch(sub));
      await preparing!.future;
      grown = true;
      release.complete();
      final refused = await launching;

      expect(refused, isA<_AccessGrew>());
      expect(requests, isEmpty);
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('cancelling_during_the_check_refuses_the_launch', () async {
      library.assetList = [_photo(1)];
      final checking = Completer<void>();
      final reached = Completer<void>();
      final first = launcher(
        beforeStart: (_) async {
          reached.complete();
          await checking.future;
        },
      );

      final launching = failureOf(() => first.launch(sub));
      await reached.future;
      first.cancel();
      checking.complete();
      final refused = await launching;

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.cancelled);
      expect(requests, isEmpty);
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('the_session_ending_during_the_check_refuses_the_launch', () async {
      library.assetList = [_photo(1)];
      final checking = Completer<void>();
      final reached = Completer<void>();
      final first = launcher(
        beforeStart: (_) async {
          reached.complete();
          await checking.future;
        },
      );

      final launching = failureOf(() => first.launch(sub));
      await reached.future;
      current = false;
      sessionEnd.complete();
      checking.complete();
      final refused = await launching;

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(requests, isEmpty);
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('closing_during_the_check_refuses_the_launch', () async {
      final checking = Completer<void>();
      final reached = Completer<void>();
      final first = launcher(
        beforeStart: (_) async {
          reached.complete();
          await checking.future;
        },
      );

      final launching = failureOf(() => first.launch(sub));
      await reached.future;
      final closing = first.close();
      checking.complete();
      final refused = await launching;
      await closing;

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.closed);
      expectNothingLeaked();
    });

    test(
      'a_check_that_fails_while_cancelled_still_reports_its_error',
      () async {
        final checking = Completer<void>();
        final reached = Completer<void>();
        final error = _AccessGrew();
        final first = launcher(
          beforeStart: (_) async {
            reached.complete();
            await checking.future;
            throw error;
          },
        );

        final launching = failureOf(() => first.launch(sub));
        await reached.future;
        first.cancel();
        checking.complete();

        expect(await launching, same(error));
        expectNothingLeaked();
      },
    );

    test(
      'a_prepared_backup_that_fails_to_close_does_not_hide_the_refusal',
      () async {
        final start = starter();
        final first = launcher(
          prepare: () async {
            final prepared = await start.prepare();
            current = false;
            return PreparedBackup(
              scope: prepared.scope,
              backup: prepared.backup,
              release: () async {
                await prepared.close();
                throw StateError('close failed');
              },
            );
          },
        );

        final refused = await failureOf(() => first.launch(sub));

        expect(refused, isA<FirstRunRefused>());
        expectNothingLeaked();
      },
    );
  });

  group('guards at every step', () {
    test('the_prepared_run_names_its_account', () async {
      final prepared = await starter().prepare();
      addTearDown(prepared.close);

      expect(prepared.scope, scope);
    });

    test('a_session_that_is_over_is_refused_before_preparing', () async {
      current = false;
      final first = launcher();

      final refused = await failureOf(() => first.launch(sub));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(prepares, 0);
      expect(gates, isEmpty);
      expect(first.state.phase, FirstRunPhase.failed);
    });

    test('a_failed_end_signal_counts_as_the_session_being_over', () async {
      final first = launcher(
        sessionEnded: Future<void>.error(StateError('signal')),
      );
      await pumpEventQueue();

      final refused = await failureOf(() => first.launch(sub));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(prepares, 0);
      expect(gates, isEmpty);
    });

    test('an_end_signal_that_fails_while_preparing_is_not_accepted', () async {
      final signal = Completer<void>();
      final start = starter();
      final first = launcher(
        sessionEnded: signal.future,
        prepare: () async {
          final prepared = await start.prepare();
          signal.completeError(StateError('signal'));
          await pumpEventQueue();
          return prepared;
        },
      );

      final refused = await failureOf(() => first.launch(sub));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(requests, isEmpty);
      expectNothingLeaked();
    });

    test('the_session_is_checked_before_the_caller_is_asked', () async {
      final start = starter();
      var asked = 0;
      final first = launcher(
        prepare: () async {
          final prepared = await start.prepare();
          current = false;
          return prepared;
        },
        beforeStart: (_) async => asked++,
      );

      final refused = await failureOf(() => first.launch(sub));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.sessionEnded);
      expect(asked, 0);
      expectNothingLeaked();
    });

    test('a_guard_that_throws_does_not_strand_the_ledger', () async {
      final start = starter();
      var calls = 0;
      final first = launcher(
        prepare: start.prepare,
        isCurrent: () {
          if (++calls > 1) throw StateError('cannot tell');
          return true;
        },
      );

      final refused = await failureOf(() => first.launch(sub));

      expect(refused, isA<StateError>());
      expect(first.state.error, same(refused));
      expect(first.running, isFalse);
      expect(requests, isEmpty);
      expectNothingLeaked();
    });

    test('a_prepared_run_of_another_account_is_not_accepted', () async {
      final start = starter();
      var asked = 0;
      final first = launcher(
        prepare: () async {
          final prepared = await start.prepare();
          return PreparedBackup(
            scope: backupScopeFor(_origin, 'stube:identity:account:sam'),
            backup: prepared.backup,
            release: prepared.close,
          );
        },
        beforeStart: (_) async => asked++,
      );

      final refused = await failureOf(() => first.launch(sub));

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.otherAccount);
      expect(asked, 0);
      expect(library.enumerations, 0);
      expectNothingLeaked();
    });

    test('the_check_judges_each_submission_on_its_own', () async {
      library.assetList = [_photo(1)];
      final judged = <BackupOnboardingSubmission>[];
      final first = launcher(
        beforeStart: (s) async {
          judged.add(s);
          if (s.access.media != LibraryAccess.full) throw _AccessGrew();
        },
      );
      final limited = BackupOnboardingSubmission(
        scope: scope,
        choice: sub.choice,
        access: const BackupAccess(
          media: LibraryAccess.limited,
          location: true,
        ),
      );

      final refused = await failureOf(() => first.launch(limited));
      expect(refused, isA<_AccessGrew>());
      expect(requests, isEmpty);

      await first.launch(sub);
      await first.settled;

      expect(judged, [same(limited), same(sub)]);
      expect((first.state.result as RunEnded).uploaded, 1);
      expectNothingLeaked();
    });

    test('another_submission_while_one_is_in_flight_is_busy', () async {
      library.assetList = [_photo(1)];
      holdPreparing = Completer<void>();
      preparing = Completer<void>();
      final release = holdPreparing!;
      final first = launcher();
      final other = submission(scope);

      final launching = first.launch(sub);
      await preparing!.future;
      final whilePreparing = await failureOf(() => first.launch(other));
      release.complete();
      await launching;
      final whileRunning = await failureOf(() => first.launch(other));
      await first.launch(sub);
      await first.settled;

      expect((whilePreparing as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect((whileRunning as FirstRunRefused).reason, FirstRunRefusal.busy);
      expect(prepares, 1);
      expect((first.state.result as RunEnded).uploaded, 1);
      expectNothingLeaked();
    });
  });

  group('a listener that calls back in', () {
    test(
      'while_preparing_joins_the_launch_without_a_second_preparation',
      () async {
        library.assetList = [_photo(1)];
        final first = launcher();
        final joined = <Future<void>>[];
        first.states.listen((s) {
          if (s.phase == FirstRunPhase.preparing) joined.add(first.launch(sub));
        });

        await first.launch(sub);
        await Future.wait(joined);
        await first.settled;

        expect(joined, hasLength(1));
        expect(prepares, 1);
        expect(gates, hasLength(1));
        expect((first.state.result as RunEnded).uploaded, 1);
        expectNothingLeaked();
      },
    );

    test(
      'closing_while_preparing_refuses_the_launch_before_preparing',
      () async {
        final first = launcher();
        Future<void>? closing;
        first.states.listen((s) {
          if (s.phase == FirstRunPhase.preparing) closing = first.close();
        });

        final refused = await failureOf(() => first.launch(sub));
        await closing;

        expect((refused as FirstRunRefused).reason, FirstRunRefusal.closed);
        expect(prepares, 0);
        expect(gates, isEmpty);
      },
    );

    test(
      'cancelling_while_preparing_refuses_the_launch_before_preparing',
      () async {
        final first = launcher();
        first.states.listen((s) {
          if (s.phase == FirstRunPhase.preparing) first.cancel();
        });

        final refused = await failureOf(() => first.launch(sub));

        expect((refused as FirstRunRefused).reason, FirstRunRefusal.cancelled);
        expect(prepares, 0);
        expect(gates, isEmpty);
      },
    );

    test(
      'the_terminal_state_is_published_after_the_ledger_is_closed',
      () async {
        library.assetList = [_photo(1)];
        final first = launcher();
        final closesAtEnd = <int>[];
        // The second run's preparation is held, so the listener's launch is accepted (and
        // replaces `settled`) only when the test lets it, never by the luck of the event queue.
        final releaseSecond = Completer<void>();
        addTearDown(() {
          if (!releaseSecond.isCompleted) releaseSecond.complete();
        });
        Future<void>? second;
        first.states.listen((s) {
          if (s.phase != FirstRunPhase.ended) return;
          closesAtEnd.add(gates.last.closes);
          if (second == null) {
            holdPreparing = releaseSecond;
            preparing = Completer<void>();
            second = first.launch(sub);
          }
        });

        await first.launch(sub);
        await first.settled;

        // Run 1 is settled and its terminal state was published after its ledger closed; run 2
        // is only preparing, so nothing of it has ended.
        await preparing!.future;
        expect(closesAtEnd, [1], reason: 'closed before run 1 was published');
        expect(gates, hasLength(2), reason: 'run 2 opened its own ledger');
        expect(gates.last.closes, 0, reason: 'and holds it while it prepares');

        releaseSecond.complete();
        await second;
        await first.settled;

        expect(closesAtEnd, [1, 1], reason: 'closed before each was published');
        expect(prepares, 2, reason: 'the listener started a second run, once');
        expectNothingLeaked();
      },
    );

    test(
      'settled_is_the_run_that_is_going_when_running_is_published',
      () async {
        library.assetList = [_photo(1)];
        final first = launcher();
        await first.launch(sub);
        await first.settled;

        library.assetList = [_photo(1), _photo(2)];
        final release = holdTheUpload();
        Future<void>? seen;
        first.states.listen((s) {
          if (s.phase == FirstRunPhase.running) seen ??= first.settled;
        });
        await first.launch(sub);
        await uploadReached!.future;
        var done = false;
        unawaited(seen!.then((_) => done = true));
        await pumpEventQueue();

        expect(done, isFalse, reason: 'not the finished run before it');
        release.complete();
        await seen;
        expectNothingLeaked();
      },
    );
  });

  group('closing', () {
    test('stops_a_running_run_and_refuses_later_launches', () async {
      library.assetList = [_photo(1)];
      final release = holdTheUpload();
      final first = launcher();
      await first.launch(sub);
      await uploadReached!.future;

      final closing = first.close();
      release.complete();
      await closing;

      expect((first.state.result as RunEnded).stopReason, 'cancelled');
      final refused = await failureOf(() => first.launch(sub));
      expect((refused as FirstRunRefused).reason, FirstRunRefusal.closed);
      expect(prepares, 1);
      expect(
        first.state.phase,
        FirstRunPhase.ended,
        reason: 'a refused launch leaves the last state alone',
      );
      expectNothingLeaked();
      await first.close();
    });

    test(
      'while_preparing_closes_the_prepared_ledger_and_refuses_the_launch',
      () async {
        holdPreparing = Completer<void>();
        preparing = Completer<void>();
        final release = holdPreparing!;
        final first = launcher();

        final launching = failureOf(() => first.launch(sub));
        await preparing!.future;
        final closing = first.close();
        release.complete();
        final refused = await launching;
        await closing;

        expect((refused as FirstRunRefused).reason, FirstRunRefusal.closed);
        expect(library.enumerations, 0);
        expect(requests, isEmpty);
        expectNothingLeaked();
      },
    );
  });

  group('the onboarding port', () {
    test('starts_the_run_and_returns_before_it_is_done', () async {
      library.assetList = [_photo(1)];
      final release = holdTheUpload();
      final first = launcher();

      await startFirstRunThrough(first)(sub);
      await uploadReached!.future;

      expect(first.running, isTrue);
      release.complete();
      await first.settled;
      expect((first.state.result as RunEnded).uploaded, 1);
      expectNothingLeaked();
    });

    test('a_submission_of_another_account_starts_nothing', () async {
      final first = launcher();
      final other = backupScopeFor(_origin, 'stube:identity:account:sam');

      final refused = await failureOf(
        () => startFirstRunThrough(first)(submission(other)),
      );

      expect((refused as FirstRunRefused).reason, FirstRunRefusal.otherAccount);
      expect(prepares, 0);
      expect(gates, isEmpty);
      expect(first.state.phase, FirstRunPhase.idle);
    });
  });
}
