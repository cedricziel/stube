// The start of a pending Continue (mobile-apps 17.2): the durable record #1164 wrote and the
// existing, bound ledger are all the run is built from. The record must be a pending Continue of
// this account, its household, device, folder id and name must be the ledger device's and the
// session's, and anything incomplete or mismatched is a refusal that creates nothing. The
// ordinary start still refuses a pending setup. Real session, real ledger file, real
// registration (`BackupRegistrar`) to make the state; the servers are fakes.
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
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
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

  bool get untouched => enumerations == 0 && opened.isEmpty && accessAsked == 0;

  @override
  Future<LibraryAccess> access() async {
    accessAsked++;
    return LibraryAccess.full;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    yield* Stream.fromIterable(assetList);
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened.add(localId);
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
  int? replaceRead;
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
    if (statement.contains('FROM "device"') && reads == replaceRead) {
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
  );

  Future<BackupRunRefused> refusalOf(Future<Object?> Function() action) async {
    try {
      await action();
    } on BackupRunRefused catch (e) {
      return e;
    }
    fail('expected the run start to be refused');
  }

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

  /// Nothing was touched by a refused start: no request, the library never opened, no staging
  /// folder, no run row and the record exactly as it was.
  Future<void> expectZeroWork({String? recordBefore}) async {
    for (final gate in gates) {
      expect(
        gate.closes,
        1,
        reason: 'every ledger that was opened closed once',
      );
    }
    expect(requests, isEmpty, reason: 'nothing was sent anywhere');
    expect(library.untouched, isTrue, reason: 'the library was not touched');
    expect(
      durableNames().where(
        (n) => n != 'ledger.sqlite' && n != 'backup-setup.json',
      ),
      isEmpty,
      reason: 'no staging folder or lock',
    );
    if (recordBefore != null) {
      expect(setupFile().readAsStringSync(), recordBefore);
    }
    if (File('${durable.path}/$backupLedgerFileName').existsSync()) {
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      expect(await ledger.run(1), isNull, reason: 'no run row');
      await ledger.close();
    }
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

  const folderId = 'stube:files:folder:00000000-0000-4000-8000-000000000003';

  /// A pending Continue record written by hand, for what the registration would never leave.
  void writePending({
    String state = 'pending',
    int version = 2,
    String deviceId = 'dev-1',
    String name = anna,
    String household = _household,
    String folder = folderId,
  }) {
    setupFile().createSync(recursive: true);
    setupFile().writeAsStringSync(
      jsonEncode({
        'version': version,
        'state': state,
        'server': scope.server,
        'account': scope.account,
        'deviceId': deviceId,
        'deviceName': name,
        'household': household,
        if (version == 2) ...{
          'mode': 'continue',
          'continueFolderId': folder,
          'continueFolderName': name,
        },
        'policy': {
          'cellular': 'never',
          'pauseOnBatterySaver': true,
          'onlyWhileCharging': false,
          'includeVideos': true,
        },
        'since': null,
        'confirmedAt': _t0.millisecondsSinceEpoch,
      }),
    );
  }

  /// A ledger file written by hand with the devices given as (id, name, household, folder).
  Future<void> writeLedger(
    List<(String, String, String, String?)> devices,
  ) async {
    durable.createSync(recursive: true);
    final path = '${durable.path}/$backupLedgerFileName';
    if (File(path).existsSync()) File(path).deleteSync();
    final ledger = await createBackupLedger(File(path), scope);
    for (final (id, name, home, folder) in devices) {
      await ledger.registerDevice(
        id: id,
        owner: scope,
        household: home,
        name: name,
        createdAt: _t0,
        rootFolderId: folder,
      );
    }
    await ledger.close();
  }

  Future<void> stage({
    String? setupName,
    List<(String, String, String, String?)>? devices,
  }) async {
    writePending(name: setupName ?? anna);
    await writeLedger(devices ?? [('dev-1', anna, _household, folderId)]);
  }

  Future<BackupRunRefused> refused() =>
      refusalOf(() => starter().prepareContinuing());

  group('a pending Continue', () {
    test(
      'continues_the_bound_folder_with_the_recorded_policy_and_start_day',
      () async {
        final folder = folderHolding([1, 2]);
        await continueIt(
          folder,
          policy: const BackupPolicy(includeVideos: false),
          since: _t0.add(const Duration(days: 2)),
        );
        final record = setupFile().readAsStringSync();
        library.assetList = [_photo(3), _video(4), _photo(2), _photo(1)];
        claim([3]);

        final result = await starter().runContinuing() as RunEnded;

        expect(
          (result.uploaded, result.alreadyBackedUp, result.stopReason),
          (1, 1, null),
        );
        expect(library.opened.toSet(), {'p2', 'p3'});
        final row = (await ledgerDevices()).single;
        expect(
          (row.id, row.name, row.rootFolderId),
          ('dev-1', anna, folder.id),
        );
        expect([for (final n in files.filesIn(folder.id)) n.name]..sort(), [
          'IMG_3.jpg',
          'Server 1.jpg',
          'Server 2.jpg',
        ]);
        expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
        expect(
          setupFile().readAsStringSync(),
          record,
          reason: 'it stays pending: nothing finishes it here',
        );
      },
    );

    test('a_restart_goes_on_from_the_same_record', () async {
      final folder = folderHolding([1]);
      await continueIt(folder);
      final record = setupFile().readAsStringSync();
      library.assetList = [_photo(2), _photo(1)];
      claim([2]);
      conditions = const DeviceConditions(
        network: NetworkState(link: NetworkLink.none),
      );
      final first = await starter().runContinuing() as RunEnded;
      expect(first.stopReason, 'offline');
      expect(setupFile().readAsStringSync(), record);

      conditions = _wifi;
      final second = await starter().runContinuing() as RunEnded;

      expect((second.uploaded, second.alreadyBackedUp), (1, 1));
      expect(setupFile().readAsStringSync(), record);
      expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
    });

    test('the_target_is_the_exact_chosen_folder_by_id_and_name', () async {
      final folder = folderHolding([1]);
      await continueIt(folder);
      library.assetList = [_photo(1)];
      final prepared = await starter().prepareContinuing();
      addTearDown(prepared.close);
      folder.name = 'Renamed';

      final result = await prepared.backup.run() as RunEnded;

      expect(result.stopReason, 'folder-changed');
      expect(library.opened, isEmpty);
      expect(files.requests('POST'), isEmpty);
    });

    test('the_ordinary_start_still_refuses_it', () async {
      await continueIt(folderHolding([1]));
      final before = setupFile().readAsStringSync();

      final refusal = await refusalOf(() => starter().prepare());
      final again = await refusalOf(() => starter().run());

      expect(refusal.refusal, BackupRunRefusal.setupUnfinished);
      expect(again.refusal, BackupRunRefusal.setupUnfinished);
      await expectZeroWork(recordBefore: before);
    });

    test('an_ordinary_registered_device_runs_as_before', () async {
      await register();
      library.assetList = [_photo(1)];
      claim([1]);

      final result = await starter().run() as RunEnded;

      expect(result.uploaded, 1);
      expect(files.folderAt('Photos/Pixel 8'), isNotNull);
    });
  });

  group('what is not a pending Continue', () {
    test('a_complete_new_device_is_refused', () async {
      await register();
      final before = setupFile().readAsStringSync();

      final r = await refused();

      expect(r.refusal, BackupRunRefusal.continueNotPending);
      await expectZeroWork(recordBefore: before);
    });

    test('a_pending_new_device_is_refused', () async {
      writePending(version: 1);
      await writeLedger([('dev-1', anna, _household, folderId)]);
      final before = setupFile().readAsStringSync();

      final r = await refused();

      expect(r.refusal, BackupRunRefusal.continueNotPending);
      await expectZeroWork(recordBefore: before);
    });

    test('a_finished_continue_is_refused_here', () async {
      writePending(state: 'complete');
      await writeLedger([('dev-1', anna, _household, folderId)]);
      final before = setupFile().readAsStringSync();

      final r = await refused();

      expect(r.refusal, BackupRunRefusal.continueNotPending);
      await expectZeroWork(recordBefore: before);
    });

    test('no_record_creates_nothing', () async {
      final r = await refused();

      expect(r.refusal, BackupRunRefusal.setupMissing);
      expect(durable.existsSync(), isFalse);
      await expectZeroWork();
    });

    test('an_unreadable_record_is_kept', () async {
      durable.createSync(recursive: true);
      setupFile().writeAsStringSync('not json');

      final r = await refused();

      expect(r.refusal, BackupRunRefusal.setupUnreadable);
      await expectZeroWork(recordBefore: 'not json');
    });

    test('a_record_of_another_account_is_unreadable', () async {
      await stage();
      rewriteSetup((m) => m['account'] = 'stube:identity:account:bo');
      final before = setupFile().readAsStringSync();

      final r = await refused();

      expect(r.refusal, BackupRunRefusal.setupUnreadable);
      await expectZeroWork(recordBefore: before);
    });
  });

  group('the household, the device and the folder must all agree', () {
    Future<void> expectRefused(
      BackupRunRefusal refusal, {
      bool ledger = true,
    }) async {
      final before = setupFile().readAsStringSync();
      final r = await refused();
      expect(r.refusal, refusal);
      await expectZeroWork(recordBefore: before);
      expect(
        File('${durable.path}/$backupLedgerFileName').existsSync(),
        ledger,
        reason: 'no ledger was created or removed',
      );
    }

    test('a_record_of_another_household', () async {
      await stage();
      rewriteSetup((m) => m['household'] = _other);
      await expectRefused(BackupRunRefusal.householdChanged);
    });

    test('a_server_whose_current_household_is_another', () async {
      await stage();
      household = _other;
      await expectRefused(BackupRunRefusal.householdChanged);
    });

    test('a_household_the_server_cannot_name', () async {
      await stage();
      household = null;
      await expectRefused(BackupRunRefusal.householdUnknown);
    });

    test('a_session_bound_to_no_household', () async {
      await stage();
      session = await sessionFor(bound: null);
      await expectRefused(BackupRunRefusal.householdUnknown);
    });

    test('a_session_bound_to_another_household', () async {
      await stage();
      session = await sessionFor(bound: _other);
      await expectRefused(BackupRunRefusal.householdChanged);
    });

    test('a_record_without_its_ledger_creates_none', () async {
      writePending();
      await expectRefused(BackupRunRefusal.enrollmentMissing, ledger: false);
    });

    test('several_devices', () async {
      await stage(
        devices: [
          ('dev-1', anna, _household, folderId),
          ('dev-2', 'Bo', _household, null),
        ],
      );
      await expectRefused(BackupRunRefusal.enrollmentUnresolved);
    });

    test('another_device_than_the_records', () async {
      await stage(devices: [('dev-2', anna, _household, folderId)]);
      await expectRefused(BackupRunRefusal.deviceMismatch);
    });

    test('a_device_of_another_household_than_the_record', () async {
      await stage(devices: [('dev-1', anna, _other, folderId)]);
      await expectRefused(BackupRunRefusal.householdChanged);
    });

    test('a_device_without_a_folder_is_never_given_one', () async {
      await stage(devices: [('dev-1', anna, _household, null)]);
      await expectRefused(BackupRunRefusal.folderMissing);
    });

    test('a_device_bound_to_another_folder', () async {
      await stage(
        devices: [
          (
            'dev-1',
            anna,
            _household,
            'stube:files:folder:00000000-0000-4000-8000-000000000004',
          ),
        ],
      );
      await expectRefused(BackupRunRefusal.continueFolderMismatch);
    });

    test('a_device_named_other_than_the_folder', () async {
      await stage(devices: [('dev-1', 'Bo', _household, folderId)]);
      await expectRefused(BackupRunRefusal.continueFolderMismatch);
    });
  });

  group('a session that ends while the Continue is prepared', () {
    test('before_anything', () async {
      await stage();
      current = false;

      final r = await refused();

      expect(r.refusal, BackupRunRefusal.sessionEnded);
      await expectZeroWork();
    });

    test('while_the_server_is_asked_for_the_household', () async {
      await stage();
      final gate = Completer<void>();
      final asked = Completer<void>();
      var opens = 0;
      final running = refusalOf(
        () => starter(
          currentHousehold: () async {
            asked.complete();
            await gate.future;
            return household;
          },
          openLedger: (f, s) {
            opens++;
            return openExistingBackupLedger(f, s);
          },
        ).prepareContinuing(),
      );
      await asked.future;

      current = false;
      gate.complete();
      final r = await running;

      expect(r.refusal, BackupRunRefusal.sessionEnded);
      expect(opens, 0);
      await expectZeroWork();
    });

    test('while_the_devices_are_read_the_ledger_is_closed_again', () async {
      await stage();
      final gate = _DevicesGate();
      late BackupLedger opened;
      final running = refusalOf(
        () => starter(
          openLedger: (file, scope) async {
            gates.add(gate);
            opened = await BackupLedger.open(
              NativeDatabase(file).interceptWith(gate),
              scope,
            );
            gate.hold = Completer<void>();
            return opened;
          },
        ).prepareContinuing(),
      );
      await gate.reached.future;

      current = false;
      gate.hold!.complete();
      final r = await running;

      expect(r.refusal, BackupRunRefusal.sessionEnded);
      await expectLater(opened.devices(), throwsA(anything));
      await expectZeroWork();
    });

    test('at_every_check_nothing_further_is_done', () async {
      await stage();
      for (var n = 1; n <= 5; n++) {
        var asked = 0;
        gates.clear();
        final r = await refusalOf(
          () => starter(isCurrent: () => ++asked < n).prepareContinuing(),
        );
        expect(r.refusal, BackupRunRefusal.sessionEnded, reason: 'check $n');
        for (final g in gates) {
          expect(g.closes, 1, reason: 'check $n');
        }
        expect(requests, isEmpty);
        expect(library.untouched, isTrue);
      }
    });
  });
}
