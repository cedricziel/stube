// A device's foreground backup run for a continued existing folder, assembled from the signed-in
// account's session, its file ledger and the real folder finder, over the real Files target,
// uploader, staged copies and run, against fake servers and a synthetic library: the explicit
// chosen folder (its id and its name), the device's binding, the session and household that
// are current, every remote read after the policy and inside the run lock, a list that is not
// whole, and an ordinary run for control. Nothing here touches a device, a real server or real
// data.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';

final _t0 = DateTime.utc(2026, 3, 1);
final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
const _home = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _cabin = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));
const _offline = DeviceConditions(
  network: NetworkState(link: NetworkLink.none),
);

String _uuid(int n) =>
    '01a26f42-61de-7532-a567-24ef9be6${n.toString().padLeft(4, '0')}';

Uint8List _bytes(int n) => Uint8List.fromList([
  n >> 8 & 255,
  n & 255,
  for (var i = 2; i < 10; i++) (n * 7 + i) % 251,
]);

String _hashOf(List<int> bytes) =>
    (Blake3Hasher()..update(bytes)).finalizeHex();

final class _Library implements LibrarySource {
  var assetList = <LibraryAsset>[];
  var opened = 0;
  void Function(int opened)? onOpen;

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  @override
  Stream<LibraryAsset> assets() => Stream.fromIterable(assetList);

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened++;
    onOpen?.call(opened);
    return Stream.value(_bytes(int.parse(localId.substring(1))));
  }
}

final class _Space implements StagingSpaceBridge {
  @override
  Future<int> freeBytes(String path) async => 100 << 30;
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late AccountDirectories directories;
  late Directory durable;
  late Completer<void> sessionEnd;
  late Directory locks;
  late BackupLedger ledger;
  late AccountSession session;
  late FakeFilesServer files;
  late FakeUploadServer uploads;
  late List<http.BaseRequest> requests;
  late http.Client network;
  late _Library library;
  late FakeNode photosFolder;
  late FakeNode deviceFolder;
  late ExistingDeviceFolder chosen;
  var current = true;
  var conditions = _wifi;
  // What the server names as the current household; null: none is marked current.
  String? served = _home;
  var householdStatus = 200;
  void Function()? onHouseholds;

  LibraryAsset photo(int n) => LibraryAsset(
    localId: 'p$n',
    kind: LibraryKind.photo,
    originalName: 'IMG_$n.jpg',
    modifiedAt: _t0.add(Duration(days: n)),
    takenAt: _t0.add(Duration(days: n)),
  );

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
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: _account, sessionId: 'session-1'),
      server: _origin,
    );
    return AccountSession(
      record: AccountRecord(server: _origin, accountId: _account),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  ForegroundBackup assemble({
    ContinuedBackupTarget? continuing,
    bool ordinary = false,
  }) => ForegroundBackup(
    session: session,
    enrolled: BackupEnrolled(
      ledger: ledger,
      deviceId: 'dev-1',
      deviceName: 'Pixel',
    ),
    directories: directories,
    source: library,
    conditions: () async => conditions,
    policy: () => const BackupPolicy(),
    isCurrent: () => current,
    sessionEnded: sessionEnd.future,
    onAuthenticationFailure: (_) async {},
    httpClient: network,
    uploadClient: network,
    stagingSpace: _Space(),
    clock: () => DateTime.utc(2026, 4, 1),
    sleep: (_) async {},
    continuing: ordinary
        ? null
        : continuing ?? ContinuedBackupTarget(folder: chosen, household: _home),
  );

  Future<RunEnded> run({ForegroundBackup? with_}) async =>
      (await (with_ ?? assemble()).run()) as RunEnded;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('fgbc');
    directories = AccountDirectories(Directory('${dir.path}/app'));
    durable = directories.durableFor(_origin, _account)
      ..createSync(recursive: true);
    sessionEnd = Completer<void>();
    locks = Directory('${dir.path}/locks')..createSync();
    ledger = await BackupLedger.open(
      NativeDatabase(File('${dir.path}/ledger.sqlite')),
      backupScopeFor(_origin, _account),
    );
    await ledger.registerDevice(
      id: 'dev-1',
      owner: backupScopeFor(_origin, _account),
      household: _home,
      name: 'Pixel',
      createdAt: _t0,
    );
    session = await sessionFor();
    files = FakeFilesServer();
    photosFolder = files.addFolder('Photos', parent: files.root.id);
    deviceFolder = files.addFolder('Pixel', parent: photosFolder.id);
    chosen = ExistingDeviceFolder(id: deviceFolder.id, name: 'Pixel');
    expect(await ledger.bindRootFolder('dev-1', deviceFolder.id), isTrue);
    uploads = FakeUploadServer();
    requests = [];
    served = _home;
    householdStatus = 200;
    onHouseholds = null;
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      final path = request.url.path;
      if (path == '/api/v1/me/households') {
        onHouseholds?.call();
        final bytes = utf8.encode(
          jsonEncode({
            'items': [
              if (served != null)
                {
                  'id': served,
                  'name': 'Home',
                  'role': 'member',
                  'current': true,
                },
            ],
            'next_cursor': null,
          }),
        );
        return http.StreamedResponse(
          Stream.value(bytes),
          householdStatus,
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
    conditions = _wifi;
  });
  tearDown(() async {
    await ledger.close();
    dir.deleteSync(recursive: true);
  });

  // The folder holds the content of `p<n>` under a server name of its own.
  void holds(Iterable<int> ns) {
    for (final n in ns) {
      files.addFile(
        'Server $n.jpg',
        _hashOf(_bytes(n)),
        parent: deviceFolder.id,
      );
    }
  }

  List<http.BaseRequest> remote() => [
    for (final r in requests)
      if (r.url.path.startsWith('/api/')) r,
  ];

  AssetKey key(String id) =>
      AssetKey(deviceId: 'dev-1', localId: id, resource: 'photo');

  group('a continued run', () {
    test(
      'continue_run_adopts_the_exact_names_and_uploads_only_the_misses',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        holds([1, 2]);
        files.claimed.add(_hashOf(_bytes(3)));

        final ended = await run();

        expect(
          (ended.uploaded, ended.alreadyBackedUp, ended.stopReason),
          (1, 2, null),
        );
        for (final n in [1, 2]) {
          final r = (await ledger.asset(key('p$n')))!;
          expect(
            (r.status, r.fileName, r.fileId?.startsWith('stube:files:file:')),
            ('done', 'Server $n.jpg', true),
            reason: 'the server\'s own name, with its own id',
          );
        }
        expect((await ledger.asset(key('p3')))!.status, 'done');
        expect(
          [for (final n in files.filesIn(deviceFolder.id)) n.name]..sort(),
          ['IMG_3.jpg', 'Server 1.jpg', 'Server 2.jpg'],
          reason: 'the miss went into the chosen folder, ordinarily',
        );
        expect(library.opened, 3, reason: 'each resource was read once');
        expect(
          files.requests('POST', '/api/files/v1/folders'),
          isEmpty,
          reason: 'no folder was made, found by name or ensured',
        );
        expect(
          requests.where((r) => r.url.path == '/api/v1/me/households'),
          hasLength(1),
        );
      },
    );

    test(
      'an ordinary run is the control: no list, one read of the restores',
      () async {
        library.assetList = [photo(2), photo(1)];
        holds([1]);
        files.claimed
          ..add(_hashOf(_bytes(1)))
          ..add(_hashOf(_bytes(2)));

        final ended = await run(with_: assemble(ordinary: true));

        expect((ended.uploaded, ended.alreadyBackedUp), (2, 0));
        expect(
          requests.where((r) => r.url.path == '/api/v1/me/households'),
          hasLength(1),
          reason: 'only the server\'s restores are read; no folder is checked',
        );
        expect(
          requests.where((r) => r.url.path.endsWith('/children')).length,
          0,
          reason: 'the folder\'s files are not listed',
        );
      },
    );

    test('the lock is held while the list is read', () async {
      library.assetList = [photo(1)];
      holds([1]);
      final reached = Completer<void>();
      final release = Completer<void>();
      files.before = (s) async {
        if (s.path.endsWith('/children') && !reached.isCompleted) {
          reached.complete();
          await release.future;
        }
      };

      final running = run();
      await reached.future;
      final second = await assemble().run();
      release.complete();
      await running;

      expect(second, isA<RunNotStarted>());
    });
  });

  group('no remote read before the gates', () {
    test('a policy that holds the run back asks nothing', () async {
      library.assetList = [photo(1)];
      conditions = _offline;

      final ended = await run();

      expect(ended.stopReason, 'offline');
      expect(remote(), isEmpty);
    });

    test('another run holding the lock asks nothing', () async {
      final held = await BackupRun.tryStart(backupLockFile(durable));

      final result = await assemble().run();

      expect(result, isA<RunNotStarted>());
      expect(remote(), isEmpty);
      await held!.finish();
    });
  });

  group('the device and the chosen folder', () {
    test('a device with no folder is refused: nothing is made', () async {
      final bare = await BackupLedger.open(
        NativeDatabase.memory(),
        backupScopeFor(_origin, _account),
      );
      addTearDown(bare.close);
      await bare.registerDevice(
        id: 'dev-1',
        owner: backupScopeFor(_origin, _account),
        household: _home,
        name: 'Pixel',
        createdAt: _t0,
      );
      library.assetList = [photo(1)];
      final backup = ForegroundBackup(
        session: session,
        enrolled: BackupEnrolled(
          ledger: bare,
          deviceId: 'dev-1',
          deviceName: 'Pixel',
        ),
        directories: directories,
        source: library,
        conditions: () async => conditions,
        policy: () => const BackupPolicy(),
        isCurrent: () => current,
        sessionEnded: sessionEnd.future,
        onAuthenticationFailure: (_) async {},
        httpClient: network,
        uploadClient: network,
        stagingSpace: _Space(),
        clock: () => DateTime.utc(2026, 4, 1),
        sleep: (_) async {},
        continuing: ContinuedBackupTarget(folder: chosen, household: _home),
      );

      final ended = await run(with_: backup);

      expect(ended.stopReason, 'folder-changed');
      expect(remote(), isEmpty);
      expect(library.opened, 0);
      expect(files.requests('POST'), isEmpty);
    });

    test('a device bound to another folder is refused', () async {
      final other = files.addFolder('Tablet', parent: photosFolder.id);
      library.assetList = [photo(1)];

      final ended = await run(
        with_: assemble(
          continuing: ContinuedBackupTarget(
            folder: ExistingDeviceFolder(id: other.id, name: 'Tablet'),
            household: _home,
          ),
        ),
      );

      expect(ended.stopReason, 'folder-changed');
      expect(remote(), isEmpty);
      expect(library.opened, 0);
    });

    test('a folder renamed since it was chosen fails closed', () async {
      library.assetList = [photo(1)];
      holds([1]);
      deviceFolder.name = 'Pixel renamed';

      final ended = await run();

      expect(ended.stopReason, 'folder-changed');
      expect(library.opened, 0);
      expect(files.requests('POST'), isEmpty, reason: 'nothing was made');
      expect(await ledger.asset(key('p1')), isNull);
    });

    test('a folder deleted since it was chosen is not made again', () async {
      library.assetList = [photo(1)];
      holds([1]);
      files.delete(deviceFolder);

      final ended = await run();

      expect(ended.stopReason, 'backup-folder-deleted');
      expect(library.opened, 0);
      expect(files.requests('POST'), isEmpty, reason: 'nothing was made');
    });

    test('a folder chosen under another name fails closed', () async {
      library.assetList = [photo(1)];
      holds([1]);

      final ended = await run(
        with_: assemble(
          continuing: ContinuedBackupTarget(
            folder: ExistingDeviceFolder(id: deviceFolder.id, name: 'Old'),
            household: _home,
          ),
        ),
      );

      expect(ended.stopReason, 'folder-changed');
      expect(library.opened, 0);
    });

    test('a folder that is shared fails closed', () async {
      library.assetList = [photo(1)];
      holds([1]);
      files.grants.add(deviceFolder.id);

      final ended = await run();

      expect(ended.stopReason, 'backup-folder-shared');
      expect(library.opened, 0);
    });
  });

  group('the household', () {
    test('the ledger device of another household is refused locally', () async {
      library.assetList = [photo(1)];

      final ended = await run(
        with_: assemble(
          continuing: ContinuedBackupTarget(folder: chosen, household: _cabin),
        ),
      );

      expect(ended.stopReason, 'household-changed');
      expect(remote(), isEmpty);
    });

    for (final entry in {
      'another one is current now': _cabin,
      'none is current': null,
    }.entries) {
      test('${entry.key}: the run stops before the list is read', () async {
        library.assetList = [photo(1)];
        holds([1]);
        served = entry.value;

        final ended = await run();

        expect(ended.stopReason, 'account-switched');
        expect(
          requests.where((r) => r.url.path.endsWith('/children')),
          isEmpty,
        );
        expect(library.opened, 0);
      });
    }

    test(
      'a household read that fails as the session ends is the switch',
      () async {
        library.assetList = [photo(1)];
        holds([1]);
        householdStatus = 503;
        onHouseholds = () => current = false;

        final ended = await run();

        expect(ended.stopReason, 'account-switched');
        expect(library.opened, 0);
      },
    );

    test('a household that cannot be read fails closed', () async {
      library.assetList = [photo(1)];
      householdStatus = 503;

      final ended = await run();

      expect(ended.stopReason, 'files-unreachable');
      expect(library.opened, 0);
    });
  });

  group('a list that is not whole', () {
    test(
      'a failing second page ends the run with nothing read or sent',
      () async {
        library.assetList = [photo(2), photo(1)];
        holds([1, 2]);
        files.childrenPageSize = 1;
        files.intercept = (s) {
          if (s.path == '/api/files/v1/folders/${deviceFolder.uuid}/children' &&
              s.query['cursor'] != null) {
            return files.refuse(503, 'urn:stube:problem:unavailable');
          }
          return null;
        };

        final ended = await run();

        expect(ended.stopReason, 'files-unreachable');
        expect(library.opened, 0);
        expect(files.requests('POST', '/api/files/v1/files'), isEmpty);
        expect(await ledger.asset(key('p1')), isNull);
      },
    );

    test(
      'a session no longer current while the list is read stops it',
      () async {
        library.assetList = [photo(1)];
        holds([1]);
        files.before = (s) async {
          if (s.path.endsWith('/children')) current = false;
        };

        final ended = await run();

        expect(ended.stopReason, 'account-switched');
        expect(library.opened, 0);
      },
    );

    test('a session that ends while the list is read stages nothing', () async {
      library.assetList = [photo(1)];
      holds([1]);
      files.before = (s) async {
        if (s.path.endsWith('/children')) {
          current = false;
          sessionEnd.complete();
        }
      };

      final ended = await run();

      expect(ended.stopReason, 'account-switched');
      expect(library.opened, 0);
    });
  });

  test('rows an earlier run left are not sent when the list fails', () async {
    library.assetList = [photo(1)];
    // The earlier run staged the photo and lost the network before it uploaded.
    library.onOpen = (_) => conditions = _offline;
    final earlier = await run();
    expect(earlier.stopReason, 'offline');
    expect((await ledger.asset(key('p1')))!.status, 'uploading');
    library.onOpen = null;
    conditions = _wifi;
    deviceFolder.name = 'Pixel renamed';

    final ended = await run();

    expect(ended.stopReason, 'folder-changed');
    expect(files.requests('POST', '/api/files/v1/files'), isEmpty);
    expect((await ledger.asset(key('p1')))!.status, 'uploading');
  });

  group('the binding changes while an item is in flight', () {
    late FakeNode other;
    var held = false;

    Future<void> rebind() async {
      expect(
        await ledger.replaceRootFolder(
          'dev-1',
          other.id,
          expectedOld: deviceFolder.id,
        ),
        isNotNull,
      );
    }

    void holdFirst(Completer<void> reached, Completer<void> go) {
      held = false;
      files.before = null;
      uploads.intercept = (_) async {
        if (!held) {
          held = true;
          reached.complete();
          await go.future;
        }
        return null;
      };
    }

    setUp(() {
      other = files.addFolder('Tablet', parent: photosFolder.id);
      library.assetList = [photo(1)];
      files.claimed.add(_hashOf(_bytes(1)));
    });

    void expectNothingMadeElsewhere() {
      expect(
        files.filesIn(other.id),
        isEmpty,
        reason: 'no file went to the folder the device was rebound to',
      );
      expect(
        files.requests('POST', '/api/files/v1/folders'),
        isEmpty,
        reason: 'no folder was made as a fallback',
      );
    }

    test('an upload that outlives the binding links nowhere', () async {
      final reached = Completer<void>();
      final go = Completer<void>();
      holdFirst(reached, go);

      final running = run();
      await reached.future;
      await rebind();
      go.complete();
      final ended = await running;

      expect(ended.stopReason, 'folder-changed');
      expect(files.requests('POST', '/api/files/v1/files'), isEmpty);
      expectNothingMadeElsewhere();
      expect((await ledger.asset(key('p1')))!.status, isNot('done'));
    });

    test('a link that outlives the binding is not recorded as done', () async {
      final reached = Completer<void>();
      final go = Completer<void>();
      files.before = (s) async {
        if (s.method == 'POST' && s.path == '/api/files/v1/files') {
          reached.complete();
          await go.future;
        }
      };

      final running = run();
      await reached.future;
      await rebind();
      go.complete();
      final ended = await running;

      expect(ended.stopReason, 'folder-changed');
      expectNothingMadeElsewhere();
      final row = (await ledger.asset(key('p1')))!;
      expect(row.status, 'linking');
      expect(row.fileId, isNull);
    });

    test('a row an earlier run left is held to the folder too', () async {
      library.onOpen = (_) => conditions = _offline;
      expect((await run()).stopReason, 'offline');
      library.onOpen = null;
      conditions = _wifi;
      final reached = Completer<void>();
      final go = Completer<void>();
      holdFirst(reached, go);

      final running = run();
      await reached.future;
      await rebind();
      go.complete();
      final ended = await running;

      expect(ended.stopReason, 'folder-changed');
      expect(files.requests('POST', '/api/files/v1/files'), isEmpty);
      expectNothingMadeElsewhere();
      expect((await ledger.asset(key('p1')))!.status, isNot('done'));
    });
  });

  group('the Files target of a continued run', () {
    late BackupLedger bare;
    late FilesTarget Function({String? folder, String? household}) target;
    final request = LinkRequest(
      key: AssetKey(deviceId: 'dev-1', localId: 'p1', resource: 'photo'),
      name: 'IMG_1.jpg',
      blake3: _hashOf(_bytes(1)),
      size: 10,
      modifiedAt: _t0,
    );

    setUp(() async {
      bare = await BackupLedger.open(
        NativeDatabase.memory(),
        backupScopeFor(_origin, _account),
      );
      await bare.registerDevice(
        id: 'dev-1',
        owner: backupScopeFor(_origin, _account),
        household: _home,
        name: 'Pixel',
        createdAt: _t0,
      );
      target = ({folder, household}) => FilesTarget(
        files: FilesBackupClient.forSession(
          session,
          httpClient: network,
          isCurrent: () => true,
          onAuthenticationFailure: (_) async {},
        ),
        sharing: SharingClient.forSession(
          session,
          httpClient: network,
          isCurrent: () => true,
          onAuthenticationFailure: (_) async {},
        ),
        ledger: bare,
        deviceId: 'dev-1',
        pinnedFolder: folder,
        pinnedHousehold: household,
      );
    });
    tearDown(() => bare.close());

    test('a device without the folder makes none and links nowhere', () async {
      final result = await target(
        folder: chosen.id,
        household: _home,
      ).link(request);

      expect(result, isA<LinkPaused>());
      expect((result as LinkPaused).reason, 'folder-changed');
      expect(remote(), isEmpty);
    });

    test('a device bound elsewhere is refused before any request', () async {
      await bare.bindRootFolder('dev-1', 'stube:files:folder:${_uuid(7)}');

      final result = await target(
        folder: chosen.id,
        household: _home,
      ).link(request);

      expect((result as LinkPaused).reason, 'folder-changed');
      expect(remote(), isEmpty);
    });

    test('a device of another household is refused', () async {
      await bare.bindRootFolder('dev-1', chosen.id);

      final result = await target(
        folder: chosen.id,
        household: _cabin,
      ).link(request);

      expect((result as LinkPaused).reason, 'household-changed');
      expect(remote(), isEmpty);
    });

    test(
      'a binding that moves while the folder is checked links nowhere',
      () async {
        await bare.bindRootFolder('dev-1', chosen.id);
        final other = files.addFolder('Tablet', parent: photosFolder.id);
        final reached = Completer<void>();
        final go = Completer<void>();
        files.before = (s) async {
          if (s.path == '/api/v1/shares' && !reached.isCompleted) {
            reached.complete();
            await go.future;
          }
        };

        final linking = target(
          folder: chosen.id,
          household: _home,
        ).link(request);
        await reached.future;
        await bare.replaceRootFolder('dev-1', other.id, expectedOld: chosen.id);
        go.complete();
        final result = await linking;

        expect((result as LinkPaused).reason, 'folder-changed');
        expect(files.requests('POST', '/api/files/v1/files'), isEmpty);
      },
    );

    group('a name that is taken', () {
      late Completer<void> reached;
      late Completer<void> go;

      List<FilesSeen> renames() => [
        for (final r in files.requests('POST', '/api/files/v1/files'))
          if (r.body!['on_conflict'] == 'rename') r,
      ];

      setUp(() async {
        await bare.bindRootFolder('dev-1', chosen.id);
        files.claimed.add(request.blake3);
        // Another content under the name asked for: the link has to be made again as a rename.
        files.addFile('IMG_1.jpg', _hashOf(_bytes(2)), parent: deviceFolder.id);
        reached = Completer<void>();
        go = Completer<void>();
        files.before = (s) async {
          if (s.method == 'GET' &&
              RegExp(r'^/api/files/v1/nodes/[0-9a-f-]{36}$').hasMatch(s.path) &&
              !reached.isCompleted) {
            reached.complete();
            await go.future;
          }
        };
      });

      test('still bound, it is renamed around', () async {
        final linking = target(
          folder: chosen.id,
          household: _home,
        ).link(request);
        await reached.future;
        go.complete();
        final result = await linking;

        expect(result, isA<Linked>());
        expect((result as Linked).fileName, 'IMG_1 (1).jpg');
        expect(renames(), hasLength(1));
      });

      test(
        'rebound while the sibling is read, nothing is renamed or made',
        () async {
          final other = files.addFolder('Tablet', parent: photosFolder.id);

          final linking = target(
            folder: chosen.id,
            household: _home,
          ).link(request);
          await reached.future;
          await bare.replaceRootFolder(
            'dev-1',
            other.id,
            expectedOld: chosen.id,
          );
          go.complete();
          final result = await linking;

          expect((result as LinkPaused).reason, 'folder-changed');
          expect(renames(), isEmpty, reason: 'only plain attempts were made');
          expect(files.filesIn(other.id), isEmpty);
          expect(files.requests('POST', '/api/files/v1/folders'), isEmpty);
        },
      );
    });

    test(
      'an ordinary target still makes the folder of an unbound device',
      () async {
        files.delete(deviceFolder);

        final result = await target().link(request);

        expect(result, isNot(isA<LinkPaused>()));
        expect(files.requests('POST', '/api/files/v1/folders'), isNotEmpty);
      },
    );
  });
}
