// A whole scheduled run whose uploads go to the system's background session: the real ledger,
// scan-and-stage pass, staged copies, pipeline and uploader against the SDK's fake server, with
// the handoff of a scheduled run and a fake of the system's sessions. What it must prove is what a
// person sees: a batch handed over is "not backed up yet", never waiting for a busy server, and
// never sent twice.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/native_chunk_handoff.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/quiesced_uploader.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/upload.dart';

import '../../../../packages/stube_core/test/support/abort_aware_client.dart';
import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'support/fake_native_uploads.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));
final _t0 = DateTime.utc(2026, 3, 1);

Uint8List _bytes(int n) => Uint8List.fromList([
  n >> 8 & 255,
  n & 255,
  for (var i = 2; i < 10; i++) (n * 7 + i) % 251,
]);

final class _Library implements LibrarySource {
  var assetList = <LibraryAsset>[];
  final opened = <String>[];

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  @override
  Stream<LibraryAsset> assets() async* {
    for (final a in assetList) {
      yield a;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened.add('$localId/$resource');
    return Stream.value(_bytes(int.parse(localId.substring(1))));
  }
}

final class _Linker implements BackupLinker {
  final requests = <LinkRequest>[];

  @override
  Future<LinkResult> link(LinkRequest request) async {
    requests.add(request);
    return Linked(
      fileId: 'stube:files:file:${requests.length}',
      fileName: request.name,
    );
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory staging;
  late Directory chunks;
  late BackupLedger ledger;
  late StagedCopies copies;
  late FakeUploadServer server;
  late FakeNativeUploads native;
  late _Library library;
  late _Linker linker;
  late List<Duration> sleeps;
  late List<RunProgress> reports;

  LibraryAsset photo(int n) => LibraryAsset(
    localId: 'p$n',
    kind: LibraryKind.photo,
    originalName: 'IMG_$n.jpg',
    modifiedAt: _t0.add(Duration(days: n)),
    takenAt: _t0.add(Duration(days: n)),
  );

  AssetKey key(int n) =>
      AssetKey(deviceId: 'dev-1', localId: 'p$n', resource: 'photo');

  var keys = 0;

  Future<RunEnded> explicitRun({
    Future<void> Function(Duration)? onSleep,
    Future<void>? cancel,
  }) async {
    var now = DateTime.utc(2026, 4, 1);
    final run = ForegroundRun(
      ledger: ledger,
      deviceId: 'dev-1',
      source: library,
      copies: copies,
      pipeline: UploadPipeline(
        ledger: ledger,
        deviceId: 'dev-1',
        copies: copies,
        linker: linker,
        jitter: () => 0,
        uploaderFor: (store) => QuiescedResumableUploader(
          ResumableUploader(
            client: StubeClient(
              baseUrl: Uri.parse('https://home.example.org'),
              bearerToken: () => 'tok',
              httpClient: AbortAwareClient(server.client),
            ),
            store: store,
            chunkBytes: 4,
            newIdempotencyKey: () => 'key-${++keys}',
          ),
          native,
          'https://home.example|ada',
        ),
      ),
      verifyFolder: () async => const DeviceFolderDone(),
      policy: const BackupPolicy(),
      conditions: () async => _wifi,
      lockFile: File('${dir.path}/backup.lock'),
      freeBytes: () async => 100 << 30,
      observer: reports.add,
      clock: () => now,
      sleep: (d) async {
        sleeps.add(d);
        now = now.add(d);
        await onSleep?.call(d);
      },
    );
    return (await run.run(origin: RunOrigin.explicit, cancel: cancel))
        as RunEnded;
  }

  Future<RunEnded> scheduledRun({Future<void>? cancel}) async {
    final handoff = NativeChunkHandoff(
      uploads: native,
      accountKey: 'https://home.example|ada',
      server: Uri.parse('https://home.example.org'),
      accessToken: () async => 'tok',
      policy: () async => const BackupPolicy(),
    );
    final run = ForegroundRun(
      ledger: ledger,
      deviceId: 'dev-1',
      source: library,
      copies: copies,
      pipeline: UploadPipeline(
        ledger: ledger,
        deviceId: 'dev-1',
        copies: copies,
        linker: linker,
        jitter: () => 0,
        uploaderFor: (store) => NativeHandoffUploader(
          ResumableUploader(
            client: StubeClient(
              baseUrl: Uri.parse('https://home.example.org'),
              bearerToken: () => 'tok',
              httpClient: AbortAwareClient(server.client),
            ),
            store: store,
            chunkBytes: 4,
            newIdempotencyKey: () => 'key-${++keys}',
            handoff: handoff.call,
          ),
          handoff,
        ),
      ),
      verifyFolder: () async => const DeviceFolderDone(),
      policy: const BackupPolicy(),
      conditions: () async => _wifi,
      lockFile: File('${dir.path}/backup.lock'),
      freeBytes: () async => 100 << 30,
      observer: reports.add,
      clock: () => DateTime.utc(2026, 4, 1),
      sleep: (d) async => sleeps.add(d),
    );
    return (await run.run(origin: RunOrigin.scheduled, cancel: cancel))
        as RunEnded;
  }

  Future<String> status(int n) async => (await ledger.asset(key(n)))!.status;

  Future<List<String>> statuses(int count) async => [
    for (var n = 1; n <= count; n++) await status(n),
  ];

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('native-run');
    staging = Directory('${dir.path}/staging')..createSync();
    chunks = Directory('${dir.path}/chunks')..createSync();
    ledger = await BackupLedger.open(
      NativeDatabase(File('${dir.path}/ledger.sqlite')),
      _scope,
    );
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: _t0,
    );
    copies = StagedCopies(staging, deviceId: 'dev-1');
    server = FakeUploadServer();
    native = FakeNativeUploads(chunks)..serverFor = server.client;
    library = _Library();
    linker = _Linker();
    sleeps = [];
    reports = [];
    keys = 0;
  });
  tearDown(() async {
    await ledger.close();
    dir.deleteSync(recursive: true);
  });

  void forty() => library.assetList = [for (var n = 40; n >= 1; n--) photo(n)];

  test('a_batch_of_forty_is_handed_over_and_the_run_ends_without_waiting_or_a_busy_server', () async {
    forty();

    final ended = await scheduledRun();

    expect(ended.stopReason, isNull);
    expect(sleeps, isEmpty, reason: 'no item sat out a wait');
    expect((ended.uploaded, ended.failed, ended.skipped), (0, 0, 0));
    expect(ended.retryNotBefore, isNull);
    expect(native.chunks, hasLength(40));
    expect(native.running, 40);
    expect(await statuses(40), everyElement('uploading'));
    expect(
      linker.requests,
      isEmpty,
      reason: 'nothing is linked before the server has it',
    );
    expect(
      reports.map((r) => r.itemsDone).reduce((a, b) => a > b ? a : b),
      0,
      reason: 'a chunk with the system is not a file that is backed up',
    );
    expect(
      reports.map((r) => r.itemsWaiting).reduce((a, b) => a > b ? a : b),
      0,
      reason: 'and not an item that waits for a busy server',
    );
    expect(reports.last.stopReason, isNull);
    expect(await ledger.asset(key(1)).then((r) => r!.retryNotBefore), isNull);
    expect(server.uploadCount, 40);
  });

  test(
    'a_second_run_while_the_forty_are_out_sends_and_stages_nothing_again',
    () async {
      forty();
      await scheduledRun();
      final opened = library.opened.length;
      final staged = staging.listSync().length;
      final reportsBefore = reports.length;

      final ended = await scheduledRun();

      expect(ended.stopReason, isNull);
      expect(sleeps, isEmpty);
      expect(
        native.submitted,
        hasLength(40),
        reason: 'nothing is submitted twice',
      );
      expect(native.resubmits, 0);
      expect(native.acknowledged, 0);
      expect(server.uploadCount, 40, reason: 'no upload is made twice');
      expect(
        library.opened,
        hasLength(opened),
        reason: 'nothing is read again',
      );
      expect(staging.listSync(), hasLength(staged), reason: 'nor staged again');
      expect(await statuses(40), everyElement('uploading'));
      expect(
        reports
            .skip(reportsBefore)
            .map((r) => r.itemsWaiting)
            .fold(0, (a, b) => a > b ? a : b),
        0,
      );
    },
  );

  test(
    'items_that_stay_uploading_without_a_journal_are_picked_up_again',
    () async {
      forty();
      await scheduledRun();
      native.wipe();
      final opened = library.opened.length;

      final ended = await scheduledRun();

      expect(ended.stopReason, isNull);
      expect(
        native.chunks,
        hasLength(40),
        reason: 'every item got a chunk again',
      );
      expect(native.submitted, hasLength(80));
      expect(
        library.opened,
        hasLength(opened),
        reason: 'from the copies already staged',
      );
      expect(sleeps, isEmpty);
    },
  );

  test('an_item_is_backed_up_only_after_the_server_has_every_byte_and_the_link_is_made', () async {
    library.assetList = [photo(1), photo(2), photo(3)];
    // 10 bytes in chunks of 4: three chunks per item, one per run.
    for (var round = 1; round <= 3; round++) {
      final ended = await scheduledRun();
      expect(ended.uploaded, 0, reason: 'round $round');
      expect(
        await statuses(3),
        everyElement('uploading'),
        reason: 'round $round',
      );
      expect(linker.requests, isEmpty, reason: 'round $round');
      for (final chunk in native.chunks) {
        await native.finish(chunk, const NativeAccepted(null));
      }
    }
    expect(
      [
        for (final id in List.generate(3, (i) => i))
          server.stored(uploadId(id + 1)).length,
      ],
      [10, 10, 10],
      reason: 'the system sent every byte',
    );
    expect(linker.requests, isEmpty, reason: 'sent is not backed up');

    final ended = await scheduledRun();

    expect(ended.uploaded, 3);
    expect(linker.requests, hasLength(3));
    expect(await statuses(3), everyElement('done'));
    expect(
      native.submitted,
      hasLength(9),
      reason: 'three chunks of three items, each once',
    );
    expect(native.chunks, isEmpty, reason: 'every chunk was acknowledged');
    expect(sleeps, isEmpty);
  });

  test('a_chunk_the_system_took_after_the_run_was_cancelled_is_found_and_not_sent_again', () async {
    library.assetList = [photo(1)];
    final cancel = Completer<void>();
    final gate = Completer<void>();
    native.beforeSubmit = () async {
      if (!cancel.isCompleted) cancel.complete();
      await gate.future;
    };

    final first = await scheduledRun(cancel: cancel.future);

    expect(first.stopReason, 'cancelled');
    expect(
      native.submitted,
      isEmpty,
      reason: 'the hand-over is still under way',
    );

    gate.complete();
    for (var i = 0; i < 20; i++) {
      await Future<void>.delayed(Duration.zero);
    }
    expect(
      native.submitted,
      hasLength(1),
      reason: 'the system took it after all',
    );
    native.beforeSubmit = null;

    final second = await scheduledRun();

    expect(second.stopReason, isNull);
    expect(
      native.submitted,
      hasLength(1),
      reason: 'the bytes are not cut and sent again',
    );
    expect(native.resubmits, 0);
    expect(native.chunks, hasLength(1));
  });

  test('a_library_of_200_with_room_for_40_stages_and_creates_only_a_few_more_and_ends_without_sleeping', () async {
    library.assetList = [for (var n = 200; n >= 1; n--) photo(n)];

    final first = await scheduledRun();

    expect(first.stopReason, 'system-full');
    expect(sleeps, isEmpty);
    expect(native.chunks, hasLength(40));
    // What is beyond the room: items in flight when the system said it was full, never the library.
    expect(library.opened.length, lessThanOrEqualTo(40 + 8));
    expect(server.uploadCount, lessThanOrEqualTo(40 + 4));
    final copiesHeld = [
      for (final row in await ledger.uploadQueue('dev-1'))
        if (await copies.find(row) != null) row,
    ];
    expect(copiesHeld.length, lessThanOrEqualTo(40 + 8));
    expect(
      chunks.listSync().length,
      40,
      reason: 'no chunk file beyond the 40 is left',
    );
    final rows = await ledger.uploadQueue('dev-1');
    expect(rows.length, lessThanOrEqualTo(40 + 8));

    native.wipe();
    final second = await scheduledRun();

    expect(second.stopReason, 'system-full');
    expect(sleeps, isEmpty);
    expect(native.chunks, hasLength(40), reason: 'the next run goes on');
    expect(library.opened.length, lessThanOrEqualTo(2 * (40 + 8)));
  });

  test('a_phone_without_room_for_the_chunks_ends_the_run_as_waiting_for_space_and_leaves_the_items', () async {
    forty();
    native.directoryOverride = '${dir.path}/missing/folder';

    final ended = await scheduledRun();

    expect(ended.stopReason, 'waiting-for-space');
    expect(ended.failed, 0);
    expect(sleeps, isEmpty);
    final rows = await ledger.uploadQueue('dev-1');
    expect(rows.map((r) => r.status).toSet(), {'uploading'});
    expect(await ledger.asset(key(1)).then((r) => r!.attempts), 0);
  });

  test('an_error_of_the_channel_ends_the_run_without_a_wait_and_without_blaming_a_photo', () async {
    forty();
    native.failing['list'] = StateError('channel');

    final ended = await scheduledRun();

    expect(ended.stopReason, 'error');
    expect(ended.failed, 0);
    expect(sleeps, isEmpty);
    expect(chunks.listSync(), isEmpty);
  });

  test(
    'a_chunk_that_never_moves_the_offset_ends_as_a_failed_attempt_of_that_item',
    () async {
      library.assetList = [photo(1)];
      native.serverFor = null;
      ItemFailedProbe? probe;
      for (var round = 1; round <= 7 && probe == null; round++) {
        final ended = await scheduledRun();
        if (ended.failed > 0) {
          probe = ItemFailedProbe(round, await ledger.asset(key(1)));
          break;
        }
        for (final chunk in native.chunks) {
          await native.finish(chunk, const NativeAccepted(null));
        }
      }

      expect(probe, isNotNull, reason: 'the item stopped being sent again');
      expect(probe!.round, lessThanOrEqualTo(maxChunkAttempts + 1));
      expect(probe.row!.lastProblem, 'upload-stalled');
      expect(native.chunks, isEmpty);
    },
  );

  test('a_run_that_stopped_because_the_system_is_full_is_not_a_complete_run_and_judges_nothing', () async {
    library.assetList = [for (var n = 200; n >= 1; n--) photo(n)];

    final ended = await scheduledRun();

    expect(ended.stopReason, 'system-full');
    expect((await ledger.run(ended.runId))!.stopReason, 'system-full');
    final status = await ledger.readStatus(
      'dev-1',
      listLimit: 500,
      includeVideos: true,
    );
    expect(
      status.lastRunCompleted,
      isFalse,
      reason: 'no "up to date" on the strength of it',
    );
    expect(
      status.lastCompletedRun,
      isNull,
      reason: 'and no "last backup" time',
    );
    expect(
      reports.last.itemsTotal,
      isNull,
      reason: 'the library was not read to its end',
    );
    final rows = await ledger.uploadQueue('dev-1');
    expect(rows.map((r) => r.status).toSet(), {
      'uploading',
    }, reason: 'nothing was skipped, failed or dropped');
    expect(status.failed + status.leftOut, 0);
  });

  test('items_with_a_chunk_in_the_journal_go_on_before_new_photos_are_taken_up_when_the_system_is_full', () async {
    // The system's limit is scaled down (5 chunks instead of 40) so the test stays cheap; the rule
    // under test does not depend on the number.
    const room = 5;
    native = FakeNativeUploads(chunks, maxChunks: room)
      ..serverFor = server.client;
    library.assetList = [for (var n = room; n >= 1; n--) photo(n)];
    await scheduledRun();
    for (final chunk in native.chunks) {
      await native.finish(chunk, const NativeAccepted(null));
    }
    expect(
      native.chunks,
      hasLength(room),
      reason: '$room finished chunks fill the system',
    );
    // Three photos that are newer than all of them.
    library.assetList = [
      for (var n = room + 3; n >= room + 1; n--) photo(n),
      for (var n = room; n >= 1; n--) photo(n),
    ];

    final second = await scheduledRun();

    expect(second.stopReason, 'system-full');
    expect(sleeps, isEmpty);
    expect(
      native.chunks.where((c) => c.offset == 4).length,
      room,
      reason:
          'every old item went on with its next chunk, none was turned away',
    );
    expect(
      native.chunks.any((c) => c.itemKey.contains('p${room + 1}')),
      isFalse,
      reason: 'no new photo got a chunk while old items were still going',
    );

    // The rest follows in later runs: everything ends done.
    const total = room + 3;
    for (var round = 0; round < 10; round++) {
      if ((await statuses(total)).every((s) => s == 'done')) break;
      for (final chunk in native.chunks.where((c) => c.running)) {
        await native.finish(chunk, const NativeAccepted(null));
      }
      await scheduledRun();
    }
    expect(await statuses(total), everyElement('done'));
    expect(native.chunks, isEmpty);
  });

  test(
    'an_explicit_run_stops_the_systems_chunk_and_uploads_the_item_itself',
    () async {
      library.assetList = [photo(1), photo(2)];
      await scheduledRun();
      expect(native.running, 2);

      final ended = await explicitRun();

      expect(
        native.quiesced,
        hasLength(2),
        reason: 'each item was stopped first',
      );
      expect(native.chunks, isEmpty, reason: 'and its chunk dropped');
      expect(ended.uploaded, 2);
      expect(await statuses(2), everyElement('done'));
      expect(
        [server.stored(uploadId(1)).length, server.stored(uploadId(2)).length],
        [10, 10],
        reason: 'every byte is there exactly once',
      );
      expect(sleeps, isEmpty);
    },
  );

  test('an_explicit_run_goes_on_from_what_the_system_already_sent', () async {
    library.assetList = [photo(1)];
    await scheduledRun();
    await native.finish(native.chunks.single, const NativeAccepted(null));
    expect(server.stored(uploadId(1)).length, 4);

    final ended = await explicitRun();

    expect(ended.uploaded, 1);
    expect(server.stored(uploadId(1)).length, 10);
    expect(server.uploadCount, 1, reason: 'the same upload, not a second one');
    expect(await status(1), 'done');
  });

  test(
    'an_item_whose_task_does_not_stop_waits_and_the_run_comes_back_to_it',
    () async {
      library.assetList = [photo(1), photo(2)];
      await scheduledRun();
      native.quiet = false;

      final ended = await explicitRun(
        onSleep: (_) async {
          // The task ended while the run waited.
          native.quiet = true;
        },
      );

      expect(sleeps, isNotEmpty, reason: 'the items sat out a wait');
      expect(ended.stopReason, isNull);
      expect(
        ended.uploaded,
        2,
        reason: 'and were uploaded before the run ended',
      );
      expect(await statuses(2), everyElement('done'));
      expect(native.chunks, isEmpty);
    },
  );

  test(
    'an_item_whose_task_never_stops_is_not_touched_and_not_failed',
    () async {
      library.assetList = [photo(1)];
      await scheduledRun();
      native.quiet = false;
      final stop = Completer<void>();

      final ended = await explicitRun(
        cancel: stop.future,
        onSleep: (_) async {
          // Let the event loop turn, as a real wait would.
          await Future<void>.delayed(Duration.zero);
          if (sleeps.length >= 3 && !stop.isCompleted) stop.complete();
        },
      );

      expect(ended.failed, 0);
      expect(sleeps.length, greaterThanOrEqualTo(3), reason: 'it came back');
      expect(
        server.stored(uploadId(1)).length,
        0,
        reason: 'nothing was written',
      );
      expect(native.chunks, hasLength(1), reason: 'the chunk is still there');
      expect(await status(1), 'uploading');
    },
  );
}

final class ItemFailedProbe {
  ItemFailedProbe(this.round, this.row);

  final int round;
  final AssetRow? row;
}
