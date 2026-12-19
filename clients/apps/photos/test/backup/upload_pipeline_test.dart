// The uploader's turn on one staged item, with the real SDK uploader and the real ledger
// against the SDK's fake upload server: check, create, append, resume and link, and what each
// ending leaves in the ledger and on disk.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/media_store_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/upload.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'support/fake_media_store.dart';
import 'support/fake_photo_library_platform.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _gib = 1 << 30;
const _primary = MediaStoreVolume(name: 'external_primary', version: '1337');

final _data = Uint8List.fromList(List.generate(10, (i) => i + 1));
final _hash = (Blake3Hasher()..update(_data)).finalizeHex();

AssetKey _key(int id) => AssetKey(
  deviceId: 'dev-1',
  localId: AndroidMediaIdentity(
    volume: _primary.name,
    version: _primary.version,
    mediaId: '$id',
  ).canonical,
  resource: 'photo',
);

final class _Linker implements BackupLinker {
  final requests = <LinkRequest>[];
  final answers = <LinkResult>[];

  @override
  Future<LinkResult> link(LinkRequest request) async {
    requests.add(request);
    return answers.isEmpty
        ? Linked(
            fileId: 'stube:files:file:${requests.length}',
            fileName: request.name,
          )
        : answers.removeAt(0);
  }
}

http.StreamedResponse _json(
  int status,
  Map<String, Object?> body, {
  Map<String, String> headers = const {},
  String type = 'application/json',
}) => http.StreamedResponse(
  Stream.value(utf8.encode(jsonEncode(body))),
  status,
  headers: {'content-type': type, ...headers},
);

http.StreamedResponse _problem(
  int status,
  String type, {
  Map<String, String> headers = const {},
}) => _json(
  status,
  {'type': type, 'title': 't', 'status': status},
  headers: headers,
  type: 'application/problem+json',
);

/// A completion that names other content than the upload was made for.
http.StreamedResponse _wrongCompletion(Seen request) => _json(
  201,
  {
    'upload_id': uploadId(1),
    'blake3': 'ff' * 32,
    'sha256': 'aa' * 32,
    'size': 10,
    'media_type': null,
    'claim_expires_at': '2031-01-01T00:00:00Z',
  },
  headers: {
    'location': '/api/v1/uploads/${uploadId(1)}',
    'upload-offset': '10',
    'upload-complete': '?1',
  },
);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory staging;
  late File ledgerFile;
  late BackupLedger ledger;
  late StagedCopies copies;
  late FakeUploadServer server;
  late _Linker linker;
  late List<String> keys;

  Future<BackupLedger> openLedger() =>
      BackupLedger.open(NativeDatabase(ledgerFile), _scope);

  /// A pipeline over a new uploader, as a restarted run builds one.
  UploadPipeline pipeline({int chunk = 4}) => UploadPipeline(
    ledger: ledger,
    deviceId: 'dev-1',
    copies: copies,
    linker: linker,
    jitter: () => 0,
    uploader: ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: server.client,
      ),
      store: LedgerUploadStateStore(ledger, 'dev-1'),
      chunkBytes: chunk,
      newIdempotencyKey: () {
        final key = 'key-${keys.length + 1}';
        keys.add(key);
        return key;
      },
    ),
  );

  /// A row `uploading` with its copy accepted, as `stageBackup` and `StagedCopies` leave it.
  Future<AssetKey> seed({int id = 1, List<int>? bytes}) async {
    final content = bytes ?? _data;
    final key = _key(id);
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: key.localId,
        resource: 'photo',
        modifiedAt: DateTime.utc(2026, 3, 1),
      ),
    ]);
    await ledger.markHashing(key);
    await ledger.recordHash(
      key,
      blake3: (Blake3Hasher()..update(content)).finalizeHex(),
      size: content.length,
    );
    await ledger.markUploading(key);
    copies.fileFor(key).writeAsBytesSync(content);
    return key;
  }

  Future<AssetRow> row(AssetKey k) async => (await ledger.asset(k))!;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('pipeline');
    staging = Directory('${dir.path}/staging')..createSync();
    ledgerFile = File('${dir.path}/ledger.sqlite');
    ledger = await openLedger();
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    copies = StagedCopies(staging);
    server = FakeUploadServer();
    linker = _Linker();
    keys = [];
  });
  tearDown(() async {
    await ledger.close();
    dir.deleteSync(recursive: true);
  });

  List<Seen> creations() => server
      .requests('POST')
      .where((r) => r.path != '/api/v1/blobs/check')
      .toList();

  test('present_hash_links_without_upload', () async {
    final k = await seed();
    server.present.add(_hash);

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(outcome, isA<ItemBackedUp>());
    expect(server.seen.map((r) => '${r.method} ${r.path}'), [
      'POST /api/v1/blobs/check',
    ]);
    expect(
      linker.requests.single.claimExpiresAt,
      DateTime.utc(2030, 1, 2, 3, 4, 5),
    );
    expect(linker.requests.single.blake3, _hash);
    expect(linker.requests.single.name, 'IMG_1.jpg');
    final done = await row(k);
    expect(done.status, 'done');
    expect(done.fileId, 'stube:files:file:1');
    expect(done.idemKey, isNull);
    expect(copies.fileFor(k).existsSync(), isFalse);
  });

  test(
    'a_new_item_is_checked_created_appended_linked_and_cleaned_up',
    () async {
      final k = await seed();

      final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

      expect(outcome, isA<ItemBackedUp>());
      expect(server.seen.first.path, '/api/v1/blobs/check');
      expect(creations(), hasLength(1));
      expect(server.requests('PATCH').map((p) => p.headers['upload-offset']), [
        '0',
        '4',
        '8',
      ]);
      expect(server.stored(uploadId(1)), _data);
      expect(
        server.seen.any((r) => r.headers.containsKey('repr-digest')),
        isFalse,
      );
      expect((await row(k)).status, 'done');
      expect(copies.fileFor(k).existsSync(), isFalse);
      expect(staging.listSync(), isEmpty);
    },
  );

  test('creation_retry_reuses_key_and_location', () async {
    final k = await seed();
    server.loseResponse = (r) => r.method == 'PATCH';

    final first = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(first, isA<ItemWaiting>());
    final saved = await row(k);
    expect(saved.status, 'uploading');
    expect(saved.idemKey, 'key-1');
    expect(saved.uploadUrl, '/api/v1/uploads/${uploadId(1)}');
    expect(await copies.find(saved), isNotNull);

    // The run is killed here; the next one opens the ledger again.
    await ledger.close();
    ledger = await openLedger();
    server.loseResponse = null;
    final second = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(second, isA<ItemBackedUp>());
    expect(keys, [
      'key-1',
    ], reason: 'the stored key was reused, no second one made');
    expect(creations().map((r) => r.headers['idempotency-key']).toSet(), {
      'key-1',
    });
    expect(server.uploadCount, 1);
    expect(server.stored(uploadId(1)), _data);
  });

  test('mismatching_offset_heads_and_resumes', () async {
    final k = await seed();
    var refused = false;
    server.intercept = (r) {
      if (r.method == 'PATCH' && !refused) {
        refused = true;
        return _problem(
          409,
          'https://iana.org/assignments/http-problem-types#mismatching-upload-offset',
        );
      }
      return null;
    };

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(outcome, isA<ItemBackedUp>());
    final methods = server.seen.map((r) => r.method).toList();
    expect(methods.indexOf('HEAD'), greaterThan(methods.indexOf('PATCH')));
    expect(server.stored(uploadId(1)), _data);
    expect(server.uploadCount, 1);
  });

  test('killed_mid_append_resumes_same_upload', () async {
    final k = await seed();
    server.intercept = (r) {
      if (r.method == 'PATCH' && r.headers['upload-offset'] != '0') {
        throw http.ClientException('killed');
      }
      return null;
    };

    final first = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(first, isA<ItemWaiting>());
    expect(server.stored(uploadId(1)), _data.sublist(0, 4));
    await ledger.close();
    ledger = await openLedger();
    server.intercept = null;
    server.seen.clear();

    final second = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(second, isA<ItemBackedUp>());
    expect(server.requests('PATCH').map((p) => p.headers['upload-offset']), [
      '4',
      '8',
    ]);
    expect(creations(), isEmpty, reason: 'no new upload was created');
    expect(server.uploadCount, 1);
    expect(server.stored(uploadId(1)), _data);
  });

  test('digest_mismatch_retries_once_then_fails', () async {
    final k = await seed();
    server.intercept = (r) =>
        r.method == 'PATCH' && r.headers['upload-complete'] == '?1'
        ? _wrongCompletion(r)
        : null;

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(outcome, isA<ItemFailed>());
    final failed = (outcome as ItemFailed).row;
    expect(failed.status, 'pending');
    expect(failed.attempts, 1);
    expect(failed.lastProblem, 'digest-mismatch');
    expect(failed.idemKey, isNull);
    expect(keys, ['key-1', 'key-2'], reason: 'one retry, under a new upload');
    expect(linker.requests, isEmpty);
    expect(copies.fileFor(k).existsSync(), isFalse);
  });

  test('one_digest_mismatch_then_a_good_upload_backs_the_item_up', () async {
    final k = await seed();
    var wrong = true;
    server.intercept = (r) {
      if (r.method == 'PATCH' &&
          r.headers['upload-complete'] == '?1' &&
          wrong) {
        wrong = false;
        return _wrongCompletion(r);
      }
      return null;
    };

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(outcome, isA<ItemBackedUp>());
    expect(keys, ['key-1', 'key-2']);
    expect((await row(k)).attempts, 0);
  });

  test('expired_upload_starts_new_one', () async {
    final k = await seed();
    server.loseResponse = (r) => r.method == 'PATCH';
    await pipeline().upload(k, name: 'IMG_1.jpg');
    final firstKey = (await row(k)).idemKey;
    server.loseResponse = null;
    server.forget(uploadId(1), status: 410);

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(outcome, isA<ItemBackedUp>());
    expect(firstKey, 'key-1');
    expect(keys, ['key-1', 'key-2']);
    expect(creations().map((r) => r.headers['idempotency-key']), [
      'key-1',
      'key-2',
    ]);
    expect(server.stored(uploadId(2)), _data);
  });

  test('a_link_that_is_not_ready_keeps_the_row_linking_and_the_next_turn_sends_no_bytes', () async {
    final k = await seed();
    linker.answers.add(const LinkLater());

    final first = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(first, isA<ItemWaiting>());
    expect((await row(k)).status, 'linking');
    expect(copies.fileFor(k).existsSync(), isTrue);
    server.seen.clear();

    final second = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(second, isA<ItemBackedUp>());
    expect(server.seen, isEmpty, reason: 'linking needs no bytes and no check');
    expect(linker.requests, hasLength(2));
    expect((await row(k)).status, 'done');
    expect(copies.fileFor(k).existsSync(), isFalse);
  });

  test('a_paused_link_keeps_everything_and_names_its_reason', () async {
    final k = await seed();
    linker.answers.add(const LinkPaused('folder-deleted'));

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect((outcome as ItemPaused).reason, 'folder-deleted');
    expect((await row(k)).status, 'linking');
  });

  test('a_refusal_pauses_the_backup_and_keeps_the_item_and_its_copy', () async {
    final k = await seed();
    server.failCreation('key-1', 403, 'urn:stube:problem:forbidden');

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect((outcome as ItemPaused).reason, 'upload-refused');
    expect((await row(k)).status, 'uploading');
  });

  test('a_lost_copy_releases_the_row_and_sends_nothing', () async {
    final k = await seed();
    copies.fileFor(k).deleteSync();

    final outcome = await pipeline().upload(k, name: 'IMG_1.jpg');

    expect(outcome, isA<ItemRestage>());
    final released = await row(k);
    expect(released.status, 'pending');
    expect(released.blake3, isNull);
    expect(released.attempts, 0);
    expect(server.seen, isEmpty);
  });

  test('rows_that_are_not_handed_over_are_not_taken', () async {
    final k = _key(9);
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: k.localId,
        resource: 'photo',
        modifiedAt: DateTime.utc(2026, 3, 1),
      ),
    ]);

    expect(
      (await pipeline().upload(k, name: 'x.jpg') as ItemNotReady).status,
      'pending',
    );
    expect(
      (await pipeline().upload(
        _key(404),
        name: 'x.jpg',
      ) as ItemNotReady).status,
      'unknown',
    );
    expect(server.seen, isEmpty);
  });

  test('a_cancel_stops_the_item_and_keeps_its_state', () async {
    final k = await seed();

    final outcome = await pipeline().upload(
      k,
      name: 'IMG_1.jpg',
      cancel: Future<void>.value(),
    );

    expect(outcome, isA<ItemCancelled>());
    expect((await row(k)).status, 'uploading');
    expect(copies.fileFor(k).existsSync(), isTrue);
  });

  test(
    'a_staged_library_is_backed_up_from_scan_to_done_without_a_live_copy_left',
    () async {
      final store =
          FakeMediaStore(
              [_primary],
              {
                'external_primary': [
                  row0(1, 'IMG_1.jpg', 300),
                  row0(2, 'VID_2.mp4', 200, video: true),
                ],
              },
            )
            ..content['external_primary/1'] = _data
            ..content['external_primary/2'] = Uint8List.fromList(
              List.generate(25, (i) => 200 - i),
            );
      final source = PhotoManagerLibrarySource(
        MediaStorePlatform(
          store,
          permissionSource: FakePhotoLibraryPlatform(const []),
        ),
        content: MediaStoreContent(store, chunkSize: 8),
      );
      final names = <String>[];

      final pass = await stageBackup(
        source: source,
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: () async => 100 * _gib,
        onStaged: (item) async {
          names.add('${item.key.localId}|${item.uploadName}');
          await copies.accept(item);
        },
      );
      expect((pass as StageFinished).counts.staged, 2);
      expect(await copies.livePaths(), hasLength(2));
      final p = pipeline();
      for (final entry in names) {
        final parts = entry.split('|');
        final key = AssetKey(
          deviceId: 'dev-1',
          localId: parts[0],
          resource: parts[1].endsWith('.mp4') ? 'video' : 'photo',
        );
        expect(await p.upload(key, name: parts[1]), isA<ItemBackedUp>());
      }

      expect(
        linker.requests.map((r) => r.name),
        unorderedEquals(['IMG_1.jpg', 'VID_2.mp4']),
      );
      expect(server.uploadCount, 2);
      expect(staging.listSync(), isEmpty);
      for (final r in linker.requests) {
        expect((await row(r.key)).status, 'done');
      }
    },
  );
}

MediaStoreRow row0(int id, String name, int added, {bool video = false}) =>
    row(id, name, added: added, video: video);
