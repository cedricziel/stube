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
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/backup_stage.dart';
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
import 'package:stube_core/upload.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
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

  /// A pipeline over a new uploader, as a restarted run builds one.
  UploadPipeline pipeline({
    int chunk = 4,
    Future<UploadSession> Function()? session,
  }) => UploadPipeline(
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
      session: session,
      chunkBytes: chunk,
      newIdempotencyKey: () {
        final key = 'key-${keys.length + 1}';
        keys.add(key);
        return key;
      },
    ),
  );

  /// A row `uploading` with its copy and name accepted, as `stageBackup` and
  /// `StagedCopies.accept` leave it. Called again for a key it replaces the row, as a rescan of
  /// an edited item and a new staging pass do.
  Future<AssetKey> seed({
    int id = 1,
    List<int>? bytes,
    String name = 'IMG_1.jpg',
    DateTime? modified,
  }) async {
    final content = bytes ?? _data;
    final key = _key(id);
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: key.localId,
        resource: 'photo',
        modifiedAt: modified ?? DateTime.utc(2026, 3, 1),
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
      () => UploadPipeline(
        ledger: ledger,
        deviceId: 'dev-1',
        copies: StagedCopies(staging, deviceId: 'dev-2'),
        linker: linker,
        uploader: pipeline().uploader,
      ),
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

        final outcome = await UploadPipeline(
          ledger: ledger,
          deviceId: 'dev-1',
          copies: copies,
          linker: slow,
          uploader: pipeline().uploader,
        ).upload(k, cancel: gate.future);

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

      final outcome = await UploadPipeline(
        ledger: ledger,
        deviceId: 'dev-1',
        copies: copies,
        linker: linker,
        uploader: pipeline().uploader,
      ).upload(k);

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
  _ReplacingLinker(this.replace);
  final Future<void> Function() replace;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    await replace();
    return Linked(fileId: 'stube:files:file:1', fileName: request.name);
  }
}

MediaStoreRow row0(int id, String name, int added, {bool video = false}) =>
    row(id, name, added: added, video: video);
