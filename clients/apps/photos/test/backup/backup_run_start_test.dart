// The start of a run (mobile-apps 17.1): what registration persisted is what the run is given.
// A complete setup record of this account and device, a ledger device of the same household and
// scope, the session's household and the server's current one must all agree; the confirmed
// policy and start day are read once and handed to the foreground backup. Anything else is a
// refusal before the library, the ledger's runs, Files or an upload were touched. Real session,
// real ledger file, real registration (`BackupRegistrar`) to make the state; the servers are
// fakes.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter/foundation.dart'
    show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/background_backup.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/backup_run_start.dart';
import 'package:photos/backup/current_household.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';
import 'support/fake_native_uploads.dart';

final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _household = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _other = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';
final _t0 = DateTime.utc(2026, 3, 1);
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));
const _cellular = DeviceConditions(
  network: NetworkState(link: NetworkLink.cellular),
);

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
    Future<http.Response> Function(http.Request)? tokenEndpoint,
  }) async {
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: account,
      server: _origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient(
        tokenEndpoint ?? (_) async => http.Response('{}', 500),
      ),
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
    NativeUploads? native,
    Future<String?> Function() Function(http.Client)? householdOver,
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
    householdOver: householdOver,
    openLedger: openLedger ?? countingOpen,
    stagingSpace: _Space(),
    nativeUploads: native,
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

  void writeCompleteSetup() {
    setupFile().writeAsStringSync(
      jsonEncode({
        'version': 1,
        'state': 'complete',
        'server': scope.server,
        'account': scope.account,
        'deviceId': 'dev-1',
        'deviceName': 'Pixel 8',
        'household': _household,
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

  void claim(Iterable<int> ns) {
    for (final n in ns) {
      files.claimed.add(_hashOf(_bytes(n)));
    }
  }

  List<String> filed() => [
    for (final n in files.nodes.values)
      if (n.kind == 'file' && n.live) n.name,
  ];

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

  late bool refusesSignIn;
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
    refusesSignIn = false;
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      if (refusesSignIn) {
        await body.drain<void>();
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              '{"type":"urn:stube:problem:unauthenticated","status":401}',
            ),
          ),
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }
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
    conditions = _wifi;
    ids = 0;
    gates.clear();
  });
  tearDown(() => dir.delete(recursive: true));

  group('a server that refuses the sign-in', () {
    test('at_the_household_read_ends_the_run_and_signs_nobody_out', () async {
      await register();
      library.assetList = [_photo(1)];
      var signedOut = 0;
      session = await sessionFor(
        tokenEndpoint: (_) async => http.Response(
          '{"access_token":"fresh","refresh_token":"r","expires_in":3600}',
          200,
        ),
      );
      refusesSignIn = true;

      final result =
          await starter(
                householdOver: (client) => currentHouseholdReader(
                  session: session,
                  httpClient: client,
                  isCurrent: () => true,
                  onAuthenticationFailure: (_) async => signedOut++,
                ),
              ).run()
              as RunEnded;

      expect((result.stopReason, result.failed), ('sign-in-refused', 0));
      expect((requests.length, signedOut), (2, 0));
      expect(library.opened, isEmpty);
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      expect((await ledger.run(result.runId))!.stopReason, 'sign-in-refused');
      await ledger.close();
    });
  });

  group('a registered device', () {
    test('runs_with_the_confirmed_start_day_and_policy', () async {
      await register(
        since: _t0.add(const Duration(days: 3)),
        policy: const BackupPolicy(includeVideos: false),
      );
      library.assetList = [_photo(5), _photo(1), _photo(4), _video(6)];
      claim([4, 5]);

      final result = await starter().run() as RunEnded;

      expect((result.uploaded, result.stopReason), (2, null));
      expect(filed().toSet(), {'IMG_5.jpg', 'IMG_4.jpg'});
      expect(library.opened.toSet(), {
        'p5',
        'p4',
      }, reason: 'older photos and videos are never read');
      expect(
        files.folderAt('Photos/Pixel 8')!.id,
        (await ledgerDevices()).single.rootFolderId,
      );
      for (final r in requests) {
        expect(r.headers['authorization'], 'Bearer active-token');
      }
    });

    test('the_confirmed_policy_holds_on_the_network_it_names', () async {
      await register(); // wifi only, the default
      library.assetList = [_photo(1)];
      claim([1]);
      conditions = _cellular;

      final result = await starter().run() as RunEnded;

      expect((result.uploaded, result.stopReason), (0, 'waiting-for-wifi'));
      expect(library.untouched, isTrue);
    });

    test('no_start_day_is_all_time', () async {
      await register();
      library.assetList = [_photo(1), _photo(2)];
      claim([1, 2]);

      final result = await starter().run() as RunEnded;

      expect(result.uploaded, 2);
    });

    test('the_record_is_read_once_when_the_run_is_prepared', () async {
      await register(since: _t0.add(const Duration(days: 3)));
      library.assetList = [_photo(1), _photo(4)];
      claim([1, 4]);
      final prepared = await starter().prepare();
      addTearDown(prepared.close);

      setupFile().writeAsStringSync('not json');
      final result = await prepared.backup.run() as RunEnded;

      expect(result.uploaded, 1, reason: 'the captured start day held');
      expect(filed(), ['IMG_4.jpg']);
    });

    test(
      'a_second_run_after_the_first_is_prepared_again_from_the_record',
      () async {
        await register(since: _t0.add(const Duration(days: 3)));
        library.assetList = [_photo(4)];
        claim([4]);
        await starter().run();

        rewriteSetup((m) => m['since'] = null);
        library.assetList = [_photo(1)];
        claim([1]);
        final second = await starter().run() as RunEnded;

        expect(second.uploaded, 1, reason: 'the new record counted');
      },
    );

    test('the_ledger_is_closed_when_the_run_ends', () async {
      await register();
      late BackupLedger opened;
      final start = starter(
        openLedger: (file, scope) async =>
            opened = await openExistingBackupLedger(file, scope),
      );

      await start.run();

      await expectLater(opened.devices(), throwsA(anything));
    });
  });

  group('a setup that is not there or not finished', () {
    test('nothing_on_disk_is_refused_and_nothing_is_created', () async {
      final refused = await refusalOf(() => starter().prepare());

      expect(refused.refusal, BackupRunRefusal.setupMissing);
      expect(
        Directory(directories.directoryFor(_origin, _account).path)
            .existsSync(),
        isFalse,
        reason: 'not even the account folder',
      );
      expect(requests, isEmpty);
      expect(library.untouched, isTrue);
    });

    test('a_ledger_without_a_record_is_refused', () async {
      await register();
      setupFile().deleteSync();
      requests.clear();

      final refused = await refusalOf(() => starter().prepare());

      expect(refused.refusal, BackupRunRefusal.setupMissing);
      await expectZeroWork();
    });

    test('a_pending_setup_is_refused', () async {
      files.loseResponse = (r) =>
          r.method == 'POST' &&
          r.path == '/api/files/v1/folders' &&
          r.body!.containsKey('parent');
      await expectLater(register(), throwsA(isA<BackupRegistrationFailure>()));
      requests.clear();
      final before = setupFile().readAsStringSync();
      expect(setupJson()['state'], 'pending');

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.setupUnfinished);
      await expectZeroWork(recordBefore: before);
    });

    final malformed = <String, void Function(Map<String, Object?>)>{
      'no since key': (m) => m.remove('since'),
      'since text': (m) => m['since'] = 'today',
      'unknown policy': (m) => (m['policy'] as Map)['cellular'] = 'always',
      'policy flag not a bool': (m) =>
          (m['policy'] as Map)['includeVideos'] = 'yes',
      'blank household': (m) => m['household'] = ' ',
      'device id with a slash': (m) => m['deviceId'] = 'a/b',
      'name that climbs': (m) => m['deviceName'] = '..',
      'unknown state': (m) => m['state'] = 'done',
      'another account': (m) => m['account'] = 'stube:identity:account:bo',
      'another server': (m) => m['server'] = 'https://other.example.test',
      'another version': (m) => m['version'] = 2,
    };
    malformed.forEach((what, change) {
      test('a_malformed_record_is_refused_and_kept: $what', () async {
        await register();
        rewriteSetup(change);
        final before = setupFile().readAsStringSync();

        final refused = await refusalOf(() => starter().run());

        expect(refused.refusal, BackupRunRefusal.setupUnreadable);
        await expectZeroWork(recordBefore: before);
      });
    });

    test('bytes_that_are_not_json_and_a_link_are_refused', () async {
      await register();
      setupFile().writeAsStringSync('{"half');
      expect(
        (await refusalOf(() => starter().prepare())).refusal,
        BackupRunRefusal.setupUnreadable,
      );
      setupFile().deleteSync();
      final outside = File('${dir.path}/outside.json')..writeAsStringSync('{}');
      Link(setupFile().path).createSync(outside.path);
      expect(
        (await refusalOf(() => starter().prepare())).refusal,
        BackupRunRefusal.setupUnreadable,
      );
      expect(outside.readAsStringSync(), '{}');
      await expectZeroWork();
    });
  });

  group('the device and the household must agree', () {
    test('a_setup_of_another_device_than_the_ledgers', () async {
      await register();
      rewriteSetup((m) => m['deviceId'] = 'dev-other');
      final before = setupFile().readAsStringSync();

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.deviceMismatch);
      await expectZeroWork(recordBefore: before);
    });

    test('a_setup_household_other_than_the_devices', () async {
      await register();
      rewriteSetup((m) => m['household'] = _other);

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.householdChanged);
      await expectZeroWork();
    });

    test('a_session_bound_to_another_household_than_the_record', () async {
      await register();
      final moved = await sessionFor(bound: _other);

      final refused = await refusalOf(() => starter(as: moved).run());

      expect(refused.refusal, BackupRunRefusal.householdChanged);
      await expectZeroWork();
    });

    test('a_server_whose_current_household_is_another', () async {
      await register();
      household = _other;

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.householdChanged);
      await expectZeroWork();
    });

    test('a_household_the_server_cannot_name', () async {
      await register();
      for (final read in <Future<String?> Function()>[
        () async => null,
        () async => '',
        () async => '  ',
        () async => throw const StubeProblem(
          type: 'about:blank',
          title: 'refused',
          status: 403,
        ),
        () async => throw StubeProblem.fromResponse(
          http.Response('', 503, headers: {'retry-after': '30'}),
        ),
        () async => throw StubeProblem.fromResponse(http.Response('', 500)),
      ]) {
        final refused = await refusalOf(
          () => starter(currentHousehold: read).run(),
        );
        expect(refused.refusal, BackupRunRefusal.householdUnknown);
      }
      await expectZeroWork();
    });

    test('a_server_that_gives_no_answer', () async {
      await register();
      for (final read in <Future<String?> Function()>[
        () async => throw http.ClientException('down'),
        () async => throw TimeoutException('silent'),
        () async => throw sessionRefreshUnavailable,
        for (final status in [502, 503, 504])
          () async => throw StubeProblem.fromResponse(
            http.Response('<html>Bad gateway</html>', status),
          ),
      ]) {
        final refused = await refusalOf(
          () => starter(currentHousehold: read).run(),
        );
        expect(refused.refusal, BackupRunRefusal.serverUnreachable);
      }
      await expectZeroWork();
    });

    test('a_session_bound_to_no_household', () async {
      await register();
      for (final bound in [null, '', '   ']) {
        final unbound = await sessionFor(bound: bound);

        final refused = await refusalOf(() => starter(as: unbound).run());

        expect(refused.refusal, BackupRunRefusal.householdUnknown);
      }
      await expectZeroWork();
    });

    test('a_record_without_its_ledger', () async {
      await register();
      File('${durable.path}/$backupLedgerFileName').deleteSync();
      expect(
        (await refusalOf(() => starter().prepare())).refusal,
        BackupRunRefusal.enrollmentMissing,
      );
    });

    test('a_ledger_of_another_account', () async {
      await register();
      File('${durable.path}/$backupLedgerFileName').deleteSync();
      final foreign = await createBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        backupScopeFor(_origin, 'stube:identity:account:bo'),
      );
      await foreign.registerDevice(
        id: 'dev-1',
        owner: backupScopeFor(_origin, 'stube:identity:account:bo'),
        household: _household,
        name: 'Pixel 8',
        createdAt: _t0,
      );
      await foreign.close();

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.enrollmentUnresolved);
      expect(requests, isEmpty);
      expect(library.untouched, isTrue);
    });

    test('a_ledger_with_no_device_is_refused_and_closed_once', () async {
      await durable.create(recursive: true);
      final empty = await createBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      await empty.close();
      writeCompleteSetup();

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.enrollmentMissing);
      expect(gates, hasLength(1));
      await expectZeroWork();
    });

    test('a_ledger_with_several_devices', () async {
      await register();
      final ledger = await openExistingBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      await ledger.registerDevice(
        id: 'dev-2',
        owner: scope,
        household: _household,
        name: 'Second',
        createdAt: _t0,
      );
      await ledger.close();

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.enrollmentUnresolved);
      await expectZeroWork();
    });

    test('a_ledger_device_of_another_household_than_the_record', () async {
      await durable.create(recursive: true);
      final ledger = await createBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      await ledger.registerDevice(
        id: 'dev-1',
        owner: scope,
        household: _other,
        name: 'Pixel 8',
        createdAt: _t0,
      );
      await ledger.bindRootFolder(
        'dev-1',
        'stube:files:folder:01a26f42-61de-7532-a567-24ef9be60011',
      );
      await ledger.close();
      writeCompleteSetup();

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.householdChanged);
      await expectZeroWork();
    });

    test('a_device_without_its_private_folder', () async {
      await durable.create(recursive: true);
      final ledger = await createBackupLedger(
        File('${durable.path}/$backupLedgerFileName'),
        scope,
      );
      await ledger.registerDevice(
        id: 'dev-1',
        owner: scope,
        household: _household,
        name: 'Pixel 8',
        createdAt: _t0,
      );
      await ledger.close();
      writeCompleteSetup();

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.folderMissing);
      await expectZeroWork();
    });
  });

  group('the device read again after the ledger was resolved', () {
    // Reads of the device table: 1 when the ledger opens, 2 in the enrollment, 3 in the start.
    Future<void> changeThirdRead(
      Future<List<Map<String, Object?>>> Function(
        List<Map<String, Object?>> real,
      )
      replacement, {
      required BackupRunRefusal expected,
    }) async {
      await register();
      final refused = await refusalOf(
        () => starter(
          openLedger: (file, scope) async {
            final gate = _DevicesGate()
              ..replaceRead = 3
              ..replacement = replacement;
            gates.add(gate);
            return BackupLedger.open(
              NativeDatabase(file).interceptWith(gate),
              scope,
            );
          },
        ).run(),
      );

      expect(refused.refusal, expected);
      expect(gates.single.reads, 3, reason: 'the change was seen on this read');
      await expectZeroWork();
    }

    test('a_device_removed_between_the_reads_is_refused', () async {
      await changeThirdRead(
        (_) async => [],
        expected: BackupRunRefusal.enrollmentUnresolved,
      );
    });

    test('an_extra_device_between_the_reads_is_refused', () async {
      await changeThirdRead(
        (real) async => [
          ...real,
          {...real.single, 'id': 'dev-extra'},
        ],
        expected: BackupRunRefusal.enrollmentUnresolved,
      );
    });

    test('another_device_in_place_of_it_is_refused', () async {
      await changeThirdRead(
        (real) async => [
          {...real.single, 'id': 'dev-swapped'},
        ],
        expected: BackupRunRefusal.enrollmentUnresolved,
      );
    });

    test('a_read_that_fails_is_a_refusal_not_an_exception', () async {
      await changeThirdRead(
        (_) async => throw StateError('disk read'),
        expected: BackupRunRefusal.enrollmentUnresolved,
      );
    });

    test('a_household_changed_between_the_reads_is_refused', () async {
      await changeThirdRead(
        (real) async => [
          {...real.single, 'household': _other},
        ],
        expected: BackupRunRefusal.householdChanged,
      );
    });
  });

  group('a session that ends while the start is waiting', () {
    test(
      'while_an_unusable_ledger_opens_the_session_wins_and_it_is_closed_once',
      () async {
        for (final several in [false, true]) {
          await durable.create(recursive: true);
          final path = '${durable.path}/$backupLedgerFileName';
          if (File(path).existsSync()) File(path).deleteSync();
          final ledger = await createBackupLedger(File(path), scope);
          if (several) {
            for (final id in ['dev-1', 'dev-2']) {
              await ledger.registerDevice(
                id: id,
                owner: scope,
                household: _household,
                name: 'Phone $id',
                createdAt: _t0,
              );
            }
          }
          await ledger.close();
          writeCompleteSetup();
          gates.clear();
          current = true;
          final gate = Completer<void>();
          final opening = Completer<void>();
          final running = refusalOf(
            () => starter(
              openLedger: (file, scope) async {
                final opened = await countingOpen(file, scope);
                opening.complete();
                await gate.future;
                return opened;
              },
            ).run(),
          );
          await opening.future;

          current = false;
          gate.complete();
          final refused = await running;

          expect(
            refused.refusal,
            BackupRunRefusal.sessionEnded,
            reason: several ? 'several devices' : 'no device',
          );
          expect(gates.single.closes, 1);
          expect(requests, isEmpty);
          expect(library.untouched, isTrue);
        }
      },
    );

    test('before_anything', () async {
      await register();
      current = false;

      final refused = await refusalOf(() => starter().run());

      expect(refused.refusal, BackupRunRefusal.sessionEnded);
      await expectZeroWork();
    });

    test('while_the_server_is_asked_for_the_household', () async {
      await register();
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
        ).run(),
      );
      await asked.future;

      current = false;
      gate.complete();
      final refused = await running;

      expect(refused.refusal, BackupRunRefusal.sessionEnded);
      expect(opens, 0, reason: 'the ledger was not even opened');
      await expectZeroWork();
    });

    test('a_stop_while_the_household_is_asked_ends_the_wait_at_once', () async {
      await register();
      final answer = Completer<String?>();
      final asked = Completer<void>();
      final stop = Completer<void>();
      var opens = 0;
      final running = refusalOf(
        () => starter(
          currentHousehold: () {
            asked.complete();
            return answer.future; // a request that never comes back
          },
          openLedger: (f, s) {
            opens++;
            return openExistingBackupLedger(f, s);
          },
        ).run(cancel: stop.future),
      );
      await asked.future;

      stop.complete();
      final refused = await running.timeout(const Duration(seconds: 5));

      expect(refused.refusal, BackupRunRefusal.cancelled);
      expect(opens, 0, reason: 'the ledger was not even opened');
      await expectZeroWork();
      answer.complete(household); // a late answer changes nothing
      await Future<void>.delayed(Duration.zero);
      await expectZeroWork();
    });

    test(
      'a_stop_that_came_before_the_answer_is_not_a_refusal_of_the_setup',
      () async {
        await register();
        final answer = Completer<String?>();
        final stop = Completer<void>()..complete();

        final refused = await refusalOf(
          () =>
              starter(currentHousehold: () => answer.future)
                  .run(cancel: stop.future),
        );

        expect(refused.refusal, BackupRunRefusal.cancelled);
        answer.completeError(
          StateError('late failure'),
        ); // is not an unhandled error
        await Future<void>.delayed(Duration.zero);
      },
    );

    test('an_answer_before_the_stop_runs_as_it_did', () async {
      await register();
      library.assetList = [_photo(1)];
      claim([1]);
      final stop = Completer<void>();

      final result = await starter().run(cancel: stop.future) as RunEnded;

      expect((result.uploaded, result.stopReason), (1, null));
      stop.complete(); // after the run: nothing to unhandle
      await Future<void>.delayed(Duration.zero);
    });

    test('while_the_ledger_opens_it_is_closed_again', () async {
      await register();
      final gate = Completer<void>();
      final opening = Completer<void>();
      late BackupLedger opened;
      final running = refusalOf(
        () => starter(
          openLedger: (file, scope) async {
            opened = await countingOpen(file, scope);
            opening.complete();
            await gate.future;
            return opened;
          },
        ).run(),
      );
      await opening.future;

      current = false;
      gate.complete();
      final refused = await running;

      expect(refused.refusal, BackupRunRefusal.sessionEnded);
      await expectLater(opened.devices(), throwsA(anything));
      await expectZeroWork();
    });

    test('while_the_devices_are_read_it_is_closed_again', () async {
      await register();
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
        ).run(),
      );
      await gate.reached.future;

      current = false;
      gate.hold!.complete();
      final refused = await running;

      expect(refused.refusal, BackupRunRefusal.sessionEnded);
      await expectLater(opened.devices(), throwsA(anything));
      await expectZeroWork();
    });

    test('at_every_check_nothing_further_is_done', () async {
      await register();
      // The start asks `isCurrent` at five points: at the beginning, after the record was read,
      // after the server answered, after the ledger was opened and after its device was read.
      // Ending the session from the nth question on must stop right there.
      for (var n = 1; n <= 5; n++) {
        var asked = 0;
        var servers = 0;
        var opens = 0;
        final gate = _DevicesGate();
        late BackupLedger opened;
        final refused = await refusalOf(
          () => starter(
            isCurrent: () => ++asked < n,
            currentHousehold: () async {
              servers++;
              return household;
            },
            openLedger: (file, scope) async {
              opens++;
              gates.add(gate);
              return opened = await BackupLedger.open(
                NativeDatabase(file).interceptWith(gate),
                scope,
              );
            },
          ).prepare(),
        );

        expect(refused.refusal, BackupRunRefusal.sessionEnded, reason: 'n=$n');
        expect(servers, n <= 2 ? 0 : 1, reason: 'the server, n=$n');
        expect(opens, n <= 3 ? 0 : 1, reason: 'the ledger, n=$n');
        expect(
          gate.reads,
          n <= 3 ? 0 : n - 2,
          reason:
              'device reads, n=$n (opening reads one, the enrollment one, '
              'and the start one more)',
        );
        if (n >= 4) {
          await expectLater(
            opened.devices(),
            throwsA(anything),
            reason: 'n=$n',
          );
        }
      }
      await expectZeroWork();
    });

    test('the_end_signal_counts_as_well_as_the_poll', () async {
      await register();
      final gate = Completer<void>();
      final asked = Completer<void>();
      final running = refusalOf(
        () => starter(
          currentHousehold: () async {
            asked.complete();
            await gate.future;
            return household;
          },
        ).run(),
      );
      await asked.future;

      sessionEnd.complete();
      await Future<void>.delayed(Duration.zero);
      gate.complete();
      final refused = await running;

      expect(refused.refusal, BackupRunRefusal.sessionEnded);
      await expectZeroWork();
    });

    test('after_the_start_the_run_itself_does_not_begin', () async {
      await register();
      final prepared = await starter().prepare();
      addTearDown(prepared.close);

      current = false;

      await expectLater(prepared.backup.run(), throwsStateError);
      await prepared.close();
      await expectZeroWork();
    });
  });

  group('a scheduled run follows the saved network rule', () {
    late FakeNativeUploads native;

    setUp(() async {
      final chunks = Directory('${dir.path}/chunks')..createSync();
      native = FakeNativeUploads(chunks);
      await register(policy: const BackupPolicy(cellular: CellularUse.photos));
      await AutomaticBackupSwitch(durable, scope).write(on: true);
      library.assetList = [_photo(1), _photo(2)];
      // One transfer at a time on mobile data: the second chunk is cut after the first is in.
      conditions = _cellular;
    });

    List<String> sessionsOfChunks() => [
      for (final c in native.submitted)
        NativeTransferPolicy.ofSession(c.session)!.code,
    ];

    test('the_first_chunk_goes_by_the_policy_the_run_started_with', () async {
      final result = await starter(
        native: native,
      ).run(origin: RunOrigin.scheduled) as RunEnded;

      expect(result.stopReason, isNull);
      expect(sessionsOfChunks(), ['ce', 'ce']);
    });

    test(
      'a_policy_changed_to_wifi_only_during_the_run_counts_for_the_next_chunk',
      () async {
        native.beforeSubmit = () async {
          if (native.submitted.isEmpty) {
            rewriteSetup(
              (m) =>
                  (m['policy'] as Map<String, Object?>)['cellular'] = 'never',
            );
          }
        };

        await starter(native: native).run(origin: RunOrigin.scheduled);

        expect(sessionsOfChunks(), ['ce', 'w']);
      },
    );

    test(
      'a_record_that_cannot_be_read_any_more_hands_nothing_new_over',
      () async {
        native.beforeSubmit = () async {
          if (native.submitted.isEmpty) {
            setupFile().writeAsStringSync('not json');
          }
        };

        await starter(native: native).run(origin: RunOrigin.scheduled);

        expect(sessionsOfChunks(), ['ce'], reason: 'only the first went in');
      },
    );
  });

  group('the headless scheduled run', () {
    late FakeNativeUploads native;
    late List<Duration> slept;

    setUp(() async {
      native = FakeNativeUploads(Directory('${dir.path}/chunks')..createSync());
      slept = [];
      await register();
      library.assetList = [_photo(1), _photo(2)];
      conditions = _wifi;
    });

    Future<bool> headless({Future<void>? cancel}) => runScheduledBackupFor(
      session,
      Directory('${dir.path}/app'),
      network,
      cancel ?? Completer<void>().future,
      HeadlessBackupParts(
        source: library,
        conditions: () async => conditions,
        stagingSpace: _Space(),
        nativeUploads: native,
        currentHousehold: () async => household,
        clock: () => DateTime.utc(2026, 4, 1),
        sleep: (d) async => slept.add(d),
      ),
    );

    test(
      'with_backup_off_nothing_is_read_or_handed_over_and_the_task_is_done',
      () async {
        // Off is what a person who never switched it on has.
        expect(await headless(), isTrue);

        expect(library.untouched, isTrue);
        expect(native.submitted, isEmpty);
        expect(
          native.stopped,
          isNotEmpty,
          reason: 'the system was told to stop',
        );
      },
    );

    test('with_backup_on_the_chunks_go_to_the_system', () async {
      await AutomaticBackupSwitch(durable, scope).write(on: true);

      expect(await headless(), isTrue);

      expect(native.submitted, hasLength(2));
    });

    test(
      'a_busy_server_ends_the_run_quietly_and_leaves_the_item_for_next_time',
      () async {
        await AutomaticBackupSwitch(durable, scope).write(on: true);
        uploads.intercept = (r) => http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': 'urn:stube:problem:rate-limited',
                'title': 't',
                'status': 429,
              }),
            ),
          ),
          429,
          headers: {
            'content-type': 'application/problem+json',
            'retry-after': '60',
          },
        );

        expect(await headless(), isTrue, reason: 'the next run goes on');

        expect(slept, isEmpty, reason: 'it did not sit out the wait');
        expect(native.submitted, isEmpty);
      },
    );

    test('on_android_the_headless_run_sends_the_photos_itself', () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      await AutomaticBackupSwitch(durable, scope).write(on: true);
      var sent = 0;
      uploads.intercept = (r) {
        sent++;
        return null;
      };

      final done = await runScheduledBackupFor(
        session,
        Directory('${dir.path}/app'),
        network,
        Completer<void>().future,
        HeadlessBackupParts(
          source: library,
          conditions: () async => conditions,
          stagingSpace: _Space(),
          currentHousehold: () async => household,
          clock: () => DateTime.utc(2026, 4, 1),
        ),
      );

      expect(done, isTrue);
      expect(sent, isPositive);
    });

    test('a_task_the_system_took_back_is_not_done', () async {
      await AutomaticBackupSwitch(durable, scope).write(on: true);

      expect(await headless(cancel: Future<void>.value()), isFalse);
    });

    test('a_device_set_up_for_nobody_here_is_for_the_person_to_do', () async {
      final other = await sessionFor(account: 'stube:identity:account:bo');

      final done = await runScheduledBackupFor(
        other,
        Directory('${dir.path}/app'),
        network,
        Completer<void>().future,
        HeadlessBackupParts(
          source: library,
          conditions: () async => conditions,
          stagingSpace: _Space(),
          nativeUploads: native,
          currentHousehold: () async => household,
        ),
      );

      expect(done, isTrue);
      expect(native.submitted, isEmpty);
      expect(library.untouched, isTrue);
    });
  });

  group('the schedule a headless run keeps', () {
    const channel = MethodChannel(BackgroundTasks.channelName);
    late List<MethodCall> asked;

    setUp(() async {
      TestWidgetsFlutterBinding.ensureInitialized();
      asked = [];
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            asked.add(call);
            return null;
          });
    });
    tearDown(() {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);
    });

    Future<bool> keep() => keepScheduledFor(
      session,
      Directory('${dir.path}/app'),
      BackgroundTasks(),
    );

    test('the_choice_on_with_a_setup_asks_for_the_next_runs', () async {
      await register(policy: const BackupPolicy(onlyWhileCharging: true));
      await AutomaticBackupSwitch(durable, scope).write(on: true);

      expect(await keep(), isTrue);

      expect(asked.map((c) => c.method), ['schedule']);
      expect(asked.single.arguments, {
        'requiresExternalPower': true,
        'wifiOnly': true,
      });
    });

    test('the_choice_off_takes_the_requests_back', () async {
      await register();

      expect(await keep(), isTrue);

      expect(asked.map((c) => c.method), ['cancel']);
    });

    test('the_choice_on_without_a_setup_asks_for_nothing', () async {
      await AutomaticBackupSwitch(durable, scope).write(on: true);

      expect(await keep(), isTrue);

      expect(asked.map((c) => c.method), ['cancel']);
    });
  });

  group('what a scheduled run leaves the task as', () {
    RunEnded ended(String? reason) => RunEnded(
      runId: 1,
      uploaded: 0,
      skipped: 0,
      failed: 0,
      alreadyBackedUp: 0,
      bytes: 0,
      stopReason: reason,
    );

    test('is_done_unless_the_run_failed_or_was_taken_back', () {
      expect(scheduledRunDone(const RunNotStarted()), isTrue);
      for (final reason in [
        null,
        'server-busy',
        'waiting-for-wifi',
        'waiting-for-charger',
        'offline',
        'storage-full',
        'sign-in-required',
        'no-library-access',
      ]) {
        expect(scheduledRunDone(ended(reason)), isTrue, reason: '$reason');
      }
      for (final reason in [
        'error',
        'files-unreachable',
        'cancelled',
        'choice-changed',
      ]) {
        expect(scheduledRunDone(ended(reason)), isFalse, reason: reason);
      }
    });
  });

  group('the account a headless run is for', () {
    test('is_the_selected_one_or_the_only_one', () async {
      final alex = await sessionFor();
      final bo = await sessionFor(account: 'stube:identity:account:bo');

      expect(chooseSession([alex, bo], bo.record.accountKey), same(bo));
      expect(chooseSession([alex, bo], null), isNull);
      expect(chooseSession([alex], null), same(alex));
      expect(chooseSession([alex], 'someone-else'), isNull);
    });
  });

  group('two accounts', () {
    test('the_other_accounts_record_is_never_read_or_used', () async {
      await register();
      final bo = await sessionFor(
        account: 'stube:identity:account:bo',
        token: 'bo-token',
      );

      final refused = await refusalOf(() => starter(as: bo).run());

      expect(refused.refusal, BackupRunRefusal.setupMissing);
      expect(requests, isEmpty, reason: 'nothing was sent for either account');
      expect(library.untouched, isTrue);
      expect(
        (await ledgerDevices()).single.account,
        _account,
        reason: "alex's ledger is unchanged",
      );
    });
  });
}
