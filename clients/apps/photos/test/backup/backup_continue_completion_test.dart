// Finishing a pending Continue (mobile-apps 17.2): the one run started from the pending record,
// judged under its own lock, is the only thing that can turn the record into a finished one. Real
// session, real ledger file, real registration (`BackupRegistrar`) and a real foreground run; the
// Files, upload and household servers are fakes. The record stays pending (byte for byte) for
// everything but one clean, complete, matching run.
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
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/continue_completion.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _other = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';
final _t0 = DateTime.utc(2026, 3, 1);
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));

Uint8List _bytes(int n) => Uint8List.fromList([
  n >> 8 & 255,
  n & 255,
  for (var i = 2; i < 10; i++) (n * 7 + i) % 251,
]);

String _hashOf(List<int> bytes) =>
    (Blake3Hasher()..update(bytes)).finalizeHex();

LibraryAsset _photo(int n) => LibraryAsset(
  localId: 'p$n',
  kind: LibraryKind.photo,
  originalName: 'IMG_$n.jpg',
  modifiedAt: _t0.add(Duration(days: n)),
  takenAt: _t0.add(Duration(days: n)),
);

LibraryAsset _video(int n) => LibraryAsset(
  localId: 'v$n',
  kind: LibraryKind.video,
  originalName: 'MOV_$n.mp4',
  modifiedAt: _t0.add(Duration(days: n)),
  takenAt: _t0.add(Duration(days: n)),
);

final class _Library implements LibrarySource {
  var assetList = <LibraryAsset>[];
  var opened = <String>[];
  var enumerations = 0;
  var accessAsked = 0;
  var failAssets = false;
  final failOpen = <String>{};

  bool get untouched => enumerations == 0 && opened.isEmpty && accessAsked == 0;

  @override
  Future<LibraryAccess> access() async {
    accessAsked++;
    return LibraryAccess.full;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    if (failAssets) throw StateError('the library failed');
    yield* Stream.fromIterable(assetList);
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened.add(localId);
    if (failOpen.contains(localId)) return Stream.error(StateError('gone'));
    return Stream.value(_bytes(int.parse(localId.substring(1))));
  }
}

final class _Space implements StagingSpaceBridge {
  @override
  Future<int> freeBytes(String path) async => 100 << 30;
}

/// Counts the reads of the device table and the closes of the database, holds the next read
/// while [hold] is set, and can replace what the [replaceRead]th read answers.
final class _DevicesGate extends QueryInterceptor {
  Completer<void>? hold;
  final reached = Completer<void>();
  var reads = 0;
  var closes = 0;
  bool Function()? replaceWhen;
  Future<List<Map<String, Object?>>> Function(List<Map<String, Object?>> real)?
  replacement;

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
    if (statement.contains('FROM "device"') && hold != null) {
      if (!reached.isCompleted) reached.complete();
      await hold!.future;
    }
    final real = await super.runSelect(executor, statement, args);
    if (statement.contains('FROM "device"') && (replaceWhen?.call() ?? false)) {
      return replacement!(real);
    }
    return real;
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
  late _Library library;
  var current = true;
  var uploadsDown = false;
  var sessionEnd = Completer<void>();
  String? household = _household;
  var conditions = _wifi;
  var ids = 0;
  final gates = <_DevicesGate>[];

  /// Opens the existing ledger through a gate that counts reads and closes.
  Future<BackupLedger> countingOpen(File file, AccountScope scope) async {
    final gate = _DevicesGate();
    gates.add(gate);
    return BackupLedger.open(NativeDatabase(file).interceptWith(gate), scope);
  }

  Future<AccountSession> sessionFor({
    String account = _account,
    String? bound = _household,
    String token = 'active-token',
  }) async {
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: token,
        refreshToken: 'refresh-$token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: account, sessionId: 'session-$token'),
      server: _origin,
    );
    return AccountSession(
      record: AccountRecord(
        server: _origin,
        accountId: account,
        household: bound,
      ),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  BackupRegistrar registrar() => BackupRegistrar(
    session: session,
    directories: directories,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    currentHousehold: () async => _household,
    newDeviceId: () => 'dev-${++ids}',
    clock: () => _t0,
    temporaryToken: () => '0123456789abcdef',
  );

  Future<void> register({
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    String name = 'Pixel 8',
  }) async {
    await registrar().register(
      BackupRegistrationRequest(
        scope: scope,
        deviceName: name,
        policy: policy,
        since: since,
      ),
    );
    requests.clear();
  }

  BackupRunStart starter({
    AccountSession? as,
    Future<String?> Function()? currentHousehold,
    OpenBackupLedger? openLedger,
    bool Function()? isCurrent,
    String Function()? temporaryToken,
  }) => BackupRunStart(
    session: as ?? session,
    directories: directories,
    source: library,
    conditions: () async => conditions,
    isCurrent: isCurrent ?? () => current,
    sessionEnded: sessionEnd.future,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    uploadClient: network,
    currentHousehold: currentHousehold ?? () async => household,
    openLedger: openLedger ?? countingOpen,
    stagingSpace: _Space(),
    clock: () => DateTime.utc(2026, 4, 1),
    sleep: (_) async {},
    temporaryToken: temporaryToken,
  );

  File setupFile() => File('${durable.path}/backup-setup.json');

  Map<String, Object?> setupJson() =>
      jsonDecode(setupFile().readAsStringSync()) as Map<String, Object?>;

  void rewriteSetup(void Function(Map<String, Object?>) change) {
    final json = setupJson();
    change(json);
    setupFile().writeAsStringSync(jsonEncode(json));
  }

  void claim(Iterable<int> ns) {
    for (final n in ns) {
      files.claimed.add(_hashOf(_bytes(n)));
    }
  }

  List<String> durableNames() =>
      durable.existsSync()
            ? durable.listSync().map((e) => e.path.split('/').last).toList()
            : <String>[]
        ..sort();

  Future<List<DeviceRow>> ledgerDevices() async {
    final ledger = await openExistingBackupLedger(
      File('${durable.path}/$backupLedgerFileName'),
      scope,
    );
    addTearDown(ledger.close);
    return ledger.devices();
  }

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('start');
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
      if (uploadsDown &&
          !path.startsWith('/api/files/') &&
          path != '/api/v1/shares' &&
          path != '/api/v1/share-links') {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': 'urn:stube:problem:core:validation',
                'title': 'No',
                'status': 422,
              }),
            ),
          ),
          422,
          headers: {'content-type': 'application/problem+json'},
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
    uploadsDown = false;
    sessionEnd = Completer<void>();
    household = _household;
    conditions = _wifi;
    ids = 0;
    gates.clear();
  });
  tearDown(() => dir.delete(recursive: true));

  const anna = 'Anna';

  FakeNode photosFolder() =>
      files.folderAt('Photos') ??
      files.addFolder('Photos', parent: files.root.id);

  /// A device folder in Files holding the content of `p<n>` for each [holding] under a name
  /// of the server's own.
  FakeNode folderHolding(Iterable<int> holding, {String name = anna}) {
    final folder = files.addFolder(name, parent: photosFolder().id);
    for (final n in holding) {
      files.addFile('Server $n.jpg', _hashOf(_bytes(n)), parent: folder.id);
    }
    return folder;
  }

  /// A pending Continue of [folder], made by the real registration.
  Future<void> continueIt(
    FakeNode folder, {
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
  }) async {
    await registrar().prepareContinue(
      BackupContinueRequest(
        scope: scope,
        folder: ExistingDeviceFolder(id: folder.id, name: folder.name),
        policy: policy,
        since: since,
        access: const BackupAccess(media: LibraryAccess.full, location: true),
      ),
    );
    requests.clear();
  }

  Future<ContinuedRun> runIt({RunObserver? observer, Future<void>? cancel}) =>
      starter().runContinuingToCompletion(observer: observer, cancel: cancel);

  ContinueKeptReason keptOf(ContinuedRun run) =>
      (run.completion as ContinueKept).reason;

  /// Calls [then] once, when the run reports it has ended: the result exists, the lock is
  /// still held and the completion has not looked yet.
  RunObserver atEnd(void Function() then) {
    var done = false;
    return (progress) {
      if (progress.phase == RunPhase.ended && !done) {
        done = true;
        then();
      }
    };
  }

  Future<void> seedUnfinished(
    String localId, {
    String resource = 'photo',
    DateTime? at,
  }) async {
    final ledger = await openExistingBackupLedger(
      File('${durable.path}/$backupLedgerFileName'),
      scope,
    );
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: localId,
        resource: resource,
        modifiedAt: at ?? _t0.add(const Duration(days: 40)),
        takenAt: at ?? _t0.add(const Duration(days: 40)),
      ),
    ]);
    await ledger.close();
  }

  Future<int?> lastRunId() async {
    final ledger = await openExistingBackupLedger(
      File('${durable.path}/$backupLedgerFileName'),
      scope,
    );
    addTearDown(ledger.close);
    for (var id = 1; id < 20; id++) {
      if (await ledger.run(id) == null) return id == 1 ? null : id - 1;
    }
    return null;
  }

  /// The record as a pending Continue of Anna's folder, ready to run.
  Future<(FakeNode, String)> pendingAnna({
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    List<int> holding = const [1, 2],
  }) async {
    final folder = folderHolding(holding);
    await continueIt(folder, policy: policy, since: since);
    return (folder, setupFile().readAsStringSync());
  }

  group('a pending Continue finishes after one clean run', () {
    test(
      'the_run_that_adopted_and_uploaded_everything_finishes_the_same_record',
      () async {
        final (folder, before) = await pendingAnna(
          policy: const BackupPolicy(
            cellular: CellularUse.photos,
            pauseOnBatterySaver: false,
            includeVideos: false,
          ),
          since: _t0.add(const Duration(days: 2)),
        );
        library.assetList = [_photo(3), _video(4), _photo(2), _photo(1)];
        claim([3]);

        final run = await runIt();

        expect(run.result, isA<RunEnded>());
        expect((run.result as RunEnded).stopReason, isNull);
        expect(run.completion, isA<ContinueCompleted>());
        final after = setupJson();
        final was = jsonDecode(before) as Map<String, Object?>;
        expect(after.remove('state'), 'complete');
        expect(was.remove('state'), 'pending');
        expect(
          after,
          was,
          reason: 'nothing else changed, confirmedAt included',
        );
        expect(after['version'], 2);
        expect(after['continueFolderId'], folder.id);
        expect([for (final n in files.filesIn(folder.id)) n.name]..sort(), [
          'IMG_3.jpg',
          'Server 1.jpg',
          'Server 2.jpg',
        ]);
        expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
        final device = (await ledgerDevices()).single;
        expect((device.id, device.rootFolderId), ('dev-1', folder.id));
        expect(
          durableNames().where((n) => n.endsWith('.tmp')),
          isEmpty,
          reason: 'no temporary record is left',
        );
      },
    );

    test(
      'after_that_the_ordinary_start_runs_the_device_and_finishes_nothing',
      () async {
        await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);
        expect((await runIt()).completion, isA<ContinueCompleted>());
        final record = setupFile().readAsStringSync();
        library.assetList = [_photo(1), _photo(3), _photo(5)];
        claim([5]);

        final result = await starter().run();

        expect(result, isA<RunEnded>());
        expect((result as RunEnded).stopReason, isNull);
        expect(setupFile().readAsStringSync(), record);
      },
    );

    test(
      'a_second_run_of_a_finished_continue_is_refused_not_pending',
      () async {
        await pendingAnna();
        library.assetList = [_photo(1)];
        expect((await runIt()).completion, isA<ContinueCompleted>());
        final record = setupFile().readAsStringSync();

        await expectLater(
          runIt,
          throwsA(
            isA<BackupRunRefused>().having(
              (e) => e.refusal,
              'refusal',
              BackupRunRefusal.continueNotPending,
            ),
          ),
        );
        expect(setupFile().readAsStringSync(), record);
      },
    );
  });

  group('a pending Continue stays pending', () {
    test(
      'a_run_that_stopped_leaves_the_record_and_a_retry_finishes_it',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);
        conditions = const DeviceConditions(
          network: NetworkState(link: NetworkLink.none),
        );

        final stopped = await runIt();

        expect((stopped.result as RunEnded).stopReason, 'offline');
        expect(keptOf(stopped), ContinueKeptReason.stopped);
        expect(setupFile().readAsStringSync(), before);
        expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
        conditions = _wifi;

        final again = await runIt();

        expect(again.completion, isA<ContinueCompleted>());
        expect(
          (setupJson()..remove('state'))['confirmedAt'],
          (jsonDecode(before) as Map<String, Object?>)['confirmedAt'],
        );
      },
    );

    test('an_earlier_clean_run_in_the_ledger_is_no_evidence', () async {
      final (_, before) = await pendingAnna();
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      final earlier = await ledger.startRun(trigger: 'explicit', at: _t0);
      await ledger.endRun(
        earlier,
        at: _t0,
        uploaded: 0,
        skipped: 0,
        failed: 0,
        bytes: 0,
      );
      await ledger.close();
      library.assetList = [_photo(1), _photo(3)];
      conditions = const DeviceConditions(
        network: NetworkState(link: NetworkLink.none),
      );

      final run = await runIt();

      expect(keptOf(run), ContinueKeptReason.stopped);
      expect(setupFile().readAsStringSync(), before);
    });

    test('a_cancelled_run_leaves_the_record', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);

      final run = await runIt(cancel: Future<void>.value());

      expect(keptOf(run), ContinueKeptReason.cancelled);
      expect((run.result as RunEnded).stopReason, 'cancelled');
      expect(setupFile().readAsStringSync(), before);
    });

    test('an_item_that_could_not_be_read_leaves_the_record', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      library.failOpen.add('p3');

      final run = await runIt();

      expect((run.result as RunEnded).stopReason, isNull);
      expect(keptOf(run), ContinueKeptReason.workLeft);
      expect(setupFile().readAsStringSync(), before);
    });

    test('the_session_ending_before_the_end_keeps_the_record', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);

      final run = await runIt(observer: atEnd(() => current = false));

      expect(keptOf(run), ContinueKeptReason.sessionEnded);
      expect(setupFile().readAsStringSync(), before);
    });

    test('a_household_that_changed_by_the_end_keeps_the_record', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);

      final run = await runIt(observer: atEnd(() => household = _other));

      expect(keptOf(run), ContinueKeptReason.householdChanged);
      expect(setupFile().readAsStringSync(), before);
    });

    test(
      'a_ledger_device_bound_elsewhere_by_the_end_keeps_the_record',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);
        var lie = false;
        Future<BackupLedger> lying(File file, AccountScope scope) async {
          final gate = _DevicesGate();
          gates.add(gate);
          gate.replaceWhen = () => lie;
          gate.replacement = (real) async => [
            for (final row in real)
              {
                ...row,
                'root_folder_id':
                    'stube:files:folder:00000000-0000-4000-8000-000000000099',
              },
          ];
          return BackupLedger.open(
            NativeDatabase(file).interceptWith(gate),
            scope,
          );
        }

        final run = await starter(openLedger: lying)
            .runContinuingToCompletion(observer: atEnd(() => lie = true));

        expect(keptOf(run), ContinueKeptReason.rebound);
        expect(setupFile().readAsStringSync(), before);
      },
    );

    test(
      'a_session_that_ends_while_the_record_is_written_replaces_nothing',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);

        final run = await starter(
          temporaryToken: () {
            current = false;
            return '0123456789abcdef';
          },
        ).runContinuingToCompletion();

        expect(keptOf(run), ContinueKeptReason.sessionEnded);
        expect(setupFile().readAsStringSync(), before);
        expect(durableNames().where((n) => n.endsWith('.tmp')), isEmpty);
      },
    );

    test('a_cancel_while_the_final_household_is_asked_keeps_the_record_and_a_retry_finishes_it', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      final held = Completer<void>();
      final release = Completer<String?>();
      final cancel = Completer<void>();
      var asked = 0;

      final running = starter(
        currentHousehold: () {
          // The first answer is the preparation's; the second is the final check, which is held.
          if (++asked == 1) return Future.value(household);
          held.complete();
          return release.future;
        },
      ).runContinuingToCompletion(cancel: cancel.future);
      await held.future;
      cancel.complete();
      await Future<void>.delayed(Duration.zero);
      release.complete(_household);
      final run = await running;

      expect(
        (run.result as RunEnded).stopReason,
        isNull,
        reason: 'it ended clean',
      );
      expect(keptOf(run), ContinueKeptReason.cancelled);
      expect(setupFile().readAsStringSync(), before);
      expect(durableNames().where((n) => n.endsWith('.tmp')), isEmpty);

      final again = await runIt();
      expect(again.completion, isA<ContinueCompleted>());
    });

    test('a_cancel_while_the_record_is_written_replaces_nothing', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      final cancel = Completer<void>();

      final run = await starter(
        temporaryToken: () {
          cancel.complete();
          return '0123456789abcdef';
        },
      ).runContinuingToCompletion(cancel: cancel.future);
      expect(keptOf(run), ContinueKeptReason.cancelled);
      expect(setupFile().readAsStringSync(), before);
      expect(durableNames().where((n) => n.endsWith('.tmp')), isEmpty);
    });

    test('a_record_changed_while_the_run_was_going_is_left_as_it_is', () async {
      await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      late String changed;

      final run = await runIt(
        observer: atEnd(() {
          rewriteSetup((json) => json['since'] = _t0.millisecondsSinceEpoch);
          changed = setupFile().readAsStringSync();
        }),
      );

      expect(keptOf(run), ContinueKeptReason.recordChanged);
      expect(setupFile().readAsStringSync(), changed);
    });

    test('a_record_that_is_already_finished_is_not_written_again', () async {
      await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      late String changed;

      final run = await runIt(
        observer: atEnd(() {
          rewriteSetup((json) => json['state'] = 'complete');
          changed = setupFile().readAsStringSync();
        }),
      );

      expect(keptOf(run), ContinueKeptReason.recordChanged);
      expect(setupFile().readAsStringSync(), changed);
    });

    test(
      'a_record_replaced_before_the_run_starts_stops_it_before_any_work',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        final start = starter();
        final prepared = await start.prepareContinuingToComplete();
        addTearDown(prepared.close);
        rewriteSetup((json) => json['since'] = _t0.millisecondsSinceEpoch);
        final changed = setupFile().readAsStringSync();
        requests.clear();

        await expectLater(
          prepared.backup.run(),
          throwsA(
            isA<BackupRunRefused>().having(
              (e) => e.refusal,
              'refusal',
              BackupRunRefusal.continueChanged,
            ),
          ),
        );

        expect(requests, isEmpty, reason: 'nothing was sent anywhere');
        expect(library.untouched, isTrue, reason: 'the library was not read');
        expect(setupFile().readAsStringSync(), changed);
        expect(changed, isNot(before));
        expect(await lastRunId(), isNull, reason: 'no run row was made');
      },
    );

    test('an_unreadable_record_before_the_run_starts_stops_it', () async {
      await pendingAnna();
      final prepared = await starter().prepareContinuingToComplete();
      addTearDown(prepared.close);
      setupFile().writeAsStringSync('not json');
      requests.clear();

      await expectLater(
        prepared.backup.run(),
        throwsA(
          isA<BackupRunRefused>().having(
            (e) => e.refusal,
            'refusal',
            BackupRunRefusal.setupUnreadable,
          ),
        ),
      );

      expect(library.untouched, isTrue);
      expect(await lastRunId(), isNull);
    });

    test('a_session_that_ended_before_the_run_starts_stops_it', () async {
      await pendingAnna();
      final prepared = await starter().prepareContinuingToComplete();
      addTearDown(prepared.close);
      current = false;

      await expectLater(prepared.backup.run(), throwsA(isA<Object>()));

      expect(library.untouched, isTrue);
      expect(await lastRunId(), isNull);
    });

    test(
      'a_run_that_did_not_start_because_the_lock_is_held_decides_nothing',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1)];
        final lock = await BackupRun.tryStart(
          File('${durable.path}/backup.lock'),
        );
        addTearDown(lock!.finish);

        final run = await runIt();

        expect(run.result, isA<RunNotStarted>());
        expect(keptOf(run), ContinueKeptReason.notRun);
        expect(setupFile().readAsStringSync(), before);
      },
    );

    test(
      'a_library_that_failed_leaves_the_record_and_a_new_run_finishes_it',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);
        library.failAssets = true;

        final broken = await runIt();

        expect(broken.completion, isA<ContinueKept>());
        expect(setupFile().readAsStringSync(), before);

        library.failAssets = false;
        final again = await runIt();
        expect(again.completion, isA<ContinueCompleted>());
      },
    );

    test(
      'a_record_that_cannot_be_written_stays_pending_and_leaves_nothing',
      () async {
        final (_, before) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);
        final blocker = Directory(
          '${durable.path}/backup-setup.json.0123456789abcdef.tmp',
        )..createSync();

        final run = await starter(temporaryToken: () => '0123456789abcdef')
            .runContinuingToCompletion();

        expect(keptOf(run), ContinueKeptReason.notWritten);
        expect(setupFile().readAsStringSync(), before);
        blocker.deleteSync();
        expect((await runIt()).completion, isA<ContinueCompleted>());
      },
    );

    test('videos_the_network_did_not_take_leave_the_record', () async {
      final (_, before) = await pendingAnna(
        policy: const BackupPolicy(cellular: CellularUse.photos),
      );
      library.assetList = [_photo(1), _video(5)];
      conditions = const DeviceConditions(
        network: NetworkState(link: NetworkLink.cellular),
      );

      final run = await runIt();

      expect((run.result as RunEnded).stopReason, isNull);
      expect(keptOf(run), ContinueKeptReason.videosNotRead);
      expect(setupFile().readAsStringSync(), before);
      conditions = _wifi;
      claim([5]);
      expect((await runIt()).completion, isA<ContinueCompleted>());
    });
  });

  group('the judgement of a run result', () {
    /// The steps over the real pending record and ledger, asked about [ended].
    Future<ContinueCompletion> judged(
      RunEnded ended, {
      bool withVideos = true,
      bool stopped = false,
      DeviceFolderConfirmation? confirmation,
      Future<Set<String>> Function(Set<String>)? albums,
    }) async {
      final captured = (await readBackupSetup(durable, scope))!;
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      addTearDown(ledger.close);
      final recorder = ContinueCompletionRecorder();
      await continueLockSteps(
        scope: scope,
        durable: durable,
        captured: captured,
        ledger: ledger,
        currentHousehold: () async => household,
        confirmFolder: (folder) async =>
            confirmation ?? DeviceFolderConfirmed(folder),
        active: () => current,
        recorder: recorder,
        before: () async {},
        assetsOfAlbums: albums,
      ).after!(ended, withVideos: withVideos, stopped: () => stopped);
      return recorder.outcome;
    }

    /// A closed run row of the ledger and the result that reports exactly it.
    Future<RunEnded> closedRun({
      int failed = 0,
      String? stopReason,
      DateTime? retryNotBefore,
      StorageFullStop? storageFull,
      int rowFailed = 0,
    }) async {
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      final id = await ledger.startRun(trigger: 'explicit', at: _t0);
      await ledger.endRun(
        id,
        at: _t0,
        uploaded: 1,
        skipped: 0,
        failed: rowFailed,
        bytes: 10,
      );
      await ledger.close();
      return RunEnded(
        runId: id,
        uploaded: 1,
        skipped: 0,
        failed: failed,
        alreadyBackedUp: 0,
        bytes: 10,
        stopReason: stopReason,
        storageFull: storageFull,
        retryNotBefore: retryNotBefore,
      );
    }

    Future<void> pickAlbums() async {
      await pendingAnna();
      await seedUnfinished('elsewhere');
      setupFile().writeAsStringSync(
        jsonEncode(
          setupJson()
            ..['version'] = 3
            ..['albums'] = ['camera'],
        ),
      );
    }

    test('what_is_left_outside_the_picked_albums_is_not_this_backup', () async {
      await pickAlbums();

      final done = await judged(
        await closedRun(),
        albums: (_) async => {'another'},
      );

      expect(done, isA<ContinueCompleted>());
    });

    test('albums_that_cannot_be_read_keep_what_is_left', () async {
      await pickAlbums();

      final done = await judged(
        await closedRun(),
        albums: (_) async => throw const LibraryPlatformFailed('X'),
      );

      expect((done as ContinueKept).reason, ContinueKeptReason.workLeft);
    });

    test(
      'a_closed_clean_run_that_the_result_reports_finishes_the_record',
      () async {
        await pendingAnna();

        expect(await judged(await closedRun()), isA<ContinueCompleted>());
      },
    );

    test(
      'a_stop_reason_a_failed_item_or_a_wait_each_keep_the_record',
      () async {
        final (_, before) = await pendingAnna();

        for (final (ended, reason) in [
          (await closedRun(stopReason: 'offline'), ContinueKeptReason.stopped),
          (await closedRun(failed: 1), ContinueKeptReason.itemsFailed),
          (
            await closedRun(retryNotBefore: _t0),
            ContinueKeptReason.retryWaiting,
          ),
          (
            await closedRun(
              storageFull: const StorageFullStop(
                StorageScope.account,
                Duration(hours: 1),
              ),
            ),
            ContinueKeptReason.retryWaiting,
          ),
        ]) {
          final outcome = await judged(ended);
          expect((outcome as ContinueKept).reason, reason);
        }
        expect(setupFile().readAsStringSync(), before);
      },
    );

    test('a_result_the_ledger_row_does_not_confirm_keeps_the_record', () async {
      final (_, before) = await pendingAnna();
      final clean = await closedRun();
      final other = RunEnded(
        runId: clean.runId,
        uploaded: 2,
        skipped: 0,
        failed: 0,
        alreadyBackedUp: 0,
        bytes: 10,
        stopReason: null,
      );
      final failedRow = await closedRun(rowFailed: 1);
      final missing = RunEnded(
        runId: 99,
        uploaded: 1,
        skipped: 0,
        failed: 0,
        alreadyBackedUp: 0,
        bytes: 10,
        stopReason: null,
      );

      for (final ended in [other, failedRow, missing]) {
        final outcome = await judged(ended);
        expect(
          (outcome as ContinueKept).reason,
          ContinueKeptReason.runNotRecorded,
        );
      }
      expect(setupFile().readAsStringSync(), before);
    });

    test(
      'a_row_that_is_not_ended_is_refused_even_with_the_same_counts',
      () async {
        final (_, before) = await pendingAnna();
        final reported = await closedRun();
        final ledger = await openExistingBackupLedger(
          File('${durable.path}/$backupLedgerFileName'),
          scope,
        );
        await ledger.database.customStatement(
          'UPDATE run SET ended_at = NULL WHERE id = ?',
          [reported.runId],
        );
        await ledger.close();

        final outcome = await judged(reported);

        expect(
          (outcome as ContinueKept).reason,
          ContinueKeptReason.runNotRecorded,
        );
        expect(setupFile().readAsStringSync(), before);
      },
    );

    test('a_stop_that_came_after_the_run_ended_keeps_the_record', () async {
      final (_, before) = await pendingAnna();

      final outcome = await judged(await closedRun(), stopped: true);

      expect((outcome as ContinueKept).reason, ContinueKeptReason.cancelled);
      expect(setupFile().readAsStringSync(), before);
    });

    test('a_run_the_row_shows_open_or_stopped_is_not_evidence', () async {
      await pendingAnna();
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      final open = await ledger.startRun(trigger: 'explicit', at: _t0);
      final stopped = await ledger.startRun(trigger: 'explicit', at: _t0);
      await ledger.endRun(
        stopped,
        at: _t0,
        uploaded: 0,
        skipped: 0,
        failed: 0,
        bytes: 0,
        stopReason: 'offline',
      );
      await ledger.close();

      for (final id in [open, stopped]) {
        final outcome = await judged(
          RunEnded(
            runId: id,
            uploaded: 0,
            skipped: 0,
            failed: 0,
            alreadyBackedUp: 0,
            bytes: 0,
            stopReason: null,
          ),
        );
        expect(
          (outcome as ContinueKept).reason,
          ContinueKeptReason.runNotRecorded,
        );
      }
    });
  });

  group('the folder is looked at once more when the record is finished', () {
    /// Calls [then] after the run has ended and before its judgement, and arms [afterEnd]: from
    /// then on, what Files is asked is recorded.
    final afterEnd = <String>[];
    RunObserver changeAtEnd(void Function() then) {
      return atEnd(() {
        afterEnd.clear();
        files.before = (seen) async =>
            afterEnd.add('${seen.method} ${seen.path}');
        then();
      });
    }

    setUp(afterEnd.clear);

    Future<(ContinuedRun, FakeNode, String)> runChanging(
      void Function(FakeNode folder) change,
    ) async {
      final (folder, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      final run = await starter().runContinuingToCompletion(
        observer: changeAtEnd(() => change(folder)),
      );
      return (run, folder, before);
    }

    test(
      'an_unchanged_folder_is_asked_about_once_and_finishes_the_record',
      () async {
        final (folder, _) = await pendingAnna();
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);

        final run = await starter().runContinuingToCompletion(
          observer: changeAtEnd(() {}),
        );

        expect(run.completion, isA<ContinueCompleted>());
        expect(afterEnd, isNotEmpty, reason: 'the folder was looked at');
        expect(
          afterEnd.where(
            (r) => r.contains(folder.uuid) && r.contains('children'),
          ),
          isEmpty,
          reason: 'its files were not listed again',
        );
      },
    );

    test(
      'a_folder_renamed_after_the_run_keeps_the_record_and_a_retry_finishes_it',
      () async {
        final (run, folder, before) = await runChanging(
          (f) => f.name = 'Elsewhere',
        );

        expect(keptOf(run), ContinueKeptReason.folderChanged);
        expect((run.result as RunEnded).stopReason, isNull);
        expect(setupFile().readAsStringSync(), before);
        folder.name = anna;
        expect((await runIt()).completion, isA<ContinueCompleted>());
      },
    );

    test('a_folder_deleted_after_the_run_keeps_the_record', () async {
      final (run, _, before) = await runChanging(files.delete);

      expect(keptOf(run), ContinueKeptReason.folderChanged);
      expect(setupFile().readAsStringSync(), before);
    });

    test(
      'a_folder_moved_out_of_photos_after_the_run_keeps_the_record',
      () async {
        final (run, _, before) = await runChanging(
          (f) => f.parent = files.root.id,
        );

        expect(keptOf(run), ContinueKeptReason.folderChanged);
        expect(setupFile().readAsStringSync(), before);
      },
    );

    test('a_folder_shared_after_the_run_keeps_the_record_until_it_is_private_again', () async {
      final (run, folder, before) = await runChanging(
        (f) => files.grants.add(f.id),
      );

      expect(keptOf(run), ContinueKeptReason.folderShared);
      expect(setupFile().readAsStringSync(), before);
      files.grants.remove(folder.id);
      expect((await runIt()).completion, isA<ContinueCompleted>());
    });

    test('a_public_link_on_photos_after_the_run_keeps_the_record', () async {
      final (run, _, before) = await runChanging(
        (_) => files.publicLinks.add(photosFolder().id),
      );

      expect(keptOf(run), ContinueKeptReason.folderShared);
      expect(setupFile().readAsStringSync(), before);
    });

    test(
      'files_that_cannot_be_reached_keep_the_record_and_a_retry_finishes_it',
      () async {
        final (run, _, before) = await runChanging(
          (_) =>
              files.intercept = (_) =>
                  files.refuse(503, 'urn:stube:problem:core:unavailable'),
        );

        expect(keptOf(run), ContinueKeptReason.folderUnavailable);
        expect(setupFile().readAsStringSync(), before);
        files.intercept = null;
        expect((await runIt()).completion, isA<ContinueCompleted>());
      },
    );

    test('an_answer_that_does_not_hold_up_keeps_the_record', () async {
      final (run, _, before) = await runChanging(
        (_) => files.intercept = (_) => files.answer(200, {'unexpected': 1}),
      );

      expect(keptOf(run), ContinueKeptReason.folderUnverified);
      expect(setupFile().readAsStringSync(), before);
    });

    test('a_session_lost_while_the_folder_is_asked_keeps_the_record', () async {
      final (folder, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      final reached = Completer<void>();
      final release = Completer<void>();
      final running = starter().runContinuingToCompletion(
        observer: atEnd(() {
          files.before = (_) async {
            if (!reached.isCompleted) reached.complete();
            await release.future;
          };
        }),
      );
      await reached.future;
      current = false;
      release.complete();
      final run = await running;

      expect(keptOf(run), ContinueKeptReason.sessionEnded);
      expect(setupFile().readAsStringSync(), before);
      expect(folder.live, isTrue);
    });

    test('a_cancel_while_the_folder_is_asked_wins_over_what_it_finds_and_a_retry_finishes_it', () async {
      final (folder, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      final reached = Completer<void>();
      final release = Completer<void>();
      final cancel = Completer<void>();
      final running = starter().runContinuingToCompletion(
        cancel: cancel.future,
        observer: atEnd(() {
          files.before = (_) async {
            if (!reached.isCompleted) reached.complete();
            await release.future;
          };
        }),
      );
      await reached.future;
      cancel.complete();
      await Future<void>.delayed(Duration.zero);
      folder.name = 'Elsewhere';
      release.complete();
      final run = await running;

      expect((run.result as RunEnded).stopReason, isNull);
      expect(keptOf(run), ContinueKeptReason.cancelled);
      expect(setupFile().readAsStringSync(), before);
      folder.name = anna;
      files.before = null;
      expect((await runIt()).completion, isA<ContinueCompleted>());
    });

    test('a_cancel_that_comes_after_the_commit_changes_nothing', () async {
      await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);
      final cancel = Completer<void>();

      final run = await starter().runContinuingToCompletion(
        cancel: cancel.future,
      );
      cancel.complete();
      await Future<void>.delayed(Duration.zero);

      expect(run.completion, isA<ContinueCompleted>());
      expect(setupJson()['state'], 'complete', reason: 'there is no rollback');
    });
  });

  group('unsettled work', () {
    test('an_unsettled_resource_in_range_leaves_the_record', () async {
      final (_, before) = await pendingAnna();
      await seedUnfinished('gone-photo');
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);

      final run = await runIt();

      expect(keptOf(run), ContinueKeptReason.workLeft);
      expect(setupFile().readAsStringSync(), before);
    });

    test('a_resource_dated_before_the_start_day_is_not_this_backup', () async {
      await pendingAnna(since: _t0.add(const Duration(days: 20)));
      await seedUnfinished('old-photo', at: _t0.add(const Duration(days: 3)));
      library.assetList = [_photo(30)];
      claim([30]);

      expect((await runIt()).completion, isA<ContinueCompleted>());
    });

    test('a_video_the_policy_leaves_out_is_not_this_backup', () async {
      await pendingAnna(policy: const BackupPolicy(includeVideos: false));
      await seedUnfinished('old-video', resource: 'video');
      library.assetList = [_photo(1)];

      expect((await runIt()).completion, isA<ContinueCompleted>());
    });

    test('a_video_the_policy_takes_is_unsettled_work', () async {
      final (_, before) = await pendingAnna();
      await seedUnfinished('old-video', resource: 'video');
      library.assetList = [_photo(1)];

      final run = await runIt();

      expect(keptOf(run), ContinueKeptReason.workLeft);
      expect(setupFile().readAsStringSync(), before);
    });
  });

  group('a preparation bound to what the person confirmed', () {
    final since = DateTime(2026, 3, 5);
    const policy = BackupPolicy(
      cellular: CellularUse.photos,
      pauseOnBatterySaver: false,
    );

    ContinueBinding bindingOf(
      FakeNode folder, {
      AccountScope? forScope,
      String? id,
      String? name,
      BackupPolicy? withPolicy,
      DateTime? from,
      bool allTime = false,
      String? inHousehold,
    }) => ContinueBinding(
      scope: forScope ?? scope,
      folder: ExistingDeviceFolder(
        id: id ?? folder.id,
        name: name ?? folder.name,
      ),
      policy: withPolicy ?? policy,
      since: allTime ? null : (from ?? since),
      household: inHousehold ?? _household,
    );

    test(
      'the_matching_submission_runs_and_finishes_and_the_ledger_is_released',
      () async {
        final (folder, _) = await pendingAnna(policy: policy, since: since);
        library.assetList = [_photo(1), _photo(3)];
        claim([3]);

        final run = await starter().runContinuingToCompletion(
          binding: bindingOf(folder),
        );

        expect(run.completion, isA<ContinueCompleted>());
        expect(setupJson()['state'], 'complete');
        expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
        expect([for (final g in gates) g.closes], [1], reason: 'released once');
      },
    );

    test('the_same_start_instant_in_another_zone_is_the_same_day', () async {
      final (folder, _) = await pendingAnna(policy: policy, since: since);
      library.assetList = [_photo(1)];

      final run = await starter().runContinuingToCompletion(
        binding: bindingOf(folder, from: since.toUtc()),
      );

      expect(run.completion, isA<ContinueCompleted>());
    });

    test('a_start_of_all_time_matches_an_all_time_record', () async {
      final (folder, _) = await pendingAnna(policy: policy);
      library.assetList = [_photo(1)];

      final run = await starter().runContinuingToCompletion(
        binding: bindingOf(folder, allTime: true),
      );

      expect(run.completion, isA<ContinueCompleted>());
    });

    Future<void> expectMismatch(
      FakeNode folder,
      ContinueBinding binding,
      String before,
    ) async {
      await expectLater(
        starter().prepareContinuingToComplete(binding: binding),
        throwsA(
          isA<BackupRunRefused>().having(
            (e) => e.refusal,
            'refusal',
            BackupRunRefusal.continueBindingMismatch,
          ),
        ),
      );
      expect(requests, isEmpty, reason: 'no request, not even the household');
      expect(gates, isEmpty, reason: 'the ledger was never opened');
      expect(library.untouched, isTrue);
      expect(setupFile().readAsStringSync(), before);
      expect(await lastRunId(), isNull);
    }

    test('anything_other_than_the_record_is_refused_before_any_work', () async {
      final (folder, before) = await pendingAnna(policy: policy, since: since);
      final other = backupScopeFor(_origin, 'stube:identity:account:bea');
      final variants = <String, ContinueBinding>{
        'account': bindingOf(folder, forScope: other),
        'folder id': bindingOf(
          folder,
          id: 'stube:files:folder:00000000-0000-4000-8000-000000000042',
        ),
        'folder name': bindingOf(folder, name: 'Pixel 6'),
        'cellular': bindingOf(
          folder,
          withPolicy: const BackupPolicy(
            cellular: CellularUse.photosAndVideos,
            pauseOnBatterySaver: false,
          ),
        ),
        'battery saver': bindingOf(
          folder,
          withPolicy: const BackupPolicy(cellular: CellularUse.photos),
        ),
        'charging': bindingOf(
          folder,
          withPolicy: const BackupPolicy(
            cellular: CellularUse.photos,
            pauseOnBatterySaver: false,
            onlyWhileCharging: true,
          ),
        ),
        'videos': bindingOf(
          folder,
          withPolicy: const BackupPolicy(
            cellular: CellularUse.photos,
            pauseOnBatterySaver: false,
            includeVideos: false,
          ),
        ),
        'start day': bindingOf(
          folder,
          from: since.add(const Duration(days: 1)),
        ),
        'all time': bindingOf(folder, allTime: true),
        'household': bindingOf(folder, inHousehold: _other),
      };

      for (final entry in variants.entries) {
        await expectMismatch(folder, entry.value, before);
      }
    });

    test('a_dated_record_is_not_taken_for_all_time_and_the_reverse', () async {
      final (folder, before) = await pendingAnna(policy: policy);

      await expectMismatch(folder, bindingOf(folder), before);
    });

    test(
      'a_record_replaced_after_the_preparation_stops_the_run_before_any_work',
      () async {
        final (folder, _) = await pendingAnna(policy: policy, since: since);
        library.assetList = [_photo(1), _photo(3)];
        final prepared = await starter().prepareContinuingToComplete(
          binding: bindingOf(folder),
        );
        rewriteSetup(
          (json) => json['since'] = since
              .add(const Duration(days: 1))
              .millisecondsSinceEpoch,
        );
        final changed = setupFile().readAsStringSync();
        requests.clear();

        await expectLater(
          prepared.backup.run(),
          throwsA(
            isA<BackupRunRefused>().having(
              (e) => e.refusal,
              'refusal',
              BackupRunRefusal.continueChanged,
            ),
          ),
        );
        await prepared.close();

        expect(requests, isEmpty);
        expect(library.untouched, isTrue);
        expect(setupFile().readAsStringSync(), changed);
        expect(await lastRunId(), isNull);
        expect([for (final g in gates) g.closes], [1]);
      },
    );

    test('a_record_finished_by_someone_else_after_the_preparation_is_not_written_again', () async {
      final (folder, _) = await pendingAnna(policy: policy, since: since);
      library.assetList = [_photo(1)];
      late String changed;

      final run = await starter().runContinuingToCompletion(
        binding: bindingOf(folder),
        observer: atEnd(() {
          rewriteSetup((json) => json['state'] = 'complete');
          changed = setupFile().readAsStringSync();
        }),
      );

      expect(keptOf(run), ContinueKeptReason.recordChanged);
      expect(setupFile().readAsStringSync(), changed);
    });
  });

  group('everything else is as it was', () {
    test('the_ordinary_continue_run_still_leaves_the_record_pending', () async {
      final (_, before) = await pendingAnna();
      library.assetList = [_photo(1), _photo(3)];
      claim([3]);

      final result = await starter().runContinuing();

      expect((result as RunEnded).stopReason, isNull);
      expect(setupFile().readAsStringSync(), before);
    });

    test('a_device_set_up_the_ordinary_way_is_run_without_any_step', () async {
      await register();
      final record = setupFile().readAsStringSync();
      library.assetList = [_photo(1)];
      claim([1]);

      final result = await starter().run();

      expect((result as RunEnded).stopReason, isNull);
      expect(setupFile().readAsStringSync(), record);
      expect(jsonDecode(record), containsPair('version', 1));
    });

    test('the_ordinary_start_still_refuses_a_pending_continue', () async {
      await pendingAnna();

      await expectLater(
        starter().run,
        throwsA(
          isA<BackupRunRefused>().having(
            (e) => e.refusal,
            'refusal',
            BackupRunRefusal.setupUnfinished,
          ),
        ),
      );
    });
  });
}
