// The uploader's turn on one staged item, with the real SDK uploader and the real ledger
// against the SDK's fake upload server: check, create, append, resume and link, and what each
// ending leaves in the ledger and on disk.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/media_store_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/resource_staging.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;
import 'package:stube_core/upload.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'support/fake_files_server.dart';
import 'support/fake_media_store.dart';
import 'support/fake_photo_library_platform.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _gib = 1 << 30;
const _primary = MediaStoreVolume(name: 'external_primary', version: '1337');

final _data = Uint8List.fromList(List.generate(10, (i) => i + 1));
final _hash = (Blake3Hasher()..update(_data)).finalizeHex();

AssetKey _key(int id, {String device = 'dev-1'}) => AssetKey(
  deviceId: device,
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
  var partCount = 0;

  Future<BackupLedger> openLedger() =>
      BackupLedger.open(NativeDatabase(ledgerFile), _scope);

  /// The SDK uploader over [store], as a restarted run builds one.
  ResumableUploader uploaderOver(
    UploadStateStore store, {
    int chunk = 4,
    Future<UploadSession> Function()? session,
  }) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    ),
    store: store,
    session: session,
    chunkBytes: chunk,
    newIdempotencyKey: () {
      final key = 'key-${keys.length + 1}';
      keys.add(key);
      return key;
    },
  );

  /// A pipeline over new uploaders, as a restarted run builds one.
  UploadPipeline pipeline({
    int chunk = 4,
    Future<UploadSession> Function()? session,
    BackupLinker? linkWith,
    StagedCopies? copiesOf,
  }) => UploadPipeline(
    ledger: ledger,
    deviceId: 'dev-1',
    copies: copiesOf ?? copies,
    linker: linkWith ?? linker,
    jitter: () => 0,
    uploaderFor: (store) => uploaderOver(store, chunk: chunk, session: session),
  );

  /// A row `uploading` with its copy and name accepted, as `stageBackup` and
  /// `StagedCopies.accept` leave it. Called again for a key it replaces the row, as a rescan of
  /// an edited item and a new staging pass do.
  Future<AssetKey> seed({
    int id = 1,
    List<int>? bytes,
    String name = 'IMG_1.jpg',
    DateTime? modified,
    DateTime? taken,
    Set<String> sharedAlbums = const {},
  }) async {
    final content = bytes ?? _data;
    final key = _key(id);
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: key.localId,
        resource: 'photo',
        modifiedAt: modified ?? DateTime.utc(2026, 3, 1),
        takenAt: taken,
        sharedAlbums: sharedAlbums,
      ),
    ]);
    if ((await ledger.asset(key))!.status == 'pending') {
      await ledger.markHashing(key);
    }
    final hash = (Blake3Hasher()..update(content)).finalizeHex();
    await ledger.recordHash(key, blake3: hash, size: content.length);
    await ledger.markUploading(key);
    final part = File('${staging.path}/${partCount++}.part')
      ..writeAsBytesSync(content);
    await copies.accept(
      StagedBackupItem(
        key: key,
        uploadName: name,
        staged: StagedResource.existing(
          part,
          blake3: hash,
          size: content.length,
        ),
      ),
    );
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
    copies = StagedCopies(staging, deviceId: 'dev-1');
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

  group('the date of the file', () {
    final taken = DateTime.utc(2025, 5, 18, 9);
    final shared = DateTime.utc(2025, 6, 2);

    Future<void> expectDate(
      DateTime expected, {
      required DateTime modified,
      DateTime? takenAt,
      Set<String> albums = const {},
    }) async {
      final k = await seed(
        modified: modified,
        taken: takenAt,
        sharedAlbums: albums,
      );
      await pipeline().upload(k);
      expect(linker.requests.single.modifiedAt, expected);
    }

    test(
      'of_a_shared_item_is_the_day_it_was_taken',
      () =>
          expectDate(taken, modified: shared, takenAt: taken, albums: {'trip'}),
    );

    test(
      'is_never_1970_where_the_day_is_known',
      () => expectDate(taken, modified: DateTime.utc(1970), takenAt: taken),
    );

    test(
      'of_an_own_item_is_its_last_change',
      () => expectDate(shared, modified: shared, takenAt: taken),
    );
  });

  test('a_turn_for_an_older_generation_is_stale_and_touches_nothing', () async {
    final k = await seed();
    final old = (await row(k)).generation!;
    // An edit is scanned and staged again under the same key.
    await seed(modified: DateTime.utc(2026, 3, 2), bytes: [9, 9, 9, 9]);

    final outcome = await pipeline().upload(k, ifGeneration: old);

    expect(outcome, isA<ItemStale>());
    expect(server.seen, isEmpty);
    expect(linker.requests, isEmpty);
    expect((await row(k)).status, 'uploading');
    expect(await copies.find(await row(k)), isNotNull);
  });

  test('a_turn_for_the_current_generation_goes_on', () async {
    final k = await seed();

    final outcome = await pipeline().upload(
      k,
      ifGeneration: (await row(k)).generation,
    );

    expect(outcome, isA<ItemBackedUp>());
  });

  test('present_hash_links_without_upload', () async {
    final k = await seed();
    server.present.add(_hash);

    final outcome = await pipeline().upload(k);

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
    expect(copies.fileFor(k, _hash).existsSync(), isFalse);
  });

  test(
    'a_new_item_is_checked_created_appended_linked_and_cleaned_up',
    () async {
      final k = await seed();

      final outcome = await pipeline().upload(k);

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
      expect(copies.fileFor(k, _hash).existsSync(), isFalse);
      expect(staging.listSync(), isEmpty);
    },
  );

  test('creation_retry_reuses_key_and_location', () async {
    final k = await seed();
    server.loseResponse = (r) => r.method == 'PATCH';

    final first = await pipeline().upload(k);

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
    final second = await pipeline().upload(k);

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

    final outcome = await pipeline().upload(k);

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

    final first = await pipeline().upload(k);

    expect(first, isA<ItemWaiting>());
    expect(server.stored(uploadId(1)), _data.sublist(0, 4));
    await ledger.close();
    ledger = await openLedger();
    server.intercept = null;
    server.seen.clear();

    final second = await pipeline().upload(k);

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

    final outcome = await pipeline().upload(k);

    expect(outcome, isA<ItemFailed>());
    final failed = (outcome as ItemFailed).row;
    expect(failed.status, 'pending');
    expect(failed.attempts, 1);
    expect(failed.lastProblem, 'digest-mismatch');
    expect(failed.idemKey, isNull);
    expect(keys, ['key-1', 'key-2'], reason: 'one retry, under a new upload');
    expect(linker.requests, isEmpty);
    expect(copies.fileFor(k, _hash).existsSync(), isFalse);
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

    final outcome = await pipeline().upload(k);

    expect(outcome, isA<ItemBackedUp>());
    expect(keys, ['key-1', 'key-2']);
    expect((await row(k)).attempts, 0);
  });

  group('what a proxy answers for a server that is away', () {
    final hash = 'a' * 64;
    const ours = 'urn:stube:problem:not-ready';

    http.StreamedResponse page(int status) => http.StreamedResponse(
      Stream.value(utf8.encode('<html><body>Bad gateway</body></html>')),
      status,
      headers: {'content-type': 'text/html'},
    );

    for (final (name, answer, away)
        in <(String, http.StreamedResponse Function(), bool)>[
          ('a 502 page', () => page(502), true),
          ('a 504 page', () => page(504), true),
          ('a 503 page', () => page(503), true),
          ('a 500 page', () => page(500), false),
          ('our own 503', () => _problem(503, ours), false),
        ]) {
      test('$name, on the batch check', () async {
        server.intercept = (_) => answer();

        final outcome = await pipeline().checkPresence([hash]);

        expect((outcome as PresenceUnknown).unreachable, away);
      });

      test('$name, on an upload', () async {
        final k = await seed();
        server.intercept = (_) => answer();

        final outcome = await pipeline().upload(k);

        expect((outcome as ItemWaiting).unreachable, away);
      });
    }
  });

  test('expired_upload_starts_new_one', () async {
    final k = await seed();
    server.loseResponse = (r) => r.method == 'PATCH';
    await pipeline().upload(k);
    final firstKey = (await row(k)).idemKey;
    server.loseResponse = null;
    server.forget(uploadId(1), status: 410);

    final outcome = await pipeline().upload(k);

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

    final first = await pipeline().upload(k);

    expect(first, isA<ItemWaiting>());
    expect((await row(k)).status, 'linking');
    expect(copies.fileFor(k, _hash).existsSync(), isTrue);
    server.seen.clear();

    final second = await pipeline().upload(k);

    expect(second, isA<ItemBackedUp>());
    expect(server.seen, isEmpty, reason: 'linking needs no bytes and no check');
    expect(linker.requests, hasLength(2));
    expect((await row(k)).status, 'done');
    expect(copies.fileFor(k, _hash).existsSync(), isFalse);
  });

  test('a_paused_link_keeps_everything_and_names_its_reason', () async {
    final k = await seed();
    linker.answers.add(const LinkPaused('folder-deleted'));

    final outcome = await pipeline().upload(k);

    expect((outcome as ItemPaused).reason, 'folder-deleted');
    expect((await row(k)).status, 'linking');
  });

  test(
    'a_full_store_at_the_link_pauses_with_its_scope_and_keeps_the_row',
    () async {
      final k = await seed();
      linker.answers.add(const LinkStorageFull(StorageScope.instance));

      final outcome = await pipeline().upload(k);

      expect(outcome, isA<ItemStorageFull>());
      expect((outcome as ItemStorageFull).scope, StorageScope.instance);
      expect(outcome.recheckAfter, const Duration(hours: 6));
      expect((await row(k)).status, 'linking');
      expect(copies.fileFor(k, _hash).existsSync(), isTrue);
    },
  );

  test('a_refusal_pauses_the_backup_and_keeps_the_item_and_its_copy', () async {
    final k = await seed();
    server.failCreation('key-1', 403, 'urn:stube:problem:forbidden');

    final outcome = await pipeline().upload(k);

    expect(outcome, isA<ItemAccessDenied>());
    expect((await row(k)).status, 'uploading');
    expect(copies.fileFor(k, _hash).existsSync(), isTrue);
    expect((await row(k)).idemKey, 'key-1', reason: 'the upload state is kept');
  });

  test(
    'a_signed_out_account_is_reported_as_such_and_keeps_everything',
    () async {
      final k = await seed();
      server.intercept = (r) =>
          _problem(401, 'urn:stube:problem:unauthenticated');

      final outcome = await pipeline(
        session: () async => UploadSession.signedOut,
      ).upload(k);

      expect(outcome, isA<ItemSignInRequired>());
      expect((await row(k)).status, 'uploading');
      expect(copies.fileFor(k, _hash).existsSync(), isTrue);
    },
  );

  test('retry_after_is_kept_as_the_servers_own_wait', () async {
    final k = await seed();
    server.intercept = (r) =>
        r.method == 'POST' && r.path != '/api/v1/blobs/check'
        ? _problem(503, 'about:blank', headers: {'retry-after': '7'})
        : null;

    final first = await pipeline().upload(k, attempt: 5);

    expect((first as ItemWaiting).wait, const Duration(seconds: 7));
    expect(first.askedByServer, isTrue);
    expect((await row(k)).attempts, 0, reason: 'a wait counts nothing');
  });

  test('a_server_error_waits_on_the_backoff_not_on_a_server_delay', () async {
    final k = await seed();
    server.intercept = (r) =>
        r.method == 'POST' && r.path != '/api/v1/blobs/check'
        ? _problem(500, 'about:blank')
        : null;

    final outcome = await pipeline().upload(k, attempt: 2);

    expect((outcome as ItemWaiting).askedByServer, isFalse);
    expect(
      outcome.wait,
      const Duration(seconds: 2),
      reason: '4 s ceiling, half fixed, no jitter',
    );
  });

  test('a_full_store_pauses_with_its_scope_and_the_six_hour_recheck', () async {
    final k = await seed();
    server.intercept = (r) =>
        r.method == 'POST' && r.path != '/api/v1/blobs/check'
        ? _json(507, {
            'type': 'urn:stube:problem:insufficient-storage',
            'title': 't',
            'status': 507,
            'scope': 'household',
          }, type: 'application/problem+json')
        : null;

    final outcome = await pipeline().upload(k);

    expect(outcome, isA<ItemStorageFull>());
    expect((outcome as ItemStorageFull).scope, StorageScope.household);
    expect(outcome.recheckAfter, const Duration(hours: 6));
    expect((await row(k)).status, 'uploading');
    expect(copies.fileFor(k, _hash).existsSync(), isTrue);
  });

  test('a_413_skips_the_item_and_removes_its_copy', () async {
    final k = await seed();
    server.failCreation('key-1', 413, 'urn:stube:problem:payload-too-large');

    final outcome = await pipeline().upload(k);

    expect(outcome, isA<ItemSkipped>());
    final skipped = await row(k);
    expect(skipped.status, 'skipped');
    expect(skipped.lastProblem, 'payload-too-large');
    expect(copies.fileFor(k, _hash).existsSync(), isFalse);
  });

  test('a_lost_copy_releases_the_row_and_sends_nothing', () async {
    final k = await seed();
    copies.fileFor(k, _hash).deleteSync();

    final outcome = await pipeline().upload(k);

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

    expect((await pipeline().upload(k) as ItemNotReady).reason, 'pending');
    expect(
      (await pipeline().upload(_key(404)) as ItemNotReady).reason,
      'unknown',
    );
    expect(server.seen, isEmpty);
  });

  test('a_key_of_another_device_is_refused_before_the_ledger_the_disk_or_the_network', () async {
    final k = await seed();
    await ledger.close();
    staging.deleteSync(recursive: true);

    final outcome = await pipeline().upload(_key(1, device: 'dev-2'));

    expect((outcome as ItemNotReady).reason, 'wrong-device');
    expect(server.seen, isEmpty);
    expect(linker.requests, isEmpty);
    staging.createSync();
    ledger = await openLedger();
    expect(
      (await row(k)).status,
      'uploading',
      reason: 'the row was not touched',
    );
  });

  test('copies_of_another_device_cannot_back_a_pipeline', () {
    expect(
      () => pipeline(copiesOf: StagedCopies(staging, deviceId: 'dev-2')),
      throwsArgumentError,
    );
  });

  test(
    'the_upload_name_survives_a_restart_with_the_copy_until_the_link_is_made',
    () async {
      final k = await seed(name: 'IMG_1 (edited 2026-03-02).jpg');
      linker.answers.add(const LinkLater());
      await pipeline().upload(k);
      expect(linker.requests.single.name, 'IMG_1 (edited 2026-03-02).jpg');

      // The run is killed with the row `linking`; everything is built again from disk.
      await ledger.close();
      ledger = await openLedger();
      copies = StagedCopies(staging, deviceId: 'dev-1');
      expect(
        await copies.find(await row(k)),
        isNotNull,
        reason: 'held until linked',
      );
      final again = await pipeline().upload(k);

      expect(again, isA<ItemBackedUp>());
      expect(linker.requests.last.name, 'IMG_1 (edited 2026-03-02).jpg');
      expect(
        copies.fileFor(k, _hash).existsSync(),
        isFalse,
        reason: 'removed once linked',
      );
      expect(
        File('${copies.fileFor(k, _hash).path}.name').existsSync(),
        isFalse,
      );
    },
  );

  test(
    'a_linking_row_whose_copy_is_gone_is_released_to_be_staged_again',
    () async {
      final k = await seed();
      linker.answers.add(const LinkLater());
      await pipeline().upload(k);
      copies.fileFor(k, _hash).deleteSync();

      final outcome = await pipeline().upload(k);

      expect(outcome, isA<ItemRestage>());
      expect((await row(k)).status, 'pending');
    },
  );

  test(
    'a_staging_directory_that_is_a_link_pauses_and_reads_nothing_through_it',
    () async {
      final k = await seed();
      final moved = Directory('${dir.path}/moved');
      staging.renameSync(moved.path);
      Link(staging.path).createSync(moved.path);

      final outcome = await pipeline().upload(k);

      expect(outcome, isA<ItemPaused>());
      expect((outcome as ItemPaused).reason, 'staging-unsafe');
      expect(server.seen, isEmpty);
      expect((await row(k)).status, 'uploading');
      Link(staging.path).deleteSync();
      moved.renameSync(staging.path);
    },
  );

  group('cancel', () {
    test('a_cancel_that_is_already_complete_does_nothing_not_even_for_a_linking_row', () async {
      final k = await seed();
      linker.answers.add(const LinkLater());
      await pipeline().upload(k); // leaves the row linking
      server.seen.clear();
      linker.requests.clear();

      final outcome = await pipeline().upload(k, cancel: Future<void>.value());

      expect(outcome, isA<ItemCancelled>());
      expect(server.seen, isEmpty);
      expect(linker.requests, isEmpty);
      expect((await row(k)).status, 'linking');
    });

    test('a_cancel_that_is_already_complete_stops_an_uploading_row_before_any_request', () async {
      final k = await seed();

      final outcome = await pipeline().upload(k, cancel: Future<void>.value());

      expect(outcome, isA<ItemCancelled>());
      expect(server.seen, isEmpty);
      expect((await row(k)).status, 'uploading');
      expect(copies.fileFor(k, _hash).existsSync(), isTrue);
    });

    test(
      'a_cancel_after_the_upload_and_before_the_link_makes_no_link',
      () async {
        final k = await seed();
        final gate = Completer<void>();
        server.intercept = (r) {
          if (r.method == 'PATCH' && r.headers['upload-complete'] == '?1') {
            // The answer is the server's real one; the person cancels as it arrives.
            gate.complete();
          }
          return null;
        };

        final outcome = await pipeline().upload(k, cancel: gate.future);

        expect(outcome, isA<ItemCancelled>());
        expect(linker.requests, isEmpty);
        expect((await row(k)).status, 'uploading', reason: 'not linking yet');
        expect(copies.fileFor(k, _hash).existsSync(), isTrue);
      },
    );

    test('a_cancel_during_a_digest_mismatch_does_not_send_a_retry', () async {
      final k = await seed();
      final gate = Completer<void>();
      server.intercept = (r) {
        if (r.method == 'PATCH' && r.headers['upload-complete'] == '?1') {
          gate.complete();
          return _wrongCompletion(r);
        }
        return null;
      };

      final outcome = await pipeline().upload(k, cancel: gate.future);

      expect(outcome, isA<ItemCancelled>());
      expect(keys, ['key-1'], reason: 'no second upload was created');
      expect(creations(), hasLength(1));
      expect((await row(k)).attempts, 0);
    });

    test(
      'a_link_that_was_made_is_recorded_even_if_the_cancel_came_meanwhile',
      () async {
        final k = await seed();
        final gate = Completer<void>();
        final slow = _SlowLinker(gate.complete);

        final outcome = await pipeline(linkWith: slow)
            .upload(k, cancel: gate.future);

        expect(outcome, isA<ItemBackedUp>());
        expect((await row(k)).status, 'done');
      },
    );
  });

  group('a row replaced while the turn ran', () {
    test(
      'an_edit_scanned_during_the_upload_leaves_the_replacement_alone',
      () async {
        final k = await seed();
        final replacement = Uint8List.fromList(
          List.generate(12, (i) => 100 + i),
        );
        var replaced = false;
        server.intercept = (r) async {
          if (r.method == 'PATCH' && !replaced) {
            replaced = true;
            await seed(
              bytes: replacement,
              name: 'IMG_1 (edited).jpg',
              modified: DateTime.utc(2026, 3, 5),
            );
          }
          return null;
        };

        final outcome = await pipeline().upload(k);

        expect(outcome, isA<ItemStale>());
        expect(linker.requests, isEmpty);
        final now = await row(k);
        final newHash = (Blake3Hasher()..update(replacement)).finalizeHex();
        expect(now.status, 'uploading');
        expect(now.blake3, newHash);
        expect(copies.fileFor(k, newHash).existsSync(), isTrue);
        expect((await copies.find(now))!.uploadName, 'IMG_1 (edited).jpg');
      },
    );

    test(
      'identical_bytes_with_a_new_modified_time_are_still_a_replacement',
      () async {
        final k = await seed();
        var replaced = false;
        server.intercept = (r) async {
          if (r.method == 'PATCH' && !replaced) {
            replaced = true;
            await seed(modified: DateTime.utc(2026, 3, 5));
          }
          return null;
        };

        final outcome = await pipeline().upload(k);

        expect(outcome, isA<ItemStale>());
        expect((await row(k)).status, 'uploading');
        expect(
          copies.fileFor(k, _hash).existsSync(),
          isTrue,
          reason: 'the replacement still has its copy',
        );
      },
    );

    test('a_replacement_during_the_link_is_never_marked_done_or_stripped_of_its_copy', () async {
      final k = await seed();
      final fresh = Uint8List.fromList(List.generate(12, (i) => 100 + i));
      final linker = _ReplacingLinker(() async {
        await seed(
          bytes: fresh,
          name: 'new.jpg',
          modified: DateTime.utc(2026, 3, 5),
        );
      });

      final outcome = await pipeline(linkWith: linker).upload(k);

      expect(outcome, isA<ItemStale>());
      final now = await row(k);
      expect(now.status, 'uploading');
      expect(now.fileId, isNull);
      expect(copies.fileFor(k, now.blake3!).existsSync(), isTrue);
    });

    test(
      'a_failure_that_arrives_after_a_replacement_counts_nothing_against_it',
      () async {
        final k = await seed();
        var replaced = false;
        server.intercept = (r) async {
          if (r.method == 'PATCH' && r.headers['upload-complete'] == '?1') {
            if (!replaced) {
              replaced = true;
              await seed(
                bytes: List.generate(12, (i) => 100 + i),
                modified: DateTime.utc(2026, 3, 5),
              );
            }
            return _wrongCompletion(r);
          }
          return null;
        };

        final outcome = await pipeline().upload(k);

        expect(outcome, isA<ItemStale>());
        final now = await row(k);
        expect(now.attempts, 0);
        expect(now.status, 'uploading');
      },
    );
  });

  group('the SDK state of a replaced row', () {
    Future<AssetRow> replaceSameBytes(AssetKey k) async {
      await seed(modified: DateTime.utc(2026, 3, 5));
      return row(k);
    }

    test('a_store_bound_to_a_replaced_scan_loads_nothing_refuses_saves_and_ignores_clears', () async {
      final k = await seed();
      final old = (await row(k)).generation!;
      final bound = LedgerUploadStateStore(ledger, 'dev-1', generation: old);
      final itemKey = ItemKeyCodec.encode(k.localId, k.resource);
      await bound.save(
        itemKey,
        UploadState(blake3: _hash, size: 10, idempotencyKey: 'old-key'),
      );
      expect((await bound.load(itemKey))?.idempotencyKey, 'old-key');

      // The same bytes are scanned again under a new modified time and a new upload starts.
      await replaceSameBytes(k);
      final fresh = LedgerUploadStateStore(
        ledger,
        'dev-1',
        generation: (await row(k)).generation,
      );
      await fresh.save(
        itemKey,
        UploadState(
          blake3: _hash,
          size: 10,
          idempotencyKey: 'new-key',
          uploadPath: '/api/v1/uploads/new',
        ),
      );

      expect(await bound.load(itemKey), isNull);
      await expectLater(
        bound.save(
          itemKey,
          UploadState(
            blake3: _hash,
            size: 10,
            idempotencyKey: 'old-key',
            uploadPath: '/api/v1/uploads/old',
          ),
        ),
        throwsA(isA<LedgerRowReplaced>()),
      );
      await bound.clear(itemKey);
      final now = await row(k);
      expect(now.idemKey, 'new-key');
      expect(now.uploadUrl, '/api/v1/uploads/new');
      expect((await fresh.load(itemKey))?.idempotencyKey, 'new-key');
    });

    test(
      'a_late_clear_by_a_replaced_turn_leaves_the_replacements_upload_alone',
      () async {
        final k = await seed();
        final gate = Completer<void>();
        final held = Completer<void>();
        var patches = 0;
        server.intercept = (r) async {
          if (r.method != 'PATCH') return null;
          patches++;
          if (patches == 1) {
            held.complete();
            await gate.future;
            // The server has dropped that upload by now: the held append is refused, and
            // the SDK clears the saved state before it starts another upload.
            server.forget(uploadId(1));
            return null;
          }
          return _problem(500, 'urn:stube:problem:internal');
        };
        final first = pipeline().upload(k);
        await held.future;

        // Another handle replaces the item (same bytes, new modified time) and starts a
        // new upload, which stops half way and keeps its state.
        await replaceSameBytes(k);
        final second = await pipeline().upload(k);
        expect(second, isA<ItemWaiting>());
        final saved = await row(k);
        expect(saved.idemKey, isNotNull);
        expect(saved.uploadUrl, isNotNull);

        gate.complete();
        final outcome = await first;

        expect(outcome, isA<ItemStale>());
        final now = await row(k);
        expect(
          now.idemKey,
          saved.idemKey,
          reason: 'not wiped by the late clear',
        );
        expect(now.uploadUrl, saved.uploadUrl);
        expect(now.status, 'uploading');
        expect(linker.requests, isEmpty);
      },
    );

    test('a_late_save_by_a_replaced_turn_does_not_overwrite_the_replacements_upload', () async {
      final k = await seed();
      final gate = Completer<void>();
      final held = Completer<void>();
      var creations = 0;
      server.intercept = (r) async {
        if (r.method == 'POST' && r.path != '/api/v1/blobs/check') {
          creations++;
          if (creations == 1) {
            held.complete();
            await gate.future;
          }
        }
        if (r.method == 'PATCH') {
          return _problem(500, 'urn:stube:problem:internal');
        }
        return null;
      };
      final first = pipeline().upload(k);
      await held.future;

      await replaceSameBytes(k);
      final second = await pipeline().upload(k);
      expect(second, isA<ItemWaiting>());
      final saved = await row(k);
      expect(
        saved.idemKey,
        'key-2',
        reason: 'the replacement made its own key',
      );
      expect(saved.uploadUrl, isNotNull);

      gate.complete();
      final outcome = await first;

      expect(outcome, isA<ItemStale>());
      final now = await row(k);
      expect(now.idemKey, saved.idemKey);
      expect(now.uploadUrl, saved.uploadUrl);
    });
  });

  group('cancel between a ledger step and the next', () {
    Future<void> reopenWith(_LedgerHook hook) async {
      await ledger.close();
      ledger = await BackupLedger.open(
        NativeDatabase(ledgerFile).interceptWith(hook),
        _scope,
      );
    }

    test(
      'a_cancel_that_arrives_while_the_copy_is_looked_up_sends_nothing',
      () async {
        final k = await seed();
        final gate = Completer<void>();
        await reopenWith(_LedgerHook(onAssetRead: gate.complete));

        final outcome = await pipeline().upload(k, cancel: gate.future);

        expect(outcome, isA<ItemCancelled>());
        expect(server.seen, isEmpty);
        expect((await row(k)).status, 'uploading');
      },
    );

    test(
      'a_cancel_that_arrives_as_the_row_goes_linking_makes_no_link',
      () async {
        final k = await seed();
        final gate = Completer<void>();
        await reopenWith(_LedgerHook(onLinking: gate.complete));

        final outcome = await pipeline().upload(k, cancel: gate.future);

        expect(outcome, isA<ItemCancelled>());
        expect(linker.requests, isEmpty);
        final now = await row(k);
        expect(
          now.status,
          'linking',
          reason: 'the next turn goes straight to the link',
        );
        expect(copies.fileFor(k, _hash).existsSync(), isTrue);

        final again = await pipeline().upload(k);
        expect(again, isA<ItemBackedUp>());
        expect(
          server.requests('PATCH'),
          hasLength(3),
          reason: 'no byte was sent again',
        );
      },
    );
  });

  group('a claim the server no longer holds at the link', () {
    test('the_row_goes_back_to_upload_with_its_copy_and_then_links', () async {
      final k = await seed();
      linker.answers.add(const LinkClaimLost());

      final lost = await pipeline().upload(k);

      expect(lost, isA<ItemWaiting>());
      final back = await row(k);
      expect(back.status, 'uploading');
      expect(back.attempts, 1);
      expect(back.lastProblem, 'claim-lost');
      expect(
        back.idemKey,
        isNull,
        reason: 'the finished upload is not resumed',
      );
      expect(back.uploadUrl, isNull);
      expect(copies.fileFor(k, _hash).existsSync(), isTrue);

      final again = await pipeline().upload(k);

      expect(again, isA<ItemBackedUp>());
      expect(creations(), hasLength(2), reason: 'the content was sent again');
      expect((await row(k)).status, 'done');
    });

    test('a_files_target_that_never_holds_the_claim_is_tried_three_times_and_gives_up', () async {
      final files = FakeFilesServer();
      final session = StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: files.client,
      );
      final target = FilesTarget(
        files: FilesBackupClient(session),
        sharing: SharingClient(session),
        ledger: ledger,
        deviceId: 'dev-1',
      );
      final k = await seed();

      final outcomes = <ItemOutcome>[
        await pipeline(linkWith: target).upload(k),
        await pipeline(linkWith: target).upload(k),
        await pipeline(linkWith: target).upload(k),
      ];

      expect(outcomes[0], isA<ItemWaiting>());
      expect(outcomes[1], isA<ItemWaiting>());
      expect((outcomes[2] as ItemFailed).problem, 'claim-lost');
      expect((await row(k)).status, 'failed');
      expect(copies.fileFor(k, _hash).existsSync(), isFalse);
      expect(
        files.requests('POST', '/api/files/v1/files'),
        hasLength(3),
        reason: 'one link request per attempt, no fourth try',
      );
      expect(
        creations(),
        hasLength(3),
        reason: 'the content was sent each time',
      );
    });

    test('a_claim_that_keeps_going_is_given_up_after_the_attempts', () async {
      final k = await seed();
      linker.answers.addAll([
        const LinkClaimLost(),
        const LinkClaimLost(),
        const LinkClaimLost(),
      ]);

      final outcomes = <ItemOutcome>[
        await pipeline().upload(k),
        await pipeline().upload(k),
        await pipeline().upload(k),
      ];

      expect(outcomes[0], isA<ItemWaiting>());
      expect(outcomes[1], isA<ItemWaiting>());
      expect(outcomes[2], isA<ItemFailed>());
      expect((outcomes[2] as ItemFailed).problem, 'claim-lost');
      final done = await row(k);
      expect(done.status, 'failed');
      expect(done.attempts, BackupLedger.maxAttempts);
      expect(copies.fileFor(k, _hash).existsSync(), isFalse);
      expect(linker.requests, hasLength(3), reason: 'no fourth try');
    });

    test(
      'a_copy_that_is_gone_is_staged_again_not_uploaded_from_nothing',
      () async {
        final k = await seed();
        linker.answers.add(const LinkClaimLost());
        await pipeline().upload(k);
        copies.fileFor(k, _hash).deleteSync();
        server.seen.clear();

        final outcome = await pipeline().upload(k);

        expect(outcome, isA<ItemRestage>());
        expect(server.seen, isEmpty);
        expect((await row(k)).status, 'pending');
      },
    );

    test(
      'a_replacement_during_the_link_keeps_its_row_when_the_claim_is_lost',
      () async {
        final k = await seed();
        final replacing = _ReplacingLinker(
          () => seed(modified: DateTime.utc(2026, 3, 5)),
          answer: const LinkClaimLost(),
        );

        final outcome = await pipeline(linkWith: replacing).upload(k);

        expect(outcome, isA<ItemStale>());
        final now = await row(k);
        expect(now.status, 'uploading');
        expect(now.attempts, 0);
        expect(now.lastProblem, isNull);
      },
    );

    test(
      'the_ledger_takes_only_a_linking_row_of_the_asked_generation_back',
      () async {
        final k = await seed();
        final generation = (await row(k)).generation!;

        await expectLater(
          ledger.returnToUpload(k, problem: 'claim-lost'),
          throwsA(isA<LedgerInvalidTransition>()),
        );
        await seed(modified: DateTime.utc(2026, 3, 5));
        await ledger.markLinking(k);
        await expectLater(
          ledger.returnToUpload(
            k,
            problem: 'claim-lost',
            ifGeneration: generation,
          ),
          throwsA(isA<LedgerRowReplaced>()),
        );

        expect((await row(k)).status, 'linking');
        expect((await row(k)).attempts, 0);
      },
    );

    test('the_ledger_drops_a_saved_upload_when_it_takes_a_row_back', () async {
      final k = await seed();
      await ledger.saveUploadState(
        k,
        blake3: _hash,
        size: 10,
        idemKey: 'old-key',
        uploadUrl: '/api/v1/uploads/old',
      );
      await ledger.markLinking(k);

      final status = await ledger.returnToUpload(k, problem: 'claim-lost');

      final back = await row(k);
      expect(status, 'uploading');
      expect(back.status, 'uploading');
      expect(back.blake3, _hash, reason: 'the content is still known');
      expect(back.idemKey, isNull);
      expect(back.uploadUrl, isNull);
      expect(back.uploadBlake3, isNull);
    });

    test(
      'a_copy_that_cannot_be_removed_does_not_change_the_given_up_outcome',
      () async {
        final k = await seed();
        linker.answers.addAll([const LinkClaimLost(), const LinkClaimLost()]);
        await pipeline().upload(k);
        await pipeline().upload(k);
        final locking = _ReplacingLinker(
          () => Process.run('chmod', ['500', staging.path]),
          answer: const LinkClaimLost(),
        );

        final outcome = await pipeline(linkWith: locking).upload(k);
        await Process.run('chmod', ['700', staging.path]);

        expect(outcome, isA<ItemFailed>());
        expect((await row(k)).status, 'failed');
      },
    );
  });

  group('a late answer from the linker for a replaced row', () {
    for (final answer in <LinkResult>[
      const LinkLater(wait: Duration(seconds: 30)),
      const LinkPaused('files-unavailable'),
    ]) {
      test('${answer.runtimeType}_is_stale_not_a_wait_or_a_pause', () async {
        final k = await seed();
        final linker = _ReplacingLinker(
          () => seed(modified: DateTime.utc(2026, 3, 5)),
          answer: answer,
        );

        final outcome = await pipeline(linkWith: linker).upload(k);

        expect(outcome, isA<ItemStale>());
        expect((await row(k)).status, 'uploading');
      });
    }
  });

  group('a copy that cannot be removed after the outcome is committed', () {
    Future<void> lockStaging() => Process.run('chmod', ['500', staging.path]);
    Future<void> unlockStaging() => Process.run('chmod', ['700', staging.path]);
    tearDown(unlockStaging);

    test('a_done_row_is_reported_backed_up', () async {
      final k = await seed();
      final locking = _SlowLinker(() => lockStaging());

      final outcome = await pipeline(linkWith: locking).upload(k);
      await unlockStaging();

      expect(outcome, isA<ItemBackedUp>());
      expect((await row(k)).status, 'done');
    });

    test('a_skipped_row_is_reported_skipped', () async {
      final k = await seed();
      server.intercept = (r) async {
        if (r.method == 'POST' && r.path != '/api/v1/blobs/check') {
          await lockStaging();
          return _problem(413, 'urn:stube:problem:payload-too-large');
        }
        return null;
      };

      final outcome = await pipeline().upload(k);
      await unlockStaging();

      expect(outcome, isA<ItemSkipped>());
      expect((await row(k)).status, 'skipped');
    });

    test('a_counted_failure_is_reported_failed', () async {
      final k = await seed();
      server.intercept = (r) async {
        if (r.method == 'PATCH' && r.headers['upload-complete'] == '?1') {
          await lockStaging();
          return _wrongCompletion(r);
        }
        return null;
      };

      final outcome = await pipeline().upload(k);
      await unlockStaging();

      expect(outcome, isA<ItemFailed>());
      final now = await row(k);
      expect(now.attempts, 1);
      expect(now.lastProblem, 'digest-mismatch');
    });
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
      final keys = <AssetKey>[];

      final pass = await stageBackup(
        source: source,
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: () async => 100 * _gib,
        onStaged: (item) async {
          keys.add(item.key);
          await copies.accept(item);
        },
      );
      expect((pass as StageFinished).counts.staged, 2);
      expect(await copies.livePaths(), hasLength(2));
      // A restart: the pipeline gets nothing but the keys the ledger lists.
      copies = StagedCopies(staging, deviceId: 'dev-1');
      final p = pipeline();
      for (final key in keys) {
        expect(await p.upload(key), isA<ItemBackedUp>());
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

final class _SlowLinker implements BackupLinker {
  _SlowLinker(this.onLink);
  final void Function() onLink;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    onLink();
    await Future<void>.delayed(Duration.zero);
    return Linked(fileId: 'stube:files:file:1', fileName: request.name);
  }
}

final class _ReplacingLinker implements BackupLinker {
  _ReplacingLinker(this.replace, {this.answer});
  final Future<void> Function() replace;
  final LinkResult? answer;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    await replace();
    return answer ??
        Linked(fileId: 'stube:files:file:1', fileName: request.name);
  }
}

/// Runs [onWrite] after a ledger statement that sets `linking`, and [onAssetRead] after the
/// first read of the assets table, so a test can cancel exactly between a ledger await and
/// the step after it.
final class _LedgerHook extends QueryInterceptor {
  _LedgerHook({this.onLinking, this.onAssetRead});
  final void Function()? onLinking;
  final void Function()? onAssetRead;
  var _read = false;

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    final n = await executor.runUpdate(statement, args);
    if (args.contains('linking')) onLinking?.call();
    return n;
  }

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    final rows = await executor.runSelect(statement, args);
    if (!_read && statement.contains('FROM "asset"')) {
      _read = true;
      onAssetRead?.call();
    }
    return rows;
  }
}

MediaStoreRow row0(int id, String name, int added, {bool video = false}) =>
    row(id, name, added: added, video: video);
