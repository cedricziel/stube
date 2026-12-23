// Scan, then copy each pending original into a temp file and hash it, on Android's real
// source stack (platform, content, staging, ledger) over a fake MediaStore: what the pass
// records, what it leaves for the upload step, and what it never does.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/library_scan.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/media_store_platform.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/staging_space.dart' show StagingSpaceFailure;
import 'package:stube_core/hashing.dart';

import 'support/fake_library_source.dart';
import 'support/fake_media_store.dart';
import 'support/fake_photo_library_platform.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _gib = 1 << 30;
const primary = MediaStoreVolume(name: 'external_primary', version: '1337');
const card = MediaStoreVolume(name: '0A1B-2C3D', version: '77');

String hashOf(List<int> bytes) => (Blake3Hasher()..update(bytes)).finalizeHex();

Uint8List bytes(int seed, int length) =>
    Uint8List.fromList([for (var i = 0; i < length; i++) (seed + i) % 256]);

String idOf(MediaStoreVolume v, int id) => AndroidMediaIdentity(
  volume: v.name,
  version: v.version,
  mediaId: '$id',
).canonical;

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late Directory staging;
  late FakeMediaStore store;
  late FakePhotoLibraryPlatform permission;
  late PhotoManagerLibrarySource source;
  late List<StagedBackupItem> handed;
  late Future<int> Function() free;
  Future<void>? cancel;

  AssetKey key(MediaStoreVolume v, int id, [String resource = 'photo']) =>
      AssetKey(deviceId: 'dev-1', localId: idOf(v, id), resource: resource);

  Future<StagePassOutcome> pass() => stageBackup(
    source: source,
    ledger: ledger,
    deviceId: 'dev-1',
    directory: staging,
    freeBytes: free,
    cancel: cancel,
    onStaged: (item) async => handed.add(item),
  );

  Future<AssetRow> row(AssetKey k) async => (await ledger.asset(k))!;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    staging = Directory.systemTemp.createTempSync('stage_pass');
    store =
        FakeMediaStore(
            [primary, card],
            {
              'external_primary': [
                row0(1, 'IMG_1.jpg', 300),
                row0(2, 'VID_2.mp4', 200, video: true),
              ],
              '0A1B-2C3D': [row0(1, 'IMG_3.jpg', 100)],
            },
          )
          ..content['external_primary/1'] = bytes(1, 30)
          ..content['external_primary/2'] = bytes(2, 50)
          ..content['0A1B-2C3D/1'] = bytes(3, 20);
    permission = FakePhotoLibraryPlatform(const []);
    source = PhotoManagerLibrarySource(
      MediaStorePlatform(store, permissionSource: permission),
      pageSize: 2,
      content: MediaStoreContent(store, chunkSize: 8),
    );
    handed = [];
    free = () async => 100 * _gib;
    cancel = null;
  });

  tearDown(() async {
    for (final item in handed) {
      await item.staged.discard();
    }
    await ledger.close();
    staging.deleteSync(recursive: true);
  });

  List<String> leftovers() => [
    for (final f in staging.listSync()) f.path.split('/').last,
  ];

  test(
    'scan_then_stage_hashes_every_original_and_persists_hash_and_size',
    () async {
      final outcome = await pass();

      expect(outcome, isA<StageFinished>());
      final done = (outcome as StageFinished).counts;
      expect(done.staged, 3);
      expect(handed.map((i) => i.uploadName), [
        'IMG_1.jpg',
        'VID_2.mp4',
        'IMG_3.jpg',
      ]);
      for (final entry in {
        key(primary, 1): bytes(1, 30),
        key(primary, 2, 'video'): bytes(2, 50),
        key(card, 1): bytes(3, 20),
      }.entries) {
        final r = await row(entry.key);
        expect(
          r.status,
          'uploading',
          reason: 'handed to the uploader; nothing was sent or linked',
        );
        expect(r.blake3, hashOf(entry.value));
        expect(r.size, entry.value.length);
        expect(r.fileId, isNull);
      }
      for (final item in handed) {
        expect(item.staged.file.existsSync(), isTrue);
      }
      expect(handed.map((i) => i.staged.file.readAsBytesSync()), [
        bytes(1, 30),
        bytes(2, 50),
        bytes(3, 20),
      ]);
    },
  );

  test('each_item_is_announced_once_its_row_is_uploading', () async {
    final told = <(AssetKey, String)>[];

    final outcome = await stageBackup(
      source: source,
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: free,
      onStaged: (item) async => handed.add(item),
      onUploading: (k) async => told.add((k, (await row(k)).status)),
    );

    expect(outcome, isA<StageFinished>());
    expect([for (final t in told) t.$1], [for (final i in handed) i.key]);
    expect([for (final t in told) t.$2], everyElement('uploading'));
    expect(told, hasLength(3));
  });

  test('a_second_pass_with_nothing_new_opens_nothing', () async {
    await pass();
    final opens = store.opens.length;
    handed.clear();

    final outcome = await pass();

    expect((outcome as StageFinished).counts.staged, 0);
    expect(store.opens, hasLength(opens));
    expect(handed, isEmpty);
  });

  test('an_empty_library_finishes_with_no_work', () async {
    store.rows.clear();

    final outcome = await pass();

    expect((outcome as StageFinished).counts.staged, 0);
    expect(handed, isEmpty);
    expect(store.opens, isEmpty);
  });

  test('a_done_unchanged_asset_is_not_opened', () async {
    await pass();
    for (final item in handed) {
      final k = item.key;
      await ledger.markLinking(k);
      await ledger.markDone(
        k,
        fileId: 'stube:files:file:1',
        fileName: item.uploadName,
      );
    }
    store.opens.clear();

    final outcome = await pass();

    expect((outcome as StageFinished).counts.staged, 0);
    expect(store.opens, isEmpty);
  });

  test(
    'an_edit_with_the_same_content_keeps_the_link_and_sends_nothing',
    () async {
      await pass();
      final k = key(primary, 1);
      await ledger.markLinking(k);
      await ledger.markDone(
        k,
        fileId: 'stube:files:file:1',
        fileName: 'IMG_1.jpg',
      );
      for (final item in handed) {
        await item.staged.discard();
      }
      handed.clear();
      // The store moves the item's modified time; its bytes stay.
      store.rows['external_primary']![0] = row0(
        1,
        'IMG_1.jpg',
        300,
        modified: 1772500000,
      );

      final outcome = await pass();

      expect((outcome as StageFinished).counts.alreadyBackedUp, 1);
      expect(handed.where((i) => i.key == k), isEmpty);
      expect((await row(k)).status, 'done');
      expect((await row(k)).fileId, 'stube:files:file:1');
      expect(
        leftovers(),
        isEmpty,
        reason: 'the copy of unchanged content is removed',
      );
    },
  );

  test(
    'an_edit_with_new_content_is_staged_under_the_dated_edited_name',
    () async {
      await pass();
      final k = key(primary, 1);
      await ledger.markLinking(k);
      await ledger.markDone(
        k,
        fileId: 'stube:files:file:1',
        fileName: 'IMG_1.jpg',
      );
      for (final item in handed) {
        await item.staged.discard();
      }
      handed.clear();
      store.rows['external_primary']![0] = row0(
        1,
        'IMG_1.jpg',
        300,
        modified: 1772500000,
      );
      store.content['external_primary/1'] = bytes(9, 31);

      await pass();

      final edited = handed.single;
      expect(edited.key, k);
      expect(
        edited.uploadName,
        matches(r'^IMG_1 \(edited \d{4}-\d{2}-\d{2}\)\.jpg$'),
      );
      expect((await row(k)).blake3, hashOf(bytes(9, 31)));
      expect(
        (await row(k)).fileId,
        'stube:files:file:1',
        reason: 'the original stays linked',
      );
    },
  );

  test('partial_access_stages_only_the_selected_items', () async {
    // Android 14's partial access: the store itself shows only what was selected.
    permission.state = PlatformPermission.limited;
    store.rows.remove('0A1B-2C3D');
    store.rows['external_primary'] = [row0(1, 'IMG_1.jpg', 300)];

    final outcome = await pass();

    expect((outcome as StageFinished).counts.staged, 1);
    expect(handed.single.key, key(primary, 1));
    expect(await ledger.asset(key(primary, 2, 'video')), isNull);
    expect(await ledger.asset(key(card, 1)), isNull);
    expect(store.opens, ['external_primary:1337:1:photo']);
  });

  test('narrowing_access_later_leaves_the_rows_already_made', () async {
    await pass();
    final before = await row(key(card, 1));
    permission.state = PlatformPermission.limited;
    store.rows.remove('0A1B-2C3D');

    final outcome = await pass();

    expect(outcome, isA<StageFinished>());
    expect(await row(key(card, 1)), before);
  });

  test('denied_access_reads_nothing_and_writes_nothing', () async {
    permission.state = PlatformPermission.denied;

    final outcome = await pass();

    expect(outcome, isA<StageNoAccess>());
    expect(store.calls, isEmpty);
    expect(await ledger.asset(key(primary, 1)), isNull);
  });

  test(
    'a_volume_that_changes_version_mid_pass_skips_its_items_and_goes_on',
    () async {
      final outcome = await stageBackup(
        source: source,
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: free,
        onStaged: (item) async {
          handed.add(item);
          // The card is re-mounted under a new version after the first item.
          store.volumeList = [
            primary,
            const MediaStoreVolume(name: '0A1B-2C3D', version: '78'),
          ];
        },
      );

      final counts = (outcome as StageFinished).counts;
      expect(counts.staged, 2);
      expect(counts.skippedStale, 1);
      final stale = await row(key(card, 1));
      expect(stale.status, isNot('done'));
      expect(stale.blake3, isNull);
    },
  );

  test(
    'an_image_without_the_location_grant_waits_and_videos_continue',
    () async {
      store.originalUnavailable = true;

      final outcome = await pass();

      final counts = (outcome as StageFinished).counts;
      expect(counts.staged, 1);
      expect(counts.waitingForOriginal, 2);
      expect(handed.single.key, key(primary, 2, 'video'));
      expect((await row(key(primary, 1))).blake3, isNull);
      expect(
        (await row(key(primary, 1))).attempts,
        0,
        reason: 'a wait is not a failure',
      );
      expect((await row(key(primary, 1))).lastProblem, 'location-access');
    },
  );

  test('low_free_space_stops_the_pass_and_the_next_one_resumes', () async {
    free = () async => _gib - 1;

    final first = await pass();

    expect(first, isA<StageStopped>());
    expect((first as StageStopped).reason, StageStopReason.waitingForSpace);
    expect(handed, isEmpty);
    expect(leftovers(), isEmpty);
    expect((await row(key(primary, 1))).blake3, isNull);
    expect((await row(key(primary, 1))).attempts, 0);

    free = () async => 100 * _gib;
    final second = await pass();

    expect((second as StageFinished).counts.staged, 3);
  });

  test(
    'free_space_that_cannot_be_read_stops_the_pass_without_failing_an_item',
    () async {
      free = () async => throw const StagingSpaceFailure();

      final first = await pass();

      expect((first as StageStopped).reason, StageStopReason.waitingForSpace);
      expect(handed, isEmpty);
      expect(leftovers(), isEmpty);
      expect((await row(key(primary, 1))).attempts, 0, reason: 'not a failure');
      expect((await row(key(primary, 1))).blake3, isNull);

      free = () async => 100 * _gib;
      expect((await pass() as StageFinished).counts.staged, 3);
    },
  );

  test(
    'cancelling_stops_after_the_current_item_leaves_no_copy_and_resumes',
    () async {
      final gate = Completer<void>();
      cancel = gate.future;
      final outcome = await stageBackup(
        source: source,
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: free,
        cancel: cancel,
        onStaged: (item) async {
          handed.add(item);
          if (handed.length == 1) gate.complete();
        },
      );

      expect(outcome, isA<StageStopped>());
      expect((outcome as StageStopped).reason, StageStopReason.cancelled);
      expect(handed, hasLength(1));
      expect(leftovers(), hasLength(1), reason: 'only the handed-over copy');

      cancel = null;
      final resumed = await pass();

      expect((resumed as StageFinished).counts.staged, 2);
    },
  );

  test(
    'a_read_failure_is_counted_against_the_item_and_the_pass_goes_on',
    () async {
      store.failReadsOf.add(2);

      final outcome = await pass();

      final counts = (outcome as StageFinished).counts;
      expect(counts.staged, 2);
      expect(counts.failed, 1);
      final failed = await row(key(primary, 2, 'video'));
      expect(failed.status, 'pending');
      expect(failed.attempts, 1);
      expect(failed.lastProblem, matches(r'^[a-z0-9._:-]+$'));
      expect(leftovers(), hasLength(2));
    },
  );

  test('a_source_that_cannot_open_stops_the_pass', () async {
    source = PhotoManagerLibrarySource(
      MediaStorePlatform(store, permissionSource: permission),
      pageSize: 2,
    );

    final outcome = await pass();

    expect((outcome as StageStopped).reason, StageStopReason.cannotOpen);
    expect(handed, isEmpty);
  });

  test('a_failing_handover_discards_the_copy_and_rethrows', () async {
    await expectLater(
      stageBackup(
        source: source,
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: free,
        onStaged: (_) async => throw StateError('upload step'),
      ),
      throwsA(isA<StateError>()),
    );

    expect(leftovers(), isEmpty);
  });

  group('handover and recovery', () {
    test(
      'a_throwing_handover_releases_the_row_and_the_retry_hands_it_over',
      () async {
        var calls = 0;
        await expectLater(
          stageBackup(
            source: source,
            ledger: ledger,
            deviceId: 'dev-1',
            directory: staging,
            freeBytes: free,
            onStaged: (item) async {
              calls++;
              throw StateError('upload step');
            },
          ),
          throwsA(isA<StateError>()),
        );

        expect(calls, 1);
        expect(leftovers(), isEmpty);
        final released = await row(key(primary, 1));
        expect(released.status, 'pending');
        expect(released.blake3, isNull);
        expect(released.size, isNull);
        expect(
          released.attempts,
          0,
          reason: 'a failed handover is not a read failure',
        );

        final retry = await pass();

        expect((retry as StageFinished).counts.staged, 3);
        expect(handed.map((i) => i.key), contains(key(primary, 1)));
        expect((await row(key(primary, 1))).status, 'uploading');
      },
    );

    test('a_row_left_hashed_by_a_dead_run_is_staged_again_after_a_reopen', () async {
      final dir = Directory.systemTemp.createTempSync('stage_reopen');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/ledger.sqlite');
      Future<BackupLedger> openLedger() async {
        final l = await BackupLedger.open(NativeDatabase(file), _scope);
        return l;
      }

      await ledger.close();
      ledger = await openLedger();
      await ledger.registerDevice(
        id: 'dev-1',
        owner: _scope,
        household: 'h1',
        name: 'Pixel',
        createdAt: DateTime.utc(2026, 3, 1),
      );
      await scanLibrary(source, ledger, 'dev-1');
      final k = key(primary, 1);
      await ledger.markHashing(k);
      await ledger.recordHash(k, blake3: hashOf(bytes(1, 30)), size: 30);
      // The run dies here: the copy was never handed over and nobody holds it.
      await ledger.close();
      ledger = await openLedger();
      expect((await row(k)).status, 'hashing');
      expect((await row(k)).blake3, isNotNull);

      final outcome = await pass();

      expect((outcome as StageFinished).counts.staged, 3);
      expect(handed.where((i) => i.key == k), hasLength(1));
      expect((await row(k)).status, 'uploading');
      expect((await row(k)).blake3, hashOf(bytes(1, 30)));
    });

    test('work_the_uploader_accepted_is_a_no_op_after_a_reopen', () async {
      final dir = Directory.systemTemp.createTempSync('stage_accepted');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/ledger.sqlite');
      await ledger.close();
      ledger = await BackupLedger.open(NativeDatabase(file), _scope);
      await ledger.registerDevice(
        id: 'dev-1',
        owner: _scope,
        household: 'h1',
        name: 'Pixel',
        createdAt: DateTime.utc(2026, 3, 1),
      );
      await pass();
      expect(handed, hasLength(3));
      await ledger.close();
      ledger = await BackupLedger.open(NativeDatabase(file), _scope);
      handed.clear();
      store.opens.clear();

      final outcome = await pass();

      expect((outcome as StageFinished).counts.staged, 0);
      expect(handed, isEmpty);
      expect(store.opens, isEmpty);
      expect((await row(key(primary, 1))).status, 'uploading');
    });

    test('a_ledger_that_refuses_the_last_step_does_not_take_the_copy_from_the_receiver', () async {
      final k = key(primary, 1);
      await expectLater(
        stageBackup(
          source: source,
          ledger: ledger,
          deviceId: 'dev-1',
          directory: staging,
          freeBytes: free,
          onStaged: (item) async {
            handed.add(item);
            // A receiver that moved the row on itself makes the pass's own step invalid.
            await ledger.markUploading(item.key);
          },
        ),
        throwsA(isA<LedgerInvalidTransition>()),
      );

      expect(handed.single.key, k);
      expect(handed.single.staged.file.existsSync(), isTrue);
    });
  });

  group('cancellation', () {
    test('a_cancel_that_is_already_complete_reads_nothing', () async {
      cancel = Future<void>.value();

      final outcome = await pass();

      expect((outcome as StageStopped).reason, StageStopReason.cancelled);
      expect(store.calls, isEmpty);
      expect(handed, isEmpty);
      expect(await ledger.asset(key(primary, 1)), isNull);
    });

    test(
      'cancelling_during_the_scan_stops_the_enumeration_and_opens_nothing',
      () async {
        final gate = Completer<void>();
        final many =
            FakeLibrarySource([
                for (var i = 0; i < 50; i++)
                  LibraryAsset(
                    localId: idOf(primary, 100 + i),
                    kind: LibraryKind.photo,
                    originalName: 'IMG_$i.jpg',
                    modifiedAt: DateTime.utc(2026, 3, 1),
                  ),
              ])
              ..onYield = (n) {
                if (n == 3) gate.complete();
              };

        final outcome = await stageBackup(
          source: many,
          ledger: ledger,
          deviceId: 'dev-1',
          directory: staging,
          freeBytes: free,
          cancel: gate.future,
          onStaged: (item) async => handed.add(item),
        );

        expect((outcome as StageStopped).reason, StageStopReason.cancelled);
        expect(
          many.yielded,
          lessThan(5),
          reason: 'the other assets were not enumerated',
        );
        expect(many.opens, 0);
        expect(handed, isEmpty);
      },
    );

    test('one_listener_serves_a_whole_pass', () async {
      final gate = Completer<void>();
      final watched = _CountingFuture(gate.future);
      cancel = watched;

      final outcome = await pass();

      expect((outcome as StageFinished).counts.staged, 3);
      expect(watched.listeners, 1);
    });
  });

  test('nothing_is_uploaded_linked_or_marked_done', () async {
    await pass();

    for (final k in [key(primary, 1), key(primary, 2, 'video'), key(card, 1)]) {
      final r = await row(k);
      expect(r.status, 'uploading');
      expect(r.fileId, isNull);
      expect(r.uploadUrl, isNull);
    }
  });
}

MediaStoreRow row0(
  int id,
  String name,
  int added, {
  bool video = false,
  int modified = 1772409600,
}) => row(id, name, added: added, video: video, modified: modified);

/// A future that counts how many times something is chained to it.
final class _CountingFuture implements Future<void> {
  _CountingFuture(this._inner);

  final Future<void> _inner;
  int listeners = 0;

  @override
  Future<R> then<R>(
    FutureOr<R> Function(void value) onValue, {
    Function? onError,
  }) {
    listeners++;
    return _inner.then(onValue, onError: onError);
  }

  @override
  Future<void> catchError(
    Function onError, {
    bool Function(Object error)? test,
  }) {
    listeners++;
    return _inner.catchError(onError, test: test);
  }

  @override
  Future<void> whenComplete(FutureOr<void> Function() action) {
    listeners++;
    return _inner.whenComplete(action);
  }

  @override
  Stream<void> asStream() => _inner.asStream();

  @override
  Future<void> timeout(
    Duration timeLimit, {
    FutureOr<void> Function()? onTimeout,
  }) => _inner.timeout(timeLimit, onTimeout: onTimeout);
}
