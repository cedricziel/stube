// A device's foreground backup run assembled from the signed-in account's session, its ledger
// and its private folder, over the real Files target, uploader, staged copies and run, against
// fake servers and a synthetic library. Nothing here touches a device, a real server or real
// data.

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
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_news.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../support/app_fixture.dart' show FakeSecrets;
import 'support/fake_files_server.dart';
import 'support/fake_native_uploads.dart';

final _t0 = DateTime.utc(2026, 3, 1);
final _origin = Uri.parse('https://home.example.test');
const _account = 'stube:identity:account:alex';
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

base class _Library implements LibrarySource {
  var assetList = <LibraryAsset>[];
  var opened = 0;

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  /// While set, the scan waits here before it lists anything.
  Completer<void>? scanHold;
  var scanStarted = Completer<void>();

  @override
  Stream<LibraryAsset> assets() async* {
    if (!scanStarted.isCompleted) scanStarted.complete();
    await scanHold?.future;
    yield* Stream.fromIterable(assetList);
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened++;
    return Stream.value(_bytes(int.parse(localId.substring(1))));
  }
}

/// A library with one album of the person's own, "Trips".
final class _AlbumLibrary extends _Library implements LibraryAlbumSource {
  var trips = <String>{};

  @override
  Future<List<LibraryAlbum>> albums() async => [
    LibraryAlbum(id: 'trips', name: 'Trips', count: trips.length),
  ];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async =>
      albumIds.contains('trips') ? trips : {};

  @override
  Stream<LibraryListing> listing() => assets().map(LibraryListing.of);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// A library whose photos are all in the iCloud Shared Album "Trip". [mixedUp] names photos the
/// phone gives another one's file for.
final class _SharedLibrary extends _AlbumLibrary implements SharedAlbumSource {
  final mixedUp = <String, int>{};

  @override
  Stream<LibraryListing> listing() => const Stream.empty();

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => [
    LibraryAlbum(id: 'trip', name: 'Trip', count: assetList.length),
  ];

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) =>
      assets().map(LibraryListing.of);

  @override
  Future<LibraryAsset?> named(String localId) async =>
      assetList.where((a) => a.localId == localId).firstOrNull;

  @override
  Stream<List<int>> open(String localId, String resource) {
    final other = mixedUp[localId];
    return super.open(other == null ? localId : 'p$other', resource);
  }
}

/// Holds the next read of the device table while [hold] is set.
final class _DevicesGate extends QueryInterceptor {
  Completer<void>? hold;
  var reads = Completer<void>();

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    if (statement.contains('FROM "device"') && hold != null) {
      if (!reads.isCompleted) reads.complete();
      await hold!.future;
    }
    return super.runSelect(executor, statement, args);
  }
}

final class _Space implements StagingSpaceBridge {
  _Space(this.free);
  int free;
  final asked = <String>[];

  @override
  Future<int> freeBytes(String path) async {
    asked.add(path);
    return free;
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late AccountDirectories directories;
  late Directory durable;
  late _DevicesGate devicesGate;
  late Completer<void> sessionEnd;
  late Directory locks;
  late BackupLedger ledger;
  late AccountSession session;
  late FakeFilesServer files;
  late FakeUploadServer uploads;
  late List<http.BaseRequest> requests;
  late http.Client network;
  late _Library library;
  late _Space space;
  var current = true;
  var conditions = _wifi;
  var policy = const BackupPolicy();
  late bool Function(http.BaseRequest) refused;

  LibraryAsset photo(int n) => LibraryAsset(
    localId: 'p$n',
    kind: LibraryKind.photo,
    originalName: 'IMG_$n.jpg',
    modifiedAt: _t0.add(Duration(days: n)),
    takenAt: _t0.add(Duration(days: n)),
  );

  AccountScope scopeOf(String account, [Uri? server]) =>
      backupScopeFor(server ?? _origin, account);

  Future<AccountSession> sessionFor(
    String account, {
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
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: account, sessionId: 'session-1'),
      server: _origin,
    );
    return AccountSession(
      record: AccountRecord(server: _origin, accountId: account),
      server: Server(
        origin: _origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  ForegroundBackup assemble({
    BackupLedger? onLedger,
    String deviceId = 'dev-1',
    Future<BackupPolicy?> Function()? savedPolicy,
    AccountSession? as,
    StagingSpaceBridge? bridge,
    int chunkReserveBytes = 0,
    NativeUploads? nativeUploads,
    Future<void> Function(Directory)? makeDirectory,
    Future<void> Function(AccountSession)? onAuthenticationFailure,
    DateTime? Function()? since,
    Set<String>? sharedAlbums,
    DateTime Function()? clock,
    Future<void> Function(Duration)? sleep,
  }) => ForegroundBackup(
    session: as ?? session,
    enrolled: BackupEnrolled(
      ledger: onLedger ?? ledger,
      deviceId: deviceId,
      deviceName: 'Pixel',
    ),
    directories: directories,
    source: library,
    conditions: () async => conditions,
    policy: () => policy,
    savedPolicy: savedPolicy,
    since: since ?? () => null,
    sharedAlbums: () => sharedAlbums,
    isCurrent: () => current,
    sessionEnded: sessionEnd.future,
    onAuthenticationFailure: onAuthenticationFailure ?? (_) async {},
    httpClient: network,
    uploadClient: network,
    stagingSpace: bridge ?? space,
    chunkReserveBytes: chunkReserveBytes,
    nativeUploads: nativeUploads,
    clock: clock ?? () => DateTime.utc(2026, 4, 1),
    sleep: sleep ?? (_) async {},
    makeDirectory: makeDirectory ?? (d) => d.create(recursive: true),
  );

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('fgb');
    directories = AccountDirectories(Directory('${dir.path}/app'));
    durable = directories.durableFor(_origin, _account)
      ..createSync(recursive: true);
    devicesGate = _DevicesGate();
    sessionEnd = Completer<void>();
    locks = Directory('${dir.path}/locks')..createSync();
    ledger = await BackupLedger.open(
      NativeDatabase.memory().interceptWith(devicesGate),
      scopeOf(_account),
    );
    await ledger.registerDevice(
      id: 'dev-1',
      owner: scopeOf(_account),
      household: 'h1',
      name: 'Pixel',
      createdAt: _t0,
    );
    session = await sessionFor(_account);
    files = FakeFilesServer();
    uploads = FakeUploadServer();
    requests = [];
    refused = (_) => false;
    network = MockClient.streaming((request, body) async {
      requests.add(request);
      if (refused(request)) {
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
    space = _Space(100 << 30);
    current = true;
    conditions = _wifi;
    policy = const BackupPolicy();
  });
  tearDown(() async {
    await ledger.close();
    dir.deleteSync(recursive: true);
  });

  void claim(Iterable<int> ns) {
    for (final n in ns) {
      files.claimed.add(_hashOf(_bytes(n)));
    }
  }

  List<String> filed() => [
    for (final n in files.nodes.values)
      if (n.kind == 'file' && n.live) n.name,
  ];

  test('no_report_when_saved_policy_is_unavailable', () async {
    library.assetList = [photo(1)];
    claim([1]);
    await assemble(savedPolicy: () async => null).run();
    expect(
      requests.where((r) => r.url.path.endsWith('/phone-backups')),
      isEmpty,
    );
  });

  test('phone_report_failure_keeps_upload_result', () async {
    library.assetList = [photo(1)];
    claim([1]);
    final inner = network;
    Map<String, dynamic>? sent;
    network = MockClient.streaming((request, body) async {
      final bytes = await body.toBytes();
      if (request.url.path == '/api/photos/v1/phone-backups') {
        sent = jsonDecode(utf8.decode(bytes)) as Map<String, dynamic>;
        return http.StreamedResponse(const Stream.empty(), 503);
      }
      return inner.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = bytes,
      );
    });

    final result = await assemble().run() as RunEnded;

    expect(result.stopReason, isNull);
    expect(filed(), hasLength(1));
    expect(sent, {
      'household': 'h1',
      'report': {
        'device_id': 'dev-1',
        'observed_ms': DateTime.utc(2026, 4, 1).millisecondsSinceEpoch,
        'last_completed_ms': DateTime.utc(2026, 4, 1).millisecondsSinceEpoch,
        'completed': true,
        'done': 1,
        'failed': 0,
        'queued': 0,
        'skipped': 0,
        'unread_shared': 0,
      },
    });
  });

  group('a scheduled run without the system\'s uploads (Android)', () {
    late AutomaticBackupSwitch automatic;

    setUp(() {
      automatic = AutomaticBackupSwitch(durable, scopeOf(_account));
      library.assetList = [photo(1)];
      claim([1]);
    });

    test('does_nothing_while_automatic_backup_is_off', () async {
      final result = await assemble().run(origin: RunOrigin.scheduled);

      expect(result, isA<RunNotStarted>());
      expect(requests, isEmpty);
      expect(filed(), isEmpty);
    });

    test('sends_the_photos_itself_while_automatic_backup_is_on', () async {
      await automatic.write(on: true);

      final ended =
          await assemble().run(origin: RunOrigin.scheduled) as RunEnded;

      expect(ended.stopReason, isNull);
      expect(filed(), hasLength(1));
    });

    test('a_stopped_one_leaves_the_lock_free_for_back_up_now', () async {
      await automatic.write(on: true);
      final stop = Completer<void>();
      final answer = network;
      var stopped = false;
      network = MockClient.streaming((request, body) async {
        if (!stopped) {
          stopped = true;
          stop.complete();
        }
        return answer.send(
          http.Request(request.method, request.url)
            ..headers.addAll(request.headers)
            ..bodyBytes = await body.toBytes(),
        );
      });

      await assemble().run(origin: RunOrigin.scheduled, cancel: stop.future);
      final ended = await assemble().run() as RunEnded;

      expect(ended.stopReason, isNull);
      expect(filed(), hasLength(1));
    });
  });

  group('with the system\'s background uploads', () {
    late Directory chunks;
    late FakeNativeUploads native;
    const accountKey = 'https://home.example.test|$_account';

    late AutomaticBackupSwitch automatic;

    setUp(() async {
      chunks = Directory('${dir.path}/chunks')..createSync();
      native = FakeNativeUploads(chunks)..serverFor = network;
      automatic = AutomaticBackupSwitch(durable, scopeOf(_account));
      await automatic.write(on: true);
    });

    test(
      'a_scheduled_run_hands_the_append_to_the_system_and_links_nothing',
      () async {
        library.assetList = [photo(1)];

        final ended = await assemble(
          nativeUploads: native,
        ).run(origin: RunOrigin.scheduled) as RunEnded;

        expect(ended.stopReason, isNull);
        expect(ended.uploaded, 0, reason: 'sent is not backed up');
        expect(native.submitted, hasLength(1));
        expect(native.authorizations.single, 'Bearer active-token');
        expect(files.nodes.values.where((n) => n.kind == 'file'), isEmpty);
        final row = await ledger.asset(
          AssetKey(deviceId: 'dev-1', localId: 'p1', resource: 'photo'),
        );
        expect(row!.status, 'uploading');
      },
    );

    test(
      'the_run_after_the_system_sent_it_links_and_drops_the_chunk',
      () async {
        library.assetList = [photo(1)];
        await assemble(nativeUploads: native).run(origin: RunOrigin.scheduled);
        await native.finish(native.chunks.single, const NativeAccepted(null));
        claim([1]);

        final ended = await assemble(
          nativeUploads: native,
        ).run(origin: RunOrigin.scheduled) as RunEnded;

        expect(ended.uploaded, 1);
        expect(filed(), ['IMG_1.jpg']);
        expect(native.chunks, isEmpty);
        expect(chunks.listSync(), isEmpty);
      },
    );

    test('a_run_the_person_started_stops_the_systems_task_and_sends_the_item_itself', () async {
      library.assetList = [photo(1)];
      await assemble(nativeUploads: native).run(origin: RunOrigin.scheduled);
      expect(native.running, 1);

      claim([1]);
      final ended = await assemble(nativeUploads: native).run() as RunEnded;

      expect(native.quiesced, hasLength(1));
      expect(ended.uploaded, 1);
      expect(native.chunks, isEmpty);
      expect(
        native.submitted,
        hasLength(1),
        reason: 'nothing new was handed over',
      );
    });

    test('a_scheduled_run_first_drops_what_the_system_holds_for_an_item_the_ledger_does_not_upload', () async {
      library.assetList = [photo(1)];
      await native.directory(accountKey, NativeTransferPolicy.wifiOnly);
      File('${chunks.path}/stray').writeAsBytesSync([1, 2, 3]);
      await native.submit(
        accountKey,
        NativeTransferPolicy.wifiOnly,
        id: 'stray',
        itemKey: ItemKeyCodec.encode('gone', 'photo'),
        file: 'stray',
        url: 'https://home.example.test/api/v1/uploads/x',
        offset: 0,
        length: 3,
        headers: const {},
        authorization: 'Bearer old',
      );

      await assemble(nativeUploads: native).run(origin: RunOrigin.scheduled);

      expect(native.chunks.map((c) => c.itemKey), [
        ItemKeyCodec.encode('p1', 'photo'),
      ]);
      expect(native.swept, 1);
    });

    test('a_scheduled_run_keeps_room_for_the_chunk_copies', () async {
      library.assetList = [photo(1)];
      space.free = (1 << 30) + (100 << 20);

      final ended = await assemble(
        nativeUploads: native,
      ).run(origin: RunOrigin.scheduled) as RunEnded;

      expect(ended.stopReason, 'waiting-for-space');
      expect(native.submitted, isEmpty);
    });

    test('a_scheduled_run_with_automatic_backup_off_hands_nothing_over_and_stops_the_system', () async {
      library.assetList = [photo(1)];
      await assemble(nativeUploads: native).run(origin: RunOrigin.scheduled);
      expect(native.chunks, hasLength(1));
      await automatic.write(on: false);

      final result = await assemble(nativeUploads: native)
          .run(origin: RunOrigin.scheduled);

      expect(result, isA<RunNotStarted>());
      expect(native.chunks, isEmpty, reason: 'what the system held is gone');
      expect(chunks.listSync(), isEmpty);
      expect(native.submitted, hasLength(1), reason: 'nothing new');
    });

    test(
      'a_scheduled_run_whose_journal_cannot_be_read_hands_nothing_over',
      () async {
        library.assetList = [photo(1)];
        native.failing['list'] = StateError('journal');

        final result = await assemble(nativeUploads: native)
            .run(origin: RunOrigin.scheduled);

        expect(result, isA<RunNotStarted>());
        expect(native.submitted, isEmpty);
        expect(native.sessions, isEmpty);
      },
    );

    test('an_item_whose_old_chunk_does_not_stop_gets_nothing_new_and_the_others_go_on', () async {
      // p1 goes out over mobile data; the person then chooses Wi-Fi only.
      policy = const BackupPolicy(cellular: CellularUse.photos);
      conditions = _cellular;
      library.assetList = [photo(1)];
      await assemble(nativeUploads: native).run(origin: RunOrigin.scheduled);
      final old = native.chunks.single;
      expect(old.session, endsWith('.ce'));
      policy = const BackupPolicy();
      conditions = _wifi;
      native.quiet = false;
      library.assetList = [photo(2), photo(1)];

      final ended = await assemble(
        nativeUploads: native,
      ).run(origin: RunOrigin.scheduled) as RunEnded;

      expect(ended.stopReason, isNull);
      final byItem = {for (final c in native.chunks) c.itemKey: c};
      expect(
        byItem[ItemKeyCodec.encode('p1', 'photo')]?.id,
        old.id,
        reason: 'its old chunk is left as it is, and nothing new is made',
      );
      expect(
        native.submitted.where(
          (c) => c.itemKey == ItemKeyCodec.encode('p1', 'photo'),
        ),
        hasLength(1),
      );
      expect(
        byItem.keys,
        contains(ItemKeyCodec.encode('p2', 'photo')),
        reason: 'another item goes on',
      );
    });

    /// The first chunk is held at the system's door while the person turns the choice off. The
    /// write is made only once [others] more chunks are with the system, so the order does not
    /// depend on how fast the host is.
    void turnOffWhileTheFirstChunkIsHeld({int others = 0}) {
      var first = true;
      native.beforeSubmit = () async {
        if (!first) return;
        first = false;
        for (var i = 0; i < 500 && native.submitted.length < others; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
        }
        await automatic.write(on: false);
      };
    }

    test('turning_automatic_backup_off_during_a_scheduled_run_stops_the_next_chunk', () async {
      // One transfer at a time (mobile data): the next chunk is cut only after the first is with
      // the system, which was after the choice was saved, so it is never handed over.
      policy = const BackupPolicy(cellular: CellularUse.photos);
      conditions = _cellular;
      library.assetList = [photo(3), photo(2), photo(1)];
      turnOffWhileTheFirstChunkIsHeld();

      final ended = await assemble(
        nativeUploads: native,
      ).run(origin: RunOrigin.scheduled) as RunEnded;

      expect(ended.stopReason, 'automatic-off');
      expect(
        requests.where((r) => r.url.path.endsWith('/phone-backups')),
        isEmpty,
      );
      expect(native.submitted.map((c) => c.itemKey), [
        ItemKeyCodec.encode('p3', 'photo'),
      ], reason: 'only the chunk that was already at the door');
      expect(native.chunks, isEmpty, reason: 'and that one was dropped again');
    });

    test('turning_automatic_backup_off_while_several_chunks_are_in_flight_leaves_nothing_with_the_system', () async {
      // Wi-Fi allows several transfers at once: a chunk may pass its last look before the choice is
      // saved. The look after its submit finds the choice off and drops it, so what counts is that
      // nothing stays, not that nothing was ever submitted.
      library.assetList = [photo(3), photo(2), photo(1)];
      turnOffWhileTheFirstChunkIsHeld(others: 2);

      final ended = await assemble(
        nativeUploads: native,
      ).run(origin: RunOrigin.scheduled) as RunEnded;

      expect(ended.stopReason, 'automatic-off');
      expect(
        requests.where((r) => r.url.path.endsWith('/phone-backups')),
        isEmpty,
      );
      expect(
        native.submitted.map((c) => c.itemKey),
        contains(ItemKeyCodec.encode('p1', 'photo')),
        reason: 'the others passed their last look before the choice was saved',
      );
      expect(native.chunks, isEmpty);
      expect(
        native.stopped.any((s) => s.$2),
        isTrue,
        reason: 'stopped and dropped',
      );
    });

    test('a_signed_out_account_hands_nothing_to_the_system', () async {
      library.assetList = [photo(1)];
      await session.tokens.signOut();

      final result = await assemble(nativeUploads: native)
          .run(origin: RunOrigin.scheduled);

      expect(native.submitted, isEmpty);
      expect(native.sessions, isEmpty);
      expect(result, isA<RunEnded>());
    });
  });

  group('a run for the signed-in account', () {
    /// The server lists one restore and has none of the files; [asked] collects what for.
    void restored(List<String> asked, {int exists = 200}) {
      final answer = network;
      network = MockClient.streaming((request, body) async {
        final bytes = await body.toBytes();
        http.StreamedResponse json(Object value, [int status = 200]) =>
            http.StreamedResponse(
              Stream.value(utf8.encode(jsonEncode(value))),
              status,
              headers: {'content-type': 'application/json'},
            );
        if (request.url.path == '/api/v1/me/households') {
          return json({
            'items': [
              {
                'id': 'h1',
                'name': 'Home',
                'role': 'member',
                'current': true,
                'restores': [
                  {'id': 'r1', 'backup_taken_at': '2026-01-01T00:00:00Z'},
                ],
              },
            ],
            'next_cursor': null,
          });
        }
        if (request.url.path == '/api/files/v1/nodes/exists') {
          final ids = ((jsonDecode(utf8.decode(bytes)) as Map)['ids'] as List)
              .cast<String>();
          asked.addAll(ids);
          return json({
            'exists': [
              for (final id in ids)
                if (id.contains(':folder:')) id,
            ],
            'gone': [
              for (final id in ids)
                if (id.contains(':file:')) id,
            ],
          }, exists);
        }
        return answer.send(
          http.Request(request.method, request.url)
            ..headers.addAll(request.headers)
            ..bodyBytes = bytes,
        );
      });
    }

    test('a_restore_is_checked_before_the_run_sends', () async {
      library.assetList = [photo(1)];
      claim([1]);
      await assemble().run();
      files.loseFiles();
      final asked = <String>[];
      restored(asked);

      final ended = await assemble().run() as RunEnded;

      expect((ended.uploaded, ended.stopReason), (1, null));
      expect(filed(), hasLength(1));
      expect(asked.where((id) => id.contains(':file:')), hasLength(1));
    });

    test('a_run_tells_the_open_app_whose_photos_it_added', () async {
      library.assetList = [photo(1)];
      claim([1]);
      final heard = Completer<String>();
      final news = BackupNews((accountKey) {
        if (!heard.isCompleted) heard.complete(accountKey);
      });
      addTearDown(news.dispose);

      await assemble().run();

      expect(
        await heard.future.timeout(const Duration(seconds: 5)),
        session.record.accountKey,
      );
    });

    test('a_server_without_the_question_leaves_the_backup_as_it_was', () async {
      library.assetList = [photo(1)];
      claim([1]);
      await assemble().run();
      library.assetList = [photo(2), photo(1)];
      claim([2]);
      restored([], exists: 404);

      final ended = await assemble().run() as RunEnded;

      expect((ended.uploaded, ended.stopReason), (1, null));
      expect(filed(), hasLength(2));
    });

    test(
      'backs_up_through_the_accounts_session_into_its_private_folder',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        claim([1, 2, 3]);
        final reports = <RunProgress>[];

        final result = await assemble().run(observer: reports.add);

        final ended = result as RunEnded;
        expect((ended.uploaded, ended.stopReason), (3, null));
        expect(
          filed(),
          unorderedEquals(['IMG_3.jpg', 'IMG_2.jpg', 'IMG_1.jpg']),
        );
        expect(requests, isNotEmpty);
        for (final r in requests) {
          expect(r.url.origin, 'https://home.example.test');
          expect(r.headers['authorization'], 'Bearer active-token');
        }
        expect(reports.last.isFinal, isTrue);
        expect(
          (reports.last.itemsDone, reports.last.bytesDone),
          (ended.uploaded, ended.bytes),
        );
        expect(uploads.uploadCount, 3);
      },
    );

    test('keeps_staging_and_its_lock_inside_the_accounts_folder', () async {
      library.assetList = [photo(1)];
      claim([1]);

      await assemble().run();

      final staging = backupStagingDirectory(durable, 'dev-1');
      expect(assemble().durable.path, durable.path);
      expect(
        durable.path,
        directories.durableFor(_origin, _account).path,
        reason: 'the run never takes a folder from the caller',
      );
      expect(staging.path.startsWith('${durable.path}/'), isTrue);
      expect(backupLockFile(durable).path, '${durable.path}/backup.lock');
      expect(staging.existsSync(), isTrue);
      expect(staging.listSync().whereType<File>(), isEmpty);
      expect(space.asked, everyElement(staging.path));
      expect(
        backupStagingDirectory(durable, 'dev-2').path,
        isNot(staging.path),
        reason: 'one staging folder per device',
      );
    });

    test('the_policy_is_read_at_every_run', () async {
      library.assetList = [photo(2), photo(1)];
      claim([1, 2]);
      conditions = _cellular;
      final runner = assemble();

      final first = await runner.run() as RunEnded;
      expect(first.stopReason, 'waiting-for-wifi');
      expect(
        requests.where((r) => r.url.path.endsWith('/phone-backups')),
        isEmpty,
      );
      expect(first.uploaded, 0);
      expect(uploads.uploadCount, 0);
      expect(
        requests.where((r) => r.url.path.startsWith('/api/files/v1/files')),
        isEmpty,
      );

      policy = const BackupPolicy(cellular: CellularUse.photos);
      final second = await runner.run() as RunEnded;
      expect((second.uploaded, second.stopReason), (2, null));
    });

    test(
      'the_start_day_is_read_once_per_run_and_limits_what_is_backed_up',
      () async {
        library.assetList = [photo(5), photo(1), photo(4)];
        claim([1, 4, 5]);
        var reads = 0;
        final day = _t0.add(const Duration(days: 3));
        final runner = assemble(
          since: () {
            reads++;
            return day;
          },
        );

        final first = await runner.run() as RunEnded;

        expect(first.uploaded, 2);
        expect(reads, 1, reason: 'once, when the run starts');
        expect(filed().toSet(), {'IMG_5.jpg', 'IMG_4.jpg'});
      },
    );

    test(
      'a_scheduled_run_honours_battery_saver_an_explicit_one_does_not',
      () async {
        library.assetList = [photo(1)];
        claim([1]);
        conditions = const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
          batterySaver: true,
        );
        await AutomaticBackupSwitch(durable, scopeOf(_account)).write(on: true);
        final runner = assemble();

        final scheduled =
            await runner.run(origin: RunOrigin.scheduled) as RunEnded;
        expect(scheduled.stopReason, 'battery-saver');
        expect(
          requests.where((r) => r.url.path.endsWith('/phone-backups')),
          isEmpty,
        );

        final explicit = await runner.run() as RunEnded;
        expect((explicit.uploaded, explicit.stopReason), (1, null));
      },
    );

    test('too_little_room_stops_before_anything_is_staged_or_sent', () async {
      library.assetList = [photo(1)];
      claim([1]);
      space.free = 0;

      final ended = await assemble().run() as RunEnded;

      expect(ended.stopReason, 'waiting-for-space');
      expect(library.opened, 0);
      expect(uploads.uploadCount, 0);
      expect(
        requests.where((r) => r.url.path.endsWith('/phone-backups')),
        isNotEmpty,
        reason: 'a scan interrupted during staging still reports its status',
      );
    });

    test(
      'room_for_the_systems_chunks_is_kept_back_before_anything_is_staged',
      () async {
        library.assetList = [photo(1)];
        claim([1]);
        space.free = (1 << 30) + (100 << 20);

        final ended =
            await assemble(chunkReserveBytes: 256 << 20).run() as RunEnded;

        expect(ended.stopReason, 'waiting-for-space');
        expect(library.opened, 0);
      },
    );

    test('the_same_room_is_enough_without_the_reserve', () async {
      library.assetList = [photo(1)];
      claim([1]);
      space.free = (1 << 30) + (100 << 20);

      final ended = await assemble().run() as RunEnded;

      expect((ended.uploaded, ended.stopReason), (1, null));
    });

    test('a_reserve_that_fits_changes_nothing', () async {
      library.assetList = [photo(1)];
      claim([1]);

      final ended =
          await assemble(chunkReserveBytes: 256 << 20).run() as RunEnded;

      expect((ended.uploaded, ended.stopReason), (1, null));
    });

    test('a_cancel_stops_the_run_and_the_next_one_finishes_the_rest', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      claim([1, 2, 3]);
      final cancel = Completer<void>();
      files.before = (request) async {
        if (request.method == 'POST' && request.path == '/api/files/v1/files') {
          if (!cancel.isCompleted) cancel.complete();
        }
      };
      final runner = assemble();

      final first = await runner.run(cancel: cancel.future) as RunEnded;
      expect(first.stopReason, 'cancelled');
      expect(first.uploaded, lessThan(3));

      files.before = null;
      final second = await runner.run() as RunEnded;
      expect(second.stopReason, isNull);
      expect(filed(), unorderedEquals(['IMG_3.jpg', 'IMG_2.jpg', 'IMG_1.jpg']));
    });

    test('an_account_switch_ends_the_run', () async {
      library.assetList = [photo(2), photo(1)];
      claim([1, 2]);
      files.before = (request) async {
        if (request.method == 'POST' && request.path == '/api/files/v1/files') {
          if (!sessionEnd.isCompleted) sessionEnd.complete();
        }
      };

      final ended = await assemble().run() as RunEnded;

      expect(ended.stopReason, 'account-switched');
    });

    test(
      'a_second_run_of_the_account_waits_for_nobody_and_does_nothing',
      () async {
        library.assetList = [photo(1)];
        claim([1]);
        final gate = Completer<void>();
        final started = Completer<void>();
        files.before = (request) async {
          if (request.method == 'POST' &&
              request.path == '/api/files/v1/files') {
            started.complete();
            await gate.future;
          }
        };
        final first = assemble().run();
        await started.future;
        final seenBefore = requests.length;

        final second = await assemble().run();

        expect(second, isA<RunNotStarted>());
        expect(requests.length, seenBefore, reason: 'it sent nothing');
        gate.complete();
        expect((await first as RunEnded).uploaded, 1);
      },
    );
  });

  group('a server that refuses the sign-in', () {
    late int refreshes;
    late int signedOut;
    var endpointStatus = 200;

    Future<http.Response> tokenEndpoint(http.Request request) async {
      refreshes++;
      return endpointStatus == 200
          ? http.Response(
              jsonEncode({
                'access_token': 'token-$refreshes',
                'refresh_token': 'refresh-$refreshes',
                'token_type': 'Bearer',
                'expires_in': 3600,
              }),
              200,
            )
          : http.Response('{"error":"invalid_grant"}', endpointStatus);
    }

    setUp(() async {
      refreshes = 0;
      signedOut = 0;
      endpointStatus = 200;
      session = await sessionFor(_account, tokenEndpoint: tokenEndpoint);
      // One transfer at a time: two first links at once can make the folder twice.
      policy = const BackupPolicy(cellular: CellularUse.photos);
      conditions = _cellular;
      library.assetList = [photo(2), photo(1)];
      claim([1, 2]);
    });

    // Time moves only when the run sleeps, so a wait it parks for comes due.
    var now = DateTime.utc(2026, 4, 1);

    ForegroundBackup refusing() => assemble(
      onAuthenticationFailure: (_) async => signedOut++,
      clock: () => now,
      sleep: (wait) async => now = now.add(wait),
    );

    int appends() => requests.where((r) => r.method == 'PATCH').length;

    Future<void> expectUntouched() async {
      for (final n in [1, 2]) {
        final row = await ledger.asset(
          AssetKey(deviceId: 'dev-1', localId: 'p$n', resource: 'photo'),
        );
        expect(row?.attempts ?? 0, 0, reason: 'p$n');
        expect(row?.status, isNot(anyOf('failed', 'skipped')), reason: 'p$n');
      }
    }

    for (final origin in RunOrigin.values) {
      test('a_refused_fresh_token_stops_the_run_and_counts_nothing '
          '(${origin.name})', () async {
        library.assetList = [photo(1)];
        refused = (r) => r.method == 'PATCH';
        await AutomaticBackupSwitch(durable, scopeOf(_account)).write(on: true);

        final ended = await refusing().run(origin: origin) as RunEnded;

        expect(
          (appends(), refreshes, ended.stopReason),
          (2, 1, 'sign-in-refused'),
        );
        expect(signedOut, 0);
        final row = await ledger.asset(
          const AssetKey(deviceId: 'dev-1', localId: 'p1', resource: 'photo'),
        );
        expect((row!.status, row.attempts), ('uploading', 0));
      });
    }

    test('refused_earlier_requests_stop_the_run_and_send_no_more', () async {
      refused = (_) => true;

      final ended = await refusing().run() as RunEnded;

      expect(ended.stopReason, 'sign-in-refused');
      expect(requests, hasLength(2));
      expect(refreshes, 1);
      expect(signedOut, 0);
      await expectUntouched();
    });

    test('a_token_the_refresh_cures_backs_everything_up', () async {
      refused = (r) => r.headers['authorization'] == 'Bearer active-token';

      final ended = await refusing().run() as RunEnded;

      expect((ended.stopReason, ended.uploaded), (null, 2));
      expect(refreshes, 1);
    });

    test('a_later_expiry_in_the_same_run_is_refreshed_again', () async {
      var appended = 0;
      refused = (r) {
        final token = r.headers['authorization'];
        if (r.method == 'PATCH' && token != 'Bearer active-token') appended++;
        return token == 'Bearer active-token' ||
            token == 'Bearer token-1' && appended > 1;
      };

      final ended = await refusing().run() as RunEnded;

      expect((ended.stopReason, ended.uploaded), (null, 2));
      expect((refreshes, signedOut), (2, 0));
    });

    test('a_refresh_that_could_not_happen_is_not_a_refusal', () async {
      endpointStatus = 503;
      refused = (_) => true;

      final ended = await refusing().run() as RunEnded;

      expect(ended.stopReason, isNot('sign-in-refused'));
      expect(signedOut, 0);
    });

    test('a_refused_refresh_still_ends_the_session', () async {
      endpointStatus = 400;
      refused = (_) => true;

      final ended = await refusing().run() as RunEnded;

      expect(signedOut, greaterThan(0));
      expect(ended.stopReason, isNot('sign-in-refused'));
    });

    test('a_refused_background_chunk_stops_the_third_wake', () async {
      await AutomaticBackupSwitch(durable, scopeOf(_account)).write(on: true);
      final native = FakeNativeUploads(
        Directory('${dir.path}/chunks')..createSync(),
      );
      library.assetList = [photo(1)];
      Future<RunEnded> wake() async =>
          await assemble(nativeUploads: native).run(origin: RunOrigin.scheduled)
              as RunEnded;
      Future<void> refuseChunks() async {
        for (final chunk in native.chunks.where((c) => c.running)) {
          await native.finish(chunk, const NativeAuthStale());
        }
      }

      await wake();
      await refuseChunks();
      await wake();
      expect((refreshes, native.resubmits), (1, 1));
      await refuseChunks();
      final third = await wake();

      expect(third.stopReason, 'sign-in-refused');
      expect(native.chunks, isEmpty);
      expect(signedOut, 0);
      await expectUntouched();

      await wake();
      expect(native.chunks, hasLength(1), reason: 'the next run tries again');
    });

    test(
      'a_background_refresh_that_could_not_happen_resends_nothing',
      () async {
        await AutomaticBackupSwitch(durable, scopeOf(_account)).write(on: true);
        final native = FakeNativeUploads(
          Directory('${dir.path}/chunks')..createSync(),
        );
        library.assetList = [photo(1)];
        Future<RunEnded> wake() async =>
            await assemble(nativeUploads: native)
                    .run(origin: RunOrigin.scheduled)
                as RunEnded;

        await wake();
        endpointStatus = 503;
        await native.finish(native.chunks.single, const NativeAuthStale());
        for (var i = 0; i < 2; i++) {
          final ended = await wake();

          expect(ended.stopReason, isNot('sign-in-refused'));
          expect(native.resubmits, 0, reason: 'only the refused token is left');
          expect(
            native.chunks.where((c) => c.running),
            isEmpty,
            reason: 'no answer to come, so nothing wakes the app',
          );
        }
        expect(signedOut, 0);
        await expectUntouched();

        endpointStatus = 200;
        await wake();
        expect(native.resubmits, 1);
      },
    );

    test('the_next_run_tries_again_and_goes_through', () async {
      refused = (r) => r.method == 'PATCH';
      await refusing().run();
      refused = (_) => false;

      final ended = await refusing().run() as RunEnded;

      expect((ended.stopReason, ended.uploaded), (null, 2));
    });
  });

  group('phone albums when a run was interrupted', () {
    late _AlbumLibrary phone;
    // The assets in the album in Stube, and the paths asked for, in order.
    late List<String> inAlbum;
    late List<String> asked;

    String assetOf(String hash) =>
        'stube:photos:asset:00000000-0000-7000-8000-${hash.substring(0, 12)}';

    setUp(() async {
      phone = _AlbumLibrary();
      library = phone;
      inAlbum = [];
      asked = [];
      File('${durable.path}/backup-setup.json').writeAsStringSync(
        jsonEncode({
          'version': 1,
          'state': 'complete',
          'server': scopeOf(_account).server,
          'account': _account,
          'deviceId': 'dev-1',
          'deviceName': 'Pixel',
          'household': 'h1',
          'policy': {
            'cellular': 'never',
            'pauseOnBatterySaver': true,
            'onlyWhileCharging': false,
            'includeVideos': true,
          },
          'since': null,
          'confirmedAt': 0,
        }),
      );
      await PhoneAlbumRecord.of(durable).setEnabled(on: true);
      final answer = network;
      const album = '00000000-0000-7000-8000-000000000001';
      network = MockClient.streaming((request, body) async {
        final bytes = await body.toBytes();
        final path = request.url.path;
        asked.add(path);
        http.StreamedResponse json(Object value, [int status = 200]) =>
            http.StreamedResponse(
              Stream.value(utf8.encode(jsonEncode(value))),
              status,
              headers: {'content-type': 'application/json'},
            );
        Map<String, Object?> sent() =>
            jsonDecode(utf8.decode(bytes)) as Map<String, Object?>;
        if (path == '/api/photos/v1/assets/lookup') {
          return json({
            'found': {
              for (final hash in (sent()['blake3']! as List).cast<String>())
                hash: assetOf(hash),
            },
          });
        }
        if (path == '/api/photos/v1/albums') {
          if (request.method == 'GET') {
            return json({'items': <Object>[], 'next_cursor': null});
          }
          return json({
            'id': 'stube:photos:album:$album',
            'title': sent()['title'],
            'description': '',
            'role': 'owner',
          }, 201);
        }
        if (path == '/api/photos/v1/albums/$album/assets') {
          final assets = (sent()['assets']! as List).cast<String>();
          inAlbum.addAll(assets);
          return json({'added': assets, 'skipped': <Object>[]});
        }
        return answer.send(
          http.Request(request.method, request.url)
            ..headers.addAll(request.headers)
            ..bodyBytes = bytes,
        );
      });
      phone.assetList = [photo(3), photo(2), photo(1)];
      phone.trips = {'p1', 'p2', 'p3'};
      claim([1, 2, 3]);
    });

    /// Runs until the first photo is backed up, and is cancelled there.
    Future<void> interrupted() async {
      final cancel = Completer<void>();
      files.before = (request) async {
        if (request.method == 'POST' && request.path == '/api/files/v1/files') {
          if (!cancel.isCompleted) cancel.complete();
        }
      };
      final ended = await assemble().run(cancel: cancel.future) as RunEnded;
      files.before = null;
      expect(ended.stopReason, 'cancelled');
      expect(ended.uploaded, inInclusiveRange(1, 2));
      expect(inAlbum, isEmpty);
      asked.clear();
    }

    test('the_next_run_first_fills_them_with_what_is_backed_up', () async {
      await interrupted();
      final done = (await ledger.uploadedHashes('dev-1')).values;
      final expected = done.map(assetOf).toSet();
      final cancel = Completer<void>();
      files.before = (request) async {
        if (!cancel.isCompleted) cancel.complete();
      };

      await assemble().run(cancel: cancel.future);

      expect(inAlbum.toSet(), expected, reason: 'before this run sent more');
    });

    test('a_finished_run_adds_the_rest_once', () async {
      await interrupted();

      final ended = await assemble().run() as RunEnded;

      expect(ended.stopReason, isNull);
      expect(inAlbum, hasLength(3));
      expect(inAlbum.toSet(), hasLength(3));
    });

    test('nothing_is_asked_while_the_rules_forbid_the_network', () async {
      await interrupted();
      conditions = _cellular;

      await assemble().run();

      expect(asked.where((path) => path.contains('/photos/')), isEmpty);
      expect(inAlbum, isEmpty);
    });

    test('a_finished_run_leaves_the_next_one_nothing_to_catch_up', () async {
      await assemble().run();
      asked.clear();

      await assemble().run();

      expect(asked.where((path) => path.endsWith('/lookup')), isEmpty);
      expect(inAlbum, hasLength(3));
    });

    test('shared_files_an_older_app_mixed_up_are_sent_right_once', () async {
      final cloud = _SharedLibrary()
        ..assetList = [photo(3), photo(2), photo(1)]
        ..mixedUp['p1'] = 3;
      library = cloud;
      await assemble(sharedAlbums: everySharedAlbum).run();
      expect(inAlbum, isNot(contains(assetOf(_hashOf(_bytes(1))))));
      // An older app never looked.
      final looked = File('${durable.path}/shared-files-checked')..deleteSync();
      cloud.mixedUp.clear();

      final ended =
          await assemble(sharedAlbums: everySharedAlbum).run() as RunEnded;

      expect(ended.stopReason, isNull);
      final hashes = await ledger.uploadedHashes('dev-1');
      expect(hashes['p1'], _hashOf(_bytes(1)));
      expect(filed().where((name) => name.contains('edited')), isEmpty);
      expect(inAlbum, contains(assetOf(_hashOf(_bytes(1)))));
      expect(looked.existsSync(), isTrue);

      final opened = cloud.opened;
      await assemble(sharedAlbums: everySharedAlbum).run();
      expect(cloud.opened, opened, reason: 'looked at once');
    });
  });

  group('whose run it is', () {
    test('a_ledger_of_another_account_is_refused', () async {
      final other = await BackupLedger.open(
        NativeDatabase.memory(),
        scopeOf('stube:identity:account:bo'),
      );
      addTearDown(other.close);

      expect(() => assemble(onLedger: other), throwsA(isA<ArgumentError>()));
    });

    test('a_ledger_of_another_server_is_refused', () async {
      final other = await BackupLedger.open(
        NativeDatabase.memory(),
        scopeOf(_account, Uri.parse('https://other.example.test')),
      );
      addTearDown(other.close);

      expect(() => assemble(onLedger: other), throwsA(isA<ArgumentError>()));
    });

    for (final id in ['', '../x', 'a/b', r'a\b', '.', '..']) {
      test('a_device_id_that_is_not_a_folder_name_is_refused: "$id"', () {
        expect(() => assemble(deviceId: id), throwsA(isA<ArgumentError>()));
      });
    }

    test('a_session_that_is_no_longer_current_does_not_run', () async {
      library.assetList = [photo(1)];
      claim([1]);
      current = false;

      await expectLater(assemble().run(), throwsStateError);

      expect(requests, isEmpty);
      expect(library.opened, 0);
      expect(await ledger.run(1), isNull, reason: 'no run row either');
    });

    test('the_device_must_be_one_of_the_ledger', () async {
      library.assetList = [photo(1)];

      await expectLater(
        assemble(deviceId: 'dev-9').run(),
        throwsA(isA<LedgerUnknownDevice>()),
      );

      expect(requests, isEmpty);
      expect(
        Directory('${durable.path}/backup-staging/dev-9').existsSync(),
        isFalse,
        reason: 'nothing staged for a device the ledger does not know',
      );
    });

    group('the session ends', () {
      void expectNothingStarted() {
        expect(requests, isEmpty);
        expect(library.opened, 0);
        expect(uploads.uploadCount, 0);
        expect(space.asked, isEmpty);
      }

      for (final how in ['signal', 'poll', 'failing_signal']) {
        test('while_the_start_waits_for_the_ledger_($how)', () async {
          library.assetList = [photo(1)];
          claim([1]);
          devicesGate.hold = Completer<void>();
          final running = assemble().run();
          final outcome = expectLater(running, throwsStateError);
          await devicesGate.reads.future;

          switch (how) {
            case 'signal':
              sessionEnd.complete();
            case 'poll':
              current = false;
            default:
              sessionEnd.completeError(StateError('gone'));
          }
          devicesGate.hold!.complete();
          await outcome;

          expectNothingStarted();
          expect(
            Directory('${durable.path}/backup-staging').existsSync(),
            isFalse,
            reason: 'no staging folder is made for a session that has ended',
          );
          expect(await ledger.run(1), isNull, reason: 'no run row either');
        });
      }

      test('while_the_staging_folder_is_made', () async {
        library.assetList = [photo(1)];
        claim([1]);
        final made = Completer<void>();
        final hold = Completer<void>();
        final running = assemble(
          makeDirectory: (d) async {
            await d.create(recursive: true);
            made.complete();
            await hold.future;
          },
        ).run();
        final outcome = expectLater(running, throwsStateError);
        await made.future;

        sessionEnd.complete();
        await Future<void>.delayed(Duration.zero);
        hold.complete();
        await outcome;

        expect(requests, isEmpty);
        expect(library.opened, 0);
        expect(uploads.uploadCount, 0);
        expect(await ledger.run(1), isNull, reason: 'no run row');
      });

      test('before_the_run_asks_for_anything', () async {
        library.assetList = [photo(1)];
        claim([1]);
        sessionEnd.complete();

        await expectLater(assemble().run(), throwsStateError);

        expectNothingStarted();
      });

      test('while_the_library_is_scanned_nothing_more_is_opened', () async {
        library.assetList = [photo(2), photo(1)];
        claim([1, 2]);
        library.scanHold = Completer<void>();
        final running = assemble().run();
        await library.scanStarted.future;

        sessionEnd.complete();
        await Future<void>.delayed(Duration.zero);
        library.scanHold!.complete();
        final ended = await running as RunEnded;

        expect(ended.stopReason, 'account-switched');
        expect(ended.uploaded, 0);
        expect(library.opened, 0, reason: 'no photo was read after the end');
        expect(uploads.uploadCount, 0);
        expect(
          requests.where((r) => r.url.path.startsWith('/api/files/v1/files')),
          isEmpty,
          reason: 'no file was made in the private folder',
        );
      });
    });

    test('a_session_that_ends_mid_run_stops_sending_its_token', () async {
      library.assetList = [photo(2), photo(1)];
      claim([1, 2]);
      var flippedAt = -1;
      files.before = (request) async {
        if (flippedAt < 0 &&
            request.method == 'POST' &&
            request.path == '/api/files/v1/files') {
          current = false;
          flippedAt = requests.length;
        }
      };

      await assemble().run();

      expect(flippedAt, greaterThan(0));
      final after = requests.skip(flippedAt);
      expect(after, isNotEmpty);
      for (final r in after) {
        expect(r.headers['authorization'], isNull, reason: r.url.path);
      }
    });
  });

  group('the platform sources', () {
    test('the_device_library_and_the_free_space_are_built_without_asking', () {
      final source = deviceLibrarySource();
      final free = freeBytesOf(durable, bridge: space);

      expect(source, isA<LibrarySource>());
      expect(free, isA<Future<int> Function()>());
    });
  });
}
