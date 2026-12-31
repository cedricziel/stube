// One foreground run over the real ledger, scan-and-stage pass, staged copies and upload
// pipeline, against the SDK's fake upload server and a scripted or fake Files side: the lock,
// the folder check of every run, the order (newest first), the network and transfer limits,
// waits and failures, and stopping on a cancel or an account switch.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/covered_library.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_scan.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/restore_attention.dart';
import 'package:photos/backup/restore_check.dart';
import 'package:photos/backup/run_card.dart';
import 'package:photos/backup/run_keeper.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:photos/backup/staging_sweep.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_backup_onboarding_library.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_controller.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;
import 'package:stube_core/upload.dart';

import '../../../../packages/stube_core/test/support/abort_aware_client.dart';
import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'support/fake_files_server.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _wifi = DeviceConditions(network: NetworkState(link: NetworkLink.wifi));
const _cellular = DeviceConditions(
  network: NetworkState(link: NetworkLink.cellular),
);
const _offline = DeviceConditions(
  network: NetworkState(link: NetworkLink.none),
);

final _t0 = DateTime.utc(2026, 3, 1);

/// Ten bytes that differ per [n], so every asset is its own content.
Uint8List _bytes(int n) => Uint8List.fromList([
  n >> 8 & 255,
  n & 255,
  for (var i = 2; i < 10; i++) (n * 7 + i) % 251,
]);

String _hashOf(List<int> bytes) =>
    (Blake3Hasher()..update(bytes)).finalizeHex();

/// A library with content: assets `p<n>` / `v<n>` hold [_bytes] of `n`, newest first as given.
final class _Library implements LibraryAlbumSource, SharedAlbumSource {
  var assetList = <LibraryAsset>[];

  /// Shared album id → its items, which are not in [assetList].
  var shared = <String, List<LibraryAsset>>{};

  /// Album id → the ids of its assets.
  var members = <String, Set<String>>{};
  Object? albumsFailure;
  var level = LibraryAccess.full;
  final opened = <String>[];
  var enumerations = 0;
  Set<String> failOpen = {};
  Set<String> unavailable = {};

  /// Images Android would hand out without their location.
  var unlocated = <String>{};
  void Function(int opened)? onOpen;

  /// Assets whose content is another asset's: `p2` holding the bytes of `p1`.
  final sameContentAs = <String, int>{};

  @override
  Future<LibraryAccess> access() async => level;

  @override
  Stream<LibraryListing> listing() => assets().map(LibraryListing.of);

  @override
  Future<LibraryAsset?> named(String localId) async => [
    ...assetList,
    for (final items in shared.values) ...items,
  ].where((a) => a.localId == localId).firstOrNull;

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => [
    for (final MapEntry(:key, :value) in shared.entries)
      LibraryAlbum(id: key, name: key, count: value.length),
  ];

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) =>
      Stream.fromIterable([
        for (final id in albumIds)
          for (final asset in shared[id] ?? const <LibraryAsset>[])
            LibraryListing.of(asset),
      ]);

  @override
  Future<List<LibraryAlbum>> albums() async => const [];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async {
    final failure = albumsFailure;
    if (failure != null) throw failure;
    return {for (final id in albumIds) ...?members[id]};
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    for (final a in assetList) {
      yield a;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opened.add('$localId/$resource');
    onOpen?.call(opened.length);
    if (failOpen.contains(localId)) return Stream.error(StateError('gone'));
    if (unlocated.contains(localId)) {
      return Stream.error(
        const LibraryOriginalUnavailable(OriginalWait.location),
      );
    }
    if (unavailable.contains(localId)) {
      return Stream.error(const LibraryOriginalUnavailable());
    }
    return Stream.value(
      _bytes(sameContentAs[localId] ?? int.parse(localId.substring(1))),
    );
  }
}

/// The Files side as the pipeline sees it: [answers] in order, then a link for everything.
final class _Linker implements BackupLinker {
  final requests = <LinkRequest>[];
  final answers = <LinkResult>[];

  /// An answer for one name, whenever it comes.
  final replies = <String, LinkResult>{};
  void Function(int started)? onLink;

  /// Held before the answer, per request, so a test orders the answers of concurrent ones.
  Future<void>? Function(LinkRequest request)? hold;
  DateTime Function()? stamp;
  final times = <DateTime>[];
  var _current = 0;
  var maxConcurrent = 0;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    requests.add(request);
    if (stamp != null) times.add(stamp!());
    onLink?.call(requests.length);
    _current++;
    if (_current > maxConcurrent) maxConcurrent = _current;
    try {
      for (var i = 0; i < 5; i++) {
        await Future<void>.delayed(Duration.zero);
      }
      final held = hold?.call(request);
      if (held != null) await held;
      final reply = replies[request.name];
      if (reply != null) return reply;
      return answers.isEmpty
          ? Linked(
              fileId: 'stube:files:file:${requests.length}',
              fileName: request.name,
            )
          : answers.removeAt(0);
    } finally {
      _current--;
    }
  }
}

const _noAnswer = LinkLater(unreachable: true);

/// A Files id as the server makes one at [at].
String _fileId(DateTime at, int n) {
  final ms = at.millisecondsSinceEpoch.toRadixString(16).padLeft(12, '0');
  return 'stube:files:file:${ms.substring(0, 8)}-${ms.substring(8)}'
      '-7000-8000-${n.toRadixString(16).padLeft(12, '0')}';
}

final class _NoLocation implements MediaLocationReader {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class _NoRequester implements BackupAccessRequester {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class _NoSettings implements AppSettingsOpener {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// A restored server that has none of the files asked about.
final class _AllGone implements RestoredFiles {
  @override
  Future<Map<String, ServerFile>> states(List<String> ids) async => {
    for (final id in ids) id: ServerFile.gone,
  };
}

/// What the phone's notification or progress card was given.
final class _CardKeeper implements RunKeeper {
  final said = <({String words, int done, int? total})>[];

  @override
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  }) async => said.add((words: words!, done: done, total: total));

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late Directory staging;
  late BackupLedger ledger;
  late StagedCopies copies;
  late FakeUploadServer server;
  late _Linker linker;
  late _Library library;
  late File lockFile;
  late DeviceConditions now;
  late DateTime clock;
  late List<Duration> sleeps;
  late BackupPolicy policy;
  late int folderChecks;
  void Function()? whenConditionsRead;
  void Function()? onSleep;
  DateTime Function()? clockOverride;
  late Future<DeviceFolderResult> Function() verify;
  var keyCount = 0;
  UploadSession? sessionIs;

  LibraryAsset photo(int n, {String? paired, DateTime? modified}) =>
      LibraryAsset(
        localId: 'p$n',
        kind: LibraryKind.photo,
        originalName: 'IMG_$n.jpg',
        modifiedAt: modified ?? _t0.add(Duration(days: n)),
        takenAt: _t0.add(Duration(days: n)),
        pairedVideoName: paired,
      );

  LibraryAsset video(int n) => LibraryAsset(
    localId: 'v$n',
    kind: LibraryKind.video,
    originalName: 'MOV_$n.mp4',
    modifiedAt: _t0.add(Duration(days: n)),
    takenAt: _t0.add(Duration(days: n)),
  );

  ResumableUploader uploaderOver(UploadStateStore store) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: AbortAwareClient(server.client),
    ),
    store: store,
    chunkBytes: 4,
    newIdempotencyKey: () => 'key-${++keyCount}',
    session: sessionIs == null ? null : () async => sessionIs!,
  );

  UploadPipeline pipelineOver(BackupLinker linkWith) => UploadPipeline(
    ledger: ledger,
    deviceId: 'dev-1',
    copies: copies,
    linker: linkWith,
    jitter: () => 0,
    uploaderFor: uploaderOver,
  );

  ForegroundRun runner({
    BackupLinker? linkWith,
    int stagedAhead = 4,
    int progressStep = 512 * 1024,
    int maxWaits = 3,
    Duration maxServerWait = const Duration(minutes: 10),
    Duration presenceMaxAge = const Duration(minutes: 10),
    int presenceBatchLimit = maxPresenceHashes,
    Future<StagingSweep> Function(Directory, {required DateTime now})?
    sweepOrphans,
    RunObserver? observer,
    Future<int> Function()? free,
    Future<DeviceFolderResult> Function()? verifyWith,
    DateTime? since,
    Set<String>? albums,
    Set<String>? sharedAlbums,
    Future<bool> Function()? stillChosen,
    Future<DeviceFolderHashes> Function()? continuedFolder,
    Duration networkWait = Duration.zero,
  }) => ForegroundRun(
    ledger: ledger,
    deviceId: 'dev-1',
    source: library,
    copies: copies,
    pipeline: pipelineOver(linkWith ?? linker),
    verifyFolder: verifyWith ?? verify,
    continuedFolder: continuedFolder,
    networkWait: networkWait,
    policy: policy,
    since: since,
    albums: albums,
    sharedAlbums: sharedAlbums,
    stillChosen: stillChosen ?? () async => true,
    conditions: () async {
      whenConditionsRead?.call();
      return now;
    },
    lockFile: lockFile,
    freeBytes: free ?? () async => 100 << 30,
    stagedAhead: stagedAhead,
    progressStep: progressStep,
    maxWaits: maxWaits,
    maxServerWait: maxServerWait,
    presenceMaxAge: presenceMaxAge,
    presenceBatchLimit: presenceBatchLimit,
    sweepOrphans: sweepOrphans ?? sweepStagingOrphans,
    observer: observer,
    clock: () => clockOverride?.call() ?? clock,
    sleep: (d) async {
      sleeps.add(d);
      final hook = onSleep;
      if (hook != null) {
        // The run is stopped while it waits: the clock does not move and the wait never ends.
        hook();
        return Completer<void>().future;
      }
      clock = clock.add(d);
    },
  );

  Future<RunEnded> runOnce({
    ForegroundRun? with_,
    RunOrigin origin = RunOrigin.explicit,
    Future<void>? cancel,
    Future<void>? accountSwitched,
  }) async => (await (with_ ?? runner()).run(
    origin: origin,
    cancel: cancel,
    accountSwitched: accountSwitched,
  )) as RunEnded;

  AssetKey key(String id, [String resource = 'photo']) =>
      AssetKey(deviceId: 'dev-1', localId: id, resource: resource);

  Future<String> status(String id, [String resource = 'photo']) async =>
      (await ledger.asset(key(id, resource)))!.status;

  List<String> linkedNames() => [for (final r in linker.requests) r.name];

  int stagedFiles() => staging.listSync().whereType<File>().length;

  /// A restart: the ledger file is closed and opened again, as when the app was killed.
  Future<void> restart() async {
    await ledger.close();
    ledger = await BackupLedger.open(
      NativeDatabase(File('${dir.path}/ledger.sqlite')),
      _scope,
    );
  }

  /// [resource] of photo [n] failed for good before the run, the other part not yet read.
  Future<void> failedEarlier(int n, String resource) async {
    final taken = _t0.add(Duration(days: n));
    await ledger.recordScan('dev-1', [
      for (final part in ['photo', 'paired_video'])
        ScannedResource(
          localId: 'p$n',
          resource: part,
          modifiedAt: taken,
          takenAt: taken,
        ),
    ]);
    final at = AssetKey(deviceId: 'dev-1', localId: 'p$n', resource: resource);
    for (var i = 0; i < BackupLedger.maxAttempts; i++) {
      await ledger.markHashing(at);
      await ledger.recordFailure(at, problem: 'read-failed');
    }
  }

  Future<DateTime?> deadlineOf(String id) async {
    final at = (await ledger.asset(key(id)))!.retryNotBefore;
    return at == null
        ? null
        : DateTime.fromMillisecondsSinceEpoch(at, isUtc: true);
  }

  Future<int> copiesHeld() async => [
    for (final row in await ledger.uploadQueue('dev-1'))
      if (await copies.find(row) != null) row,
  ].length;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('run');
    staging = Directory('${dir.path}/staging')..createSync();
    lockFile = File('${dir.path}/backup.lock');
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
    linker = _Linker();
    linker.stamp = () => clock;
    library = _Library();
    now = _wifi;
    clock = DateTime.utc(2026, 4, 1);
    sleeps = [];
    policy = const BackupPolicy();
    folderChecks = 0;
    whenConditionsRead = null;
    onSleep = null;
    clockOverride = null;
    keyCount = 0;
    sessionIs = null;
    verify = () async {
      folderChecks++;
      return const DeviceFolderDone();
    };
  });
  tearDown(() async {
    await ledger.close();
    dir.deleteSync(recursive: true);
  });

  group('one run at a time', () {
    test('a_second_run_exits_at_once_while_one_holds_the_lock', () async {
      library.assetList = [photo(1)];
      final held = await BackupRun.tryStart(lockFile);

      final result = await runner().run(origin: RunOrigin.explicit);

      expect(result, isA<RunNotStarted>());
      expect(server.seen, isEmpty);
      expect(library.enumerations, 0);
      expect(folderChecks, 0);
      expect(await ledger.run(1), isNull, reason: 'no run row either');
      await held!.finish();

      final later = await runOnce();
      expect(later.uploaded, 1);
    });

    test('the_lock_is_released_when_the_run_fails', () async {
      library.assetList = [photo(1)];
      verify = () async => throw StateError('boom');

      await expectLater(runOnce(), throwsStateError);
      final again = await BackupRun.tryStart(lockFile);

      expect(again, isNotNull);
      await again!.finish();
    });
  });

  group('the order and the pace', () {
    test('a_run_backs_up_the_newest_first_and_cleans_up', () async {
      library.assetList = [photo(3), photo(2), photo(1)];

      final ended = await runOnce();

      expect(linker.requests, hasLength(3));
      expect(
        (ended.uploaded, ended.failed, ended.skipped, ended.stopReason),
        (3, 0, 0, null),
      );
      expect(ended.bytes, 30);
      for (final id in ['p1', 'p2', 'p3']) {
        expect(await status(id), 'done');
      }
      expect(stagedFiles(), 0);
      final row = (await ledger.run(ended.runId))!;
      expect((row.uploaded, row.bytes, row.stopReason), (3, 30, null));
      expect((row.trigger, row.endedAt != null), ('explicit', true));
    });

    test('a_run_says_what_it_sends_now_next_and_has_just_saved', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      // One transfer at a time, so the order is certain.
      now = _cellular;
      library.assetList = [for (var n = 6; n >= 1; n--) photo(n)];
      final seen = <RunProgress>[];

      await runOnce(with_: runner(progressStep: 4, observer: seen.add));

      expect({for (final p in seen) p.startedAt}, {DateTime.utc(2026, 4, 1)});
      final sending = [for (final p in seen) ?p.current];
      expect(sending.map((c) => c.localId).toSet(), {
        for (var n = 1; n <= 6; n++) 'p$n',
      });
      expect(sending.map((c) => c.bytes).toSet(), {10});
      expect(sending.where((c) => c.sent > 0 && c.sent < 10), isNotEmpty);
      for (final p in seen) {
        expect(p.next.length, lessThanOrEqualTo(4));
        expect(p.next, isNot(contains(p.current?.localId)));
      }
      // Newest first, as they are sent.
      expect(
        seen.map((p) => p.next).where((next) => next.length > 1),
        everyElement(
          predicate<List<String>>((next) {
            final sorted = [...next]..sort((a, b) => b.compareTo(a));
            return next.join() == sorted.join();
          }),
        ),
      );
      expect(seen.last.saved, ['p1', 'p2', 'p3']);
      expect(seen.last.current, isNull);
      expect(seen.last.next, isEmpty);
      // What is printed still names nothing of the library.
      expect(seen.map((p) => '$p').join(), isNot(contains('p1')));
    });

    test('items_go_newest_first', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [photo(3), photo(2), photo(1)];

      await runOnce();

      expect(linkedNames(), ['IMG_3.jpg', 'IMG_2.jpg', 'IMG_1.jpg']);
    });

    test('one_transfer_at_a_time_on_mobile_data_two_on_wifi', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      library.assetList = [for (var n = 6; n >= 1; n--) photo(n)];

      now = _cellular;
      final onMobile = await runOnce();
      expect(onMobile.uploaded, 6);
      expect(linker.maxConcurrent, 1);

      // The first link waits until a second one has started, so two overlap however the staging
      // of the next photo is timed; a run that never starts a second one gives up waiting.
      final second = Completer<void>();
      linker = _Linker()
        ..onLink = ((started) {
          if (started >= 2 && !second.isCompleted) second.complete();
        })
        ..hold = ((_) => second.future.timeout(
          const Duration(seconds: 5),
          onTimeout: () {},
        ));
      library.assetList = [for (var n = 12; n >= 7; n--) photo(n)];
      now = _wifi;
      await runOnce();
      expect(linker.maxConcurrent, 2);
    });

    test('staging_stays_a_few_items_ahead_of_the_uploads', () async {
      library.assetList = [for (var n = 8; n >= 1; n--) photo(n)];
      var most = 0;
      final watching = _Watching(linker, () async {
        final waiting = (await ledger.uploadQueue('dev-1')).length;
        if (waiting > most) most = waiting;
      });

      final ended = await runOnce(
        with_: runner(linkWith: watching, stagedAhead: 2),
      );

      expect(ended.uploaded, 8);
      expect(most, inInclusiveRange(1, 2));
      expect(library.opened, hasLength(8));
    });
  });

  group('what an earlier run left', () {
    test('a_new_photo_goes_before_the_rows_an_earlier_run_left', () async {
      // The earlier run staged the old photo and lost the network before it uploaded.
      policy = const BackupPolicy(cellular: CellularUse.photos);
      library
        ..assetList = [photo(2)]
        ..onOpen = (_) => now = _offline;
      final earlier = await runOnce();
      expect(earlier.stopReason, 'offline');
      expect(await status('p2'), 'uploading');
      expect(linker.requests, isEmpty);
      library.onOpen = null;
      now = _cellular;
      library.assetList = [photo(9), photo(2)];

      final ended = await runOnce(with_: runner(stagedAhead: 1));

      expect(linkedNames().first, 'IMG_9.jpg');
      expect(linker.requests, hasLength(2));
      expect(ended.uploaded, 2);
      expect(library.opened.where((o) => o.startsWith('p2')), hasLength(1));
    });

    test(
      'leftovers_alone_are_taken_newest_first_when_nothing_is_new',
      () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        library
          ..assetList = [photo(3), photo(2), photo(1)]
          ..onOpen = (n) {
            if (n == 3) now = _offline;
          };
        await runOnce(with_: runner(stagedAhead: 4));
        library.onOpen = null;
        now = _cellular;
        library.assetList = [];
        expect(await ledger.uploadQueue('dev-1'), hasLength(3));

        await runOnce();

        expect(linkedNames(), ['IMG_3.jpg', 'IMG_2.jpg', 'IMG_1.jpg']);
      },
    );
  });

  group('a start day', () {
    // photo(n) is taken (and modified) n days after _t0.
    final day3 = _t0.add(const Duration(days: 3));

    test('assets_before_it_are_never_scanned_staged_hashed_or_sent', () async {
      // The platform's order is not by date: old ones sit between new ones.
      library.assetList = [photo(5), photo(1), photo(4), photo(2), photo(3)];

      final ended = await runOnce(with_: runner(since: day3));

      expect((ended.uploaded, ended.stopReason), (3, null));
      expect(library.opened.map((o) => o.split('/').first).toSet(), {
        'p5',
        'p4',
        'p3',
      }, reason: 'the bytes of an older one are never read');
      expect(linkedNames().toSet(), {'IMG_5.jpg', 'IMG_4.jpg', 'IMG_3.jpg'});
      for (final id in ['p1', 'p2']) {
        expect(await ledger.asset(key(id)), isNull, reason: '$id: no row');
      }
      for (final id in ['p3', 'p4', 'p5']) {
        expect(await status(id), 'done');
      }
      expect(stagedFiles(), 0);
    });

    test('the_boundary_is_inclusive_to_the_millisecond', () async {
      library.assetList = [photo(3)];

      final on = await runOnce(with_: runner(since: day3));
      expect(on.uploaded, 1);

      await ledger.close();
      dir.listSync().whereType<File>().forEach((f) {
        if (f.path.endsWith('ledger.sqlite')) f.deleteSync();
      });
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
      library.opened.clear();
      final after = await runOnce(
        with_: runner(since: day3.add(const Duration(milliseconds: 1))),
      );
      expect(after.uploaded, 0);
      expect(library.opened, isEmpty);
      expect(await ledger.asset(key('p3')), isNull);
    });

    test(
      'an_asset_without_a_taken_time_is_dated_by_its_modified_time',
      () async {
        library.assetList = [
          LibraryAsset(
            localId: 'p9',
            kind: LibraryKind.photo,
            originalName: 'IMG_9.jpg',
            modifiedAt: _t0.add(const Duration(days: 9)),
          ),
          LibraryAsset(
            localId: 'p1',
            kind: LibraryKind.photo,
            originalName: 'IMG_1.jpg',
            modifiedAt: _t0.add(const Duration(days: 1)),
          ),
        ];

        final ended = await runOnce(with_: runner(since: day3));

        expect(ended.uploaded, 1);
        expect(linkedNames(), ['IMG_9.jpg']);
        expect(await ledger.asset(key('p1')), isNull);
      },
    );

    test('an_edited_old_photo_stays_out', () async {
      library.assetList = [
        photo(1, modified: _t0.add(const Duration(days: 30))),
        photo(4),
      ];

      final ended = await runOnce(with_: runner(since: day3));

      expect(ended.uploaded, 1);
      expect(linkedNames(), ['IMG_4.jpg']);
      expect(await ledger.asset(key('p1')), isNull);
    });

    test('no_start_day_is_all_time', () async {
      library.assetList = [photo(5), photo(1), photo(4)];

      final ended = await runOnce(with_: runner());

      expect(ended.uploaded, 3);
    });

    test('videos_follow_the_same_day_and_the_policy_on_top', () async {
      library.assetList = [video(5), video(1), photo(4), photo(2)];

      final ended = await runOnce(with_: runner(since: day3));
      expect(ended.uploaded, 2);
      expect(linkedNames().toSet(), {'MOV_5.mp4', 'IMG_4.jpg'});

      policy = const BackupPolicy(includeVideos: false);
      library.assetList = [video(7), photo(6), photo(2), video(1)];
      library.opened.clear();
      final noVideos = await runOnce(with_: runner(since: day3));
      expect(noVideos.uploaded, 1);
      expect(library.opened.map((o) => o.split('/').first), ['p6']);
    });

    group('the picked albums', () {
      test('assets_outside_them_are_never_scanned_staged_or_sent', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        library.members = {
          'camera': {'p3', 'p1'},
        };

        final ended = await runOnce(with_: runner(albums: {'camera'}));

        expect((ended.uploaded, ended.stopReason), (2, null));
        expect(linkedNames().toSet(), {'IMG_3.jpg', 'IMG_1.jpg'});
        expect(await ledger.asset(key('p2')), isNull);
      });

      for (final (name, own, names) in [
        ('none', <String>{}, {'IMG_9.jpg'}),
        ('some', {'camera'}, {'IMG_1.jpg', 'IMG_9.jpg'}),
      ]) {
        test(
          'a shared item is backed up with $name of the own albums',
          () async {
            library.assetList = [photo(2), photo(1)];
            library.members = {
              'camera': {'p1'},
            };
            library.shared = {
              'trip': [photo(9)],
            };

            final ended = await runOnce(
              with_: runner(albums: own, sharedAlbums: {'trip'}),
            );

            expect((ended.uploaded, ended.stopReason), (names.length, null));
            expect(linkedNames().toSet(), names);
            expect(library.opened, contains('p9/photo'));
            expect(await status('p9'), 'done');
          },
        );
      }

      test('a_shared_live_photo_is_its_still_alone_with_videos_off', () async {
        policy = const BackupPolicy(includeVideos: false);
        library.assetList = [photo(1, paired: 'IMG_1.MOV')];
        library.shared = {
          'trip': [photo(9, paired: 'IMG_9.MOV')],
        };

        final ended = await runOnce(with_: runner(sharedAlbums: {'trip'}));

        expect((ended.uploaded, ended.stopReason), (2, null));
        expect(linkedNames().toSet(), {'IMG_1.jpg', 'IMG_9.jpg'});
        expect(await ledger.asset(key('p9', 'paired_video')), isNull);
        expect(await ledger.unreadSharedIds('dev-1'), isEmpty);
        // Nothing is left that the Backup screen would call not backed up.
        expect(
          await countNotRecorded(
            coveredLibrary(library, sharedAlbums: {'trip'}),
            ledger,
            'dev-1',
            includeVideos: false,
          ),
          0,
        );

        // Videos turned on later: both paired videos, the own and the shared, wait again.
        policy = const BackupPolicy();
        Future<int?> count() => countNotRecorded(
          coveredLibrary(library, sharedAlbums: {'trip'}),
          ledger,
          'dev-1',
          includeVideos: true,
        );
        expect(await count(), 2);

        final later = await runOnce(with_: runner(sharedAlbums: {'trip'}));

        expect((later.uploaded, later.stopReason), (2, null));
        expect(await status('p1', 'paired_video'), 'done');
        expect(await status('p9', 'paired_video'), 'done');
        expect(await count(), 0);
      });

      test('nothing_of_an_unticked_shared_album_is_sent', () async {
        library.assetList = [];
        library.shared = {
          'trip': [photo(9), photo(8)],
        };
        library.onOpen = (n) {
          if (n >= 2) now = _offline;
        };
        await runOnce(with_: runner(sharedAlbums: {'trip'}, stagedAhead: 8));
        library.onOpen = null;
        now = _wifi;
        library.opened.clear();
        linker.requests.clear();
        // Unticked, and its rows could not be dropped when that was saved.
        library.shared = {};

        final ended = await runOnce(with_: runner());

        expect((ended.uploaded, ended.stopReason), (0, null));
        expect(linker.requests, isEmpty);
        expect(await ledger.asset(key('p9')), isNull);
        expect(await ledger.asset(key('p8')), isNull);
        expect(stagedFiles(), 0);
      });

      test('a_leftover_upload_outside_them_is_not_sent', () async {
        library.assetList = [photo(4), photo(1)];
        var seen = 0;
        library.onOpen = (n) {
          seen = n;
          if (n >= 2) now = _offline;
        };
        await runOnce(with_: runner(stagedAhead: 8));
        expect(seen, 2);
        library.onOpen = null;
        now = _wifi;
        library.opened.clear();
        linker.requests.clear();

        library.members = {
          'camera': {'p4'},
        };
        final ended = await runOnce(with_: runner(albums: {'camera'}));

        expect(ended.uploaded, 1);
        expect(linkedNames(), ['IMG_4.jpg']);
        expect(await status('p1'), 'uploading', reason: 'row untouched');
      });

      test('new_choice_applies_before_the_next_item', () async {
        library.assetList = [photo(3), photo(2), photo(1)];

        final ended = await runOnce(
          with_: runner(
            stagedAhead: 1,
            stillChosen: () async => linker.requests.isEmpty,
          ),
        );

        // Its own reason: nothing was stopped because the person left.
        expect(ended.stopReason, 'choice-changed');
        expect(ended.uploaded, lessThan(3));
      });

      test('an_album_added_later_is_sent_whatever_earlier_runs_saw', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        library.members = {
          'a': {'p3'},
          'b': {'p2', 'p1'},
        };
        // A run of everything sees B and leaves it unfinished, then only A is chosen.
        library.unavailable = {'p2', 'p1'};
        await runOnce();
        await ledger.dropUnfinished('dev-1', keep: (id) => id == 'p3');
        expect(await ledger.asset(key('p2')), isNull);
        library.unavailable = {};
        final first = await runOnce(with_: runner(albums: {'a'}));
        expect(first.stopReason, isNull);
        expect(linkedNames(), ['IMG_3.jpg']);
        linker.requests.clear();

        final second = await runOnce(with_: runner(albums: {'a', 'b'}));

        expect((second.uploaded, second.stopReason), (2, null));
        expect(linkedNames().toSet(), {'IMG_2.jpg', 'IMG_1.jpg'});
      });

      test('albums_that_cannot_be_read_send_nothing', () async {
        library.assetList = [photo(2), photo(1)];
        library.albumsFailure = const LibraryPlatformFailed('X');

        final ended = await runOnce(with_: runner(albums: {'camera'}));

        expect((ended.uploaded, ended.stopReason), (0, 'library-scan-failed'));
        expect(library.opened, isEmpty);
      });
    });

    group('what an earlier run left', () {
      Future<void> leave(List<LibraryAsset> assets, {int upTo = 99}) async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        library
          ..assetList = assets
          ..onOpen = (n) {
            if (n >= upTo) now = _offline;
          };
        await runOnce(with_: runner(stagedAhead: 8));
        library.onOpen = null;
        now = _cellular;
        library.opened.clear();
        linker.requests.clear();
      }

      test(
        'older_uploading_and_linking_rows_are_neither_sent_nor_touched',
        () async {
          await leave([photo(4), photo(2), photo(1)], upTo: 3);
          await ledger.markLinking(key('p2'));
          expect(await status('p1'), 'uploading');
          expect(await status('p2'), 'linking');
          expect(await status('p4'), 'uploading');
          final p1 = await ledger.asset(key('p1'));
          final p2 = await ledger.asset(key('p2'));

          library.assetList = [];
          final ended = await runOnce(with_: runner(since: day3));

          expect(ended.uploaded, 1);
          expect(linkedNames(), ['IMG_4.jpg']);
          expect(
            library.opened,
            isEmpty,
            reason: 'no bytes of an older row read',
          );
          expect(await ledger.asset(key('p1')), p1, reason: 'row untouched');
          expect(await ledger.asset(key('p2')), p2, reason: 'row untouched');
          expect(
            await copies.find((await ledger.asset(key('p1')))!),
            isNotNull,
          );
          expect(
            await copies.find((await ledger.asset(key('p2')))!),
            isNotNull,
          );
          expect(await status('p4'), 'done');
        },
      );

      test(
        'a_leftover_is_dated_by_when_it_was_taken_and_the_day_itself_counts',
        () async {
          final edited = _t0.add(const Duration(days: 30));
          final longAgo = _t0.subtract(const Duration(days: 30));
          await leave([
            photo(
              3,
              modified: longAgo,
            ), // taken on the day, modified long ago: in
            photo(2, modified: edited), // taken before, edited since: out
            photo(5, modified: longAgo), // taken after, modified long ago: in
          ], upTo: 3);
          expect(await ledger.uploadQueue('dev-1'), hasLength(3));
          final out = await ledger.asset(key('p2'));

          library.assetList = [];
          final ended = await runOnce(with_: runner(since: day3));

          expect(ended.uploaded, 2);
          expect(linkedNames().toSet(), {'IMG_3.jpg', 'IMG_5.jpg'});
          expect(await ledger.asset(key('p2')), out);
          expect(library.opened, isEmpty);
        },
      );

      test(
        'a_leftover_in_range_still_goes_and_all_time_takes_the_older_ones',
        () async {
          await leave([photo(4), photo(2), photo(1)], upTo: 3);

          library.assetList = [];
          await runOnce(with_: runner(since: day3));
          expect(linkedNames(), ['IMG_4.jpg']);

          linker.requests.clear();
          final all = await runOnce();
          expect(
            all.uploaded,
            2,
            reason: 'widening the range finds them again',
          );
          expect(linkedNames().toSet(), {'IMG_2.jpg', 'IMG_1.jpg'});
        },
      );

      test('older_pending_rows_of_an_earlier_scan_are_not_staged', () async {
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: 'p1',
            resource: 'photo',
            modifiedAt: _t0.add(const Duration(days: 1)),
            takenAt: _t0.add(const Duration(days: 1)),
          ),
        ]);
        final before = await ledger.asset(key('p1'));
        library.assetList = [photo(1), photo(4)];

        final ended = await runOnce(with_: runner(since: day3));

        expect(ended.uploaded, 1);
        expect(library.opened.map((o) => o.split('/').first), ['p4']);
        expect(await ledger.asset(key('p1')), before);
        expect(await status('p1'), 'pending');
      });

      test(
        'an_older_leftover_does_not_hold_the_run_back_or_report_a_wait',
        () async {
          await leave([photo(2)], upTo: 1);
          final waiting = (await ledger.asset(key('p2')))!;
          expect(
            await ledger.deferItem(
              key('p2'),
              clock.add(const Duration(days: 2)),
              ifGeneration: waiting.generation!,
            ),
            isTrue,
          );
          library.assetList = [photo(5)];

          final ended = await runOnce(with_: runner(since: day3));

          expect((ended.uploaded, ended.stopReason), (1, null));
          expect(sleeps, isEmpty);
        },
      );
    });
  });

  group('network and policy', () {
    test('wifi_only_on_mobile_data_stops_before_anything_is_read', () async {
      library.assetList = [photo(1)];
      now = _cellular;

      final ended = await runOnce();

      expect(ended.stopReason, 'waiting-for-wifi');
      expect(
        folderChecks,
        0,
        reason: 'Files is not asked on a network that may not be used',
      );
      expect(library.enumerations, 0);
      expect(library.opened, isEmpty);
      expect(server.seen, isEmpty);
      expect(linker.requests, isEmpty);
      final row = (await ledger.run(ended.runId))!;
      expect((row.stopReason, row.endedAt != null), ('waiting-for-wifi', true));
    });

    test('offline_and_roaming_stop_at_once_with_their_reason', () async {
      library.assetList = [photo(1)];
      policy = const BackupPolicy(cellular: CellularUse.photosAndVideos);

      now = _offline;
      expect((await runOnce()).stopReason, 'offline');
      now = const DeviceConditions(
        network: NetworkState(link: NetworkLink.cellular, roaming: true),
      );
      expect((await runOnce()).stopReason, 'roaming');
      expect(library.enumerations, 0);
    });

    test(
      'battery_saver_stops_a_scheduled_run_but_not_an_explicit_one',
      () async {
        library.assetList = [photo(1)];
        now = const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
          batterySaver: true,
        );

        final scheduled = await runOnce(origin: RunOrigin.scheduled);
        expect(scheduled.stopReason, 'battery-saver');
        expect(library.enumerations, 0);

        final explicit = await runOnce();
        expect((explicit.stopReason, explicit.uploaded), (null, 1));
      },
    );

    test('waiting_for_the_charger_stops_before_anything_is_read', () async {
      policy = const BackupPolicy(onlyWhileCharging: true);
      library.assetList = [photo(1)];

      final ended = await runOnce();

      expect(ended.stopReason, 'waiting-for-charger');
      expect(library.enumerations, 0);
    });

    test(
      'photos_waiting_only_for_their_location_end_the_run_saying_so',
      () async {
        library.assetList = [photo(2), photo(1)];
        library.unlocated = {'p2'};

        final ended = await runOnce();

        expect((ended.uploaded, ended.stopReason), (1, 'waiting-for-location'));
      },
    );

    test('a_location_and_another_wait_end_the_run_as_unreadable', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      library.unlocated = {'p2'};
      library.unavailable = {'p3'};

      final ended = await runOnce();

      expect(ended.stopReason, 'waiting-for-original');
    });

    test('an_item_that_cannot_be_read_waits_and_the_run_says_so', () async {
      library.assetList = [photo(2), photo(1)];
      library.unavailable = {'p2'};

      final ended = await runOnce();

      expect((ended.uploaded, ended.stopReason), (1, 'waiting-for-original'));
      expect(await status('p2'), isNot('done'));

      library.unavailable = {};
      final again = await runOnce();
      expect((again.uploaded, again.stopReason), (1, null));
    });

    test('nothing_is_opened_once_the_network_no_longer_allows_it', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      library.onOpen = (_) => now = _cellular;

      final ended = await runOnce();

      expect(library.opened, ['p3/photo']);
      expect(ended.stopReason, 'waiting-for-wifi');
    });

    group('a run the person started sits out a server it cannot reach', () {
      const patience = Duration(minutes: 10);

      /// Nothing answers from now until [after] has passed, or ever with null.
      void silent({Duration? after}) {
        final back = after == null ? null : clock.add(after);
        bool gone() => back == null || clock.isBefore(back);
        server.loseResponse = (_) => gone();
        linker.hold = (request) async {
          if (gone()) linker.replies[request.name] = _noAnswer;
          if (!gone()) linker.replies.remove(request.name);
        };
      }

      test('as_a_whole_and_counts_nothing_against_a_photo', () async {
        library.assetList = [for (var n = 8; n > 0; n--) photo(n)];
        linker.onLink = (n) {
          if (n == 2) silent(after: const Duration(seconds: 40));
        };
        final seen = <String?>[];

        final ended = await runOnce(
          with_: runner(
            networkWait: patience,
            maxWaits: 1,
            observer: (p) => seen.add(p.holding),
          ),
        );

        expect((ended.uploaded, ended.failed, ended.stopReason), (8, 0, null));
        expect(seen, contains('server-unreachable'));
        expect(seen.last, isNull);
      });

      test('also_behind_a_proxy_that_answers_502_and_goes_on', () async {
        library.assetList = [for (var n = 8; n > 0; n--) photo(n)];
        linker.onLink = (n) {
          if (n != 2) return;
          final back = clock.add(const Duration(seconds: 40));
          server.intercept = (_) => clock.isBefore(back)
              ? http.StreamedResponse(
                  Stream.value(utf8.encode('<html></html>')),
                  502,
                  headers: {'content-type': 'text/html'},
                )
              : null;
        };
        final seen = <String?>[];

        final ended = await runOnce(
          with_: runner(
            networkWait: patience,
            maxWaits: 1,
            observer: (p) => seen.add(p.holding),
          ),
        );

        expect((ended.uploaded, ended.failed, ended.stopReason), (8, 0, null));
        expect(seen, contains('server-unreachable'));
      });

      test('and_ends_saying_so_when_it_stays_gone', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        silent();

        final ended = await runOnce(with_: runner(networkWait: patience));

        expect(
          (ended.uploaded, ended.failed, ended.stopReason),
          (0, 0, 'server-unreachable'),
        );
        expect(
          sleeps.fold(Duration.zero, (sum, d) => sum + d),
          greaterThanOrEqualTo(patience),
        );
        for (final row in await ledger.uploadQueue('dev-1')) {
          expect(row.retryNotBefore, isNull, reason: 'the next press sends it');
        }
      });

      test('but_one_photo_that_fails_alone_is_counted_as_its_own', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        linker.replies['IMG_2.jpg'] = _noAnswer;
        final seen = <String?>[];

        final ended = await runOnce(
          with_: runner(
            networkWait: patience,
            observer: (p) => seen.add(p.holding),
          ),
        );

        expect((ended.uploaded, ended.stopReason), (2, null));
        expect(seen, isNot(contains('server-unreachable')));
      });

      test('also_when_it_is_gone_as_the_run_starts', () async {
        library.assetList = [photo(1)];
        var asked = 0;

        final ended = await runOnce(
          with_: runner(
            networkWait: patience,
            verifyWith: () async => ++asked < 3
                ? const DeviceFolderLater(unreachable: true)
                : const DeviceFolderDone(),
          ),
        );

        expect((ended.uploaded, ended.stopReason), (1, null));
      });
    });

    group('a run the person started sits out a lost network', () {
      const patience = Duration(minutes: 10);

      /// The network comes back [after] the moment this is called.
      void returnsAfter(Duration after) {
        final back = clock.add(after);
        whenConditionsRead = () {
          if (!clock.isBefore(back)) {
            now = _wifi;
            whenConditionsRead = null;
          }
        };
      }

      test('and_goes_on_by_itself_when_it_is_back', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        linker.onLink = (n) {
          if (n == 1) {
            now = _offline;
            returnsAfter(const Duration(seconds: 15));
          }
        };
        final seen = <String?>[];

        final ended = await runOnce(
          with_: runner(
            networkWait: patience,
            observer: (p) => seen.add(p.holding),
          ),
        );

        expect((ended.uploaded, ended.stopReason), (3, null));
        expect(seen, contains('offline'));
        expect(seen.last, isNull);
      });

      test(
        'and_reads_nothing_meanwhile_and_counts_nothing_against_it',
        () async {
          library
            ..assetList = [photo(3), photo(2), photo(1)]
            ..onOpen = (n) {
              if (n == 1) {
                now = _offline;
                returnsAfter(const Duration(seconds: 15));
              }
            };

          final ended = await runOnce(with_: runner(networkWait: patience));

          expect(
            (ended.uploaded, ended.failed, ended.stopReason),
            (3, 0, null),
          );
          expect(library.opened, hasLength(3));
        },
      );

      test('but_ends_when_it_stays_gone', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        linker.onLink = (n) {
          if (n == 1) now = _offline;
        };

        final ended = await runOnce(with_: runner(networkWait: patience));

        expect(ended.stopReason, 'offline');
        expect(sleeps.fold(Duration.zero, (sum, d) => sum + d), patience);
      });

      test('and_a_scheduled_run_does_not', () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        linker.onLink = (n) {
          if (n == 1) now = _offline;
        };

        final ended = await runOnce(
          with_: runner(networkWait: patience),
          origin: RunOrigin.scheduled,
        );

        expect(ended.stopReason, 'offline');
        expect(sleeps, isEmpty);
      });
    });

    test('losing_the_network_mid_run_stops_after_the_item_under_way', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [photo(3), photo(2), photo(1)];
      linker.onLink = (n) {
        if (n == 1) now = _offline;
      };

      final ended = await runOnce();

      expect(ended.stopReason, 'offline');
      expect(linker.requests, hasLength(1));
      expect(ended.uploaded, 1);
      expect(await status('p3'), 'done');
      expect(await status('p2'), 'uploading');
      expect(await ledger.uploadQueue('dev-1'), hasLength(2));
    });

    test('videos_wait_for_wifi_while_photos_go_on_mobile_data', () async {
      // A video staged on Wi-Fi earlier, then a run on mobile data with photos only.
      library
        ..assetList = [video(2)]
        ..onOpen = (_) => now = _offline;
      await runOnce();
      expect(await status('v2', 'video'), 'uploading');
      library.onOpen = null;
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [photo(3), video(2), photo(1)];
      library.opened.clear();

      final ended = await runOnce();

      expect(ended.uploaded, 2);
      expect(ended.stopReason, 'waiting-for-wifi');
      expect(linkedNames(), ['IMG_3.jpg', 'IMG_1.jpg']);
      expect(await status('v2', 'video'), 'uploading');
      expect(await ledger.uploadQueue('dev-1'), hasLength(1));
      expect(
        await copiesHeld(),
        1,
        reason: 'the video keeps its copy for a run on Wi-Fi',
      );
      expect(library.opened, [
        'p3/photo',
        'p1/photo',
      ], reason: 'no video is read');

      now = _wifi;
      final next = await runOnce();
      expect(next.uploaded, 1);
      expect(await status('v2', 'video'), 'done');
    });

    test(
      'videos_that_cannot_go_now_do_not_hold_the_photos_behind_them',
      () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        now = _cellular;
        library.assetList = [video(4), video(3), photo(2), photo(1)];

        final ended = await runOnce(with_: runner(stagedAhead: 2));

        expect((ended.uploaded, ended.stopReason), (2, null));
        expect(library.opened, ['p2/photo', 'p1/photo']);
        expect(linkedNames(), ['IMG_2.jpg', 'IMG_1.jpg']);
      },
    );

    test(
      'a_network_that_changes_after_staging_ends_the_run_instead_of_waiting',
      () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        library
          ..assetList = [video(4), video(3), photo(2), photo(1)]
          ..onOpen = (n) {
            if (n == 2) now = _cellular;
          };

        final ended = await runOnce(with_: runner(stagedAhead: 2))
            .timeout(const Duration(seconds: 20));

        expect(ended.stopReason, 'waiting-for-wifi');
        expect(ended.uploaded, 0);
        expect(await status('v4', 'video'), 'uploading');
        expect(await status('v3', 'video'), 'uploading');
        expect(await copiesHeld(), 2);
      },
    );

    test('a_left_over_video_with_videos_off_does_not_stall_the_pass', () async {
      library
        ..assetList = [video(9)]
        ..onOpen = (_) => now = _offline;
      await runOnce();
      library.onOpen = null;
      now = _wifi;
      policy = const BackupPolicy(includeVideos: false);
      library.assetList = [photo(3), photo(2), photo(1)];

      final ended = await runOnce(with_: runner(stagedAhead: 1))
          .timeout(const Duration(seconds: 20));

      expect((ended.uploaded, ended.stopReason), (3, null));
      expect(
        await status('v9', 'video'),
        'uploading',
        reason: 'kept for a run with videos',
      );
    });

    test('videos_the_person_left_out_are_never_staged', () async {
      policy = const BackupPolicy(includeVideos: false);
      library.assetList = [photo(3), video(2), photo(1, paired: 'IMG_1.mov')];

      final ended = await runOnce();

      expect(ended.uploaded, 2);
      expect(library.opened, ['p3/photo', 'p1/photo']);
      expect(linkedNames(), unorderedEquals(['IMG_3.jpg', 'IMG_1.jpg']));
    });

    test('videos_turned_on_later_pick_up_the_older_ones', () async {
      policy = const BackupPolicy(includeVideos: false);
      library.assetList = [photo(3), video(2)];
      await runOnce();

      policy = const BackupPolicy();
      final later = await runOnce();

      expect((later.uploaded, later.stopReason), (1, null));
      expect(linkedNames(), hasLength(2));
      expect(await status('v2', 'video'), 'done');
    });
  });

  group('the folder', () {
    test('every_run_checks_the_folder_before_anything_is_read', () async {
      library.assetList = [photo(2), photo(1)];

      await runOnce();
      await runOnce();

      expect(folderChecks, 2);
    });

    test(
      'a_blocked_folder_stops_the_run_before_any_staging_or_upload',
      () async {
        library.assetList = [photo(1)];
        verify = () async => const DeviceFolderBlocked('backup-folder-shared');

        final ended = await runOnce();

        expect(ended.stopReason, 'backup-folder-shared');
        expect(library.enumerations, 0);
        expect(server.seen, isEmpty);
        expect(linker.requests, isEmpty);
        expect(stagedFiles(), 0);
        expect(
          (await ledger.run(ended.runId))!.stopReason,
          'backup-folder-shared',
        );
      },
    );

    test('an_unreachable_files_server_ends_the_run_as_such', () async {
      library.assetList = [photo(1)];
      verify = () async => const DeviceFolderLater();

      expect((await runOnce()).stopReason, 'files-unreachable');
      expect(library.enumerations, 0);
    });

    test('a_resumed_run_stops_when_the_folder_was_shared_since', () async {
      library
        ..assetList = [photo(1)]
        ..onOpen = (_) => now = _offline;
      await runOnce();
      library.onOpen = null;
      now = _wifi;
      expect(await status('p1'), 'uploading');
      verify = () async => const DeviceFolderBlocked('backup-folder-shared');

      final resumed = await runOnce();

      expect(resumed.stopReason, 'backup-folder-shared');
      expect(linker.requests, isEmpty);
      expect(
        await status('p1'),
        'uploading',
        reason: 'kept for when it is private again',
      );
      expect(await copiesHeld(), 1);
    });
  });

  group('with the Files side', () {
    late FakeFilesServer files;

    FilesTarget? shared;

    ForegroundRun filesRun({bool sameTarget = false}) {
      if (sameTarget && shared != null) {
        final target = shared!;
        return runner(linkWith: target, verifyWith: target.verifyDeviceFolder);
      }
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
      shared = target;
      return runner(linkWith: target, verifyWith: target.verifyDeviceFolder);
    }

    setUp(() {
      shared = null;
      files = FakeFilesServer();
      for (var n = 1; n <= 3; n++) {
        files.claimed.add(_hashOf(_bytes(n)));
      }
    });

    test('a_run_makes_the_private_folder_and_files_each_photo_in_it', () async {
      library.assetList = [photo(2), photo(1)];

      final ended = await runOnce(with_: filesRun());

      expect((ended.uploaded, ended.stopReason), (2, null));
      final folder = (await ledger.devices()).single.rootFolderId;
      expect(folder, isNotNull);
      expect([
        for (final n in files.nodes.values)
          if (n.kind == 'file' && n.live) n.name,
      ], unorderedEquals(['IMG_2.jpg', 'IMG_1.jpg']));
    });

    test('a_run_stops_when_the_folder_was_shared_since_the_last_one', () async {
      library.assetList = [photo(1)];
      await runOnce(with_: filesRun());
      final folder = (await ledger.devices()).single.rootFolderId!;
      files.grants.add(folder);
      library.assetList = [photo(2), photo(1)];
      library.opened.clear();
      final before = files.seen.where((r) => r.method == 'POST').length;

      final ended = await runOnce(with_: filesRun());

      expect(ended.stopReason, 'backup-folder-shared');
      expect(library.opened, isEmpty, reason: 'nothing is read or copied');
      expect(files.seen.where((r) => r.method == 'POST'), hasLength(before));
      expect(stagedFiles(), 0);
    });

    test(
      'one_target_serving_two_runs_asks_again_at_the_start_of_the_second',
      () async {
        library.assetList = [photo(1)];
        await runOnce(with_: filesRun());
        final folder = (await ledger.devices()).single.rootFolderId!;
        files.grants.add(folder);
        library.assetList = [photo(2), photo(1)];
        library.opened.clear();
        final posts = files.seen.where((r) => r.method == 'POST').length;

        final ended = await runOnce(with_: filesRun(sameTarget: true));

        expect(ended.stopReason, 'backup-folder-shared');
        expect(library.opened, isEmpty);
        expect(files.seen.where((r) => r.method == 'POST'), hasLength(posts));
      },
    );

    test('a_folder_shared_before_the_first_upload_stops_the_run_with_nothing_filed', () async {
      library.assetList = [photo(2), photo(1)];
      final photos = files.addFolder('Photos', parent: files.root.id);
      files.grants.add(photos.id);

      final ended = await runOnce(with_: filesRun());

      expect(ended.stopReason, 'backup-folder-shared');
      expect(ended.uploaded, 0);
      expect(files.nodes.values.where((n) => n.kind == 'file'), isEmpty);
      expect(await status('p2'), anyOf('uploading', 'linking'));
    });
  });

  group('waits and failures', () {
    test('a_full_store_stops_the_run_with_storage_full', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      linker.answers.add(const LinkStorageFull(StorageScope.household));

      final ended = await runOnce(with_: runner(stagedAhead: 1));

      expect(ended.stopReason, 'storage-full');
      expect(ended.uploaded, 0);
      expect(linker.requests, hasLength(1));
      expect(ended.storageFull!.scope, StorageScope.household);
      expect(ended.storageFull!.recheckAfter, const Duration(hours: 6));
    });

    test('the_files_sides_own_recheck_time_is_kept', () async {
      library.assetList = [photo(1)];
      linker.answers.add(
        const LinkStorageFull(
          StorageScope.account,
          recheckAfter: Duration(hours: 1),
        ),
      );

      final ended = await runOnce();

      expect(ended.storageFull!.scope, StorageScope.account);
      expect(ended.storageFull!.recheckAfter, const Duration(hours: 1));
    });

    test(
      'an_item_too_large_for_the_server_is_skipped_and_the_run_goes_on',
      () async {
        library.assetList = [photo(2), photo(1)];
        server.failCreation(
          'key-1',
          413,
          'urn:stube:problem:core:payload-too-large',
        );

        final ended = await runOnce(with_: runner(stagedAhead: 1));

        expect((ended.skipped, ended.uploaded, ended.stopReason), (1, 1, null));
      },
    );

    test('a_retry_after_parks_one_item_while_the_others_go_on', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [photo(3), photo(2), photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));

      final ended = await runOnce();

      expect(ended.uploaded, 3);
      expect(linkedNames(), [
        'IMG_3.jpg',
        'IMG_2.jpg',
        'IMG_1.jpg',
        'IMG_3.jpg',
      ]);
      expect(sleeps, isNotEmpty);
      expect(sleeps.first, lessThanOrEqualTo(const Duration(seconds: 30)));
    });

    test('an_item_that_keeps_failing_to_go_is_left_for_the_next_run', () async {
      library.assetList = [photo(1)];
      linker.answers.addAll(List.filled(10, const LinkLater()));

      final ended = await runOnce(with_: runner(maxWaits: 2));

      expect(linker.requests, hasLength(3));
      expect((ended.uploaded, ended.stopReason), (0, null));
      expect(await status('p1'), anyOf('uploading', 'linking'));
    });

    test('a_server_that_keeps_asking_to_wait_is_waited_for', () async {
      library.assetList = [photo(1)];
      linker.answers.addAll(
        List.filled(10, const LinkLater(wait: Duration(seconds: 5))),
      );

      final ended = await runOnce();

      expect((ended.uploaded, ended.stopReason), (1, null));
      expect(sleeps, List.filled(10, const Duration(seconds: 5)));
    });

    test('a_server_busy_for_too_long_ends_the_run_saying_so', () async {
      library.assetList = [photo(2), photo(1)];
      for (final n in [1, 2]) {
        linker.replies['IMG_$n.jpg'] = const LinkLater(
          wait: Duration(seconds: 30),
        );
      }
      final started = clock;

      final ended = await runOnce();

      expect((ended.uploaded, ended.stopReason), (0, 'server-busy'));
      expect(
        clock.difference(started),
        lessThanOrEqualTo(const Duration(minutes: 10)),
      );
      expect(
        clock.difference(started),
        greaterThan(const Duration(minutes: 8)),
      );
      expect(ended.retryNotBefore, isNotNull);
      expect(await ledger.uploadQueue('dev-1'), hasLength(2));
    });

    test('each_item_that_goes_starts_the_waiting_over', () async {
      library.assetList = [for (var n = 4; n >= 1; n--) photo(n)];
      for (var n = 0; n < 4; n++) {
        linker.answers.add(const LinkLater(wait: Duration(minutes: 2)));
        linker.answers.add(const LinkLater(wait: Duration(minutes: 2)));
        linker.answers.add(
          Linked(fileId: 'stube:files:file:$n', fileName: 'IMG.jpg'),
        );
      }

      final ended = await runOnce(with_: runner(stagedAhead: 1));

      expect((ended.uploaded, ended.stopReason), (4, null));
    });

    test('a_long_upload_between_waits_is_not_time_spent_waiting', () async {
      library.assetList = [photo(1)];
      linker.answers.addAll(
        List.filled(2, const LinkLater(wait: Duration(seconds: 5))),
      );
      linker.onLink = (started) {
        if (started == 2) clock = clock.add(const Duration(minutes: 11));
      };

      final ended = await runOnce();

      expect((ended.uploaded, ended.stopReason), (1, null));
    });

    test('a_busy_folder_check_is_waited_for', () async {
      library.assetList = [photo(1)];
      var checks = 0;

      final ended = await runOnce(
        with_: runner(
          verifyWith: () async => ++checks < 3
              ? const DeviceFolderLater(wait: Duration(seconds: 5))
              : const DeviceFolderDone(),
        ),
      );

      expect((ended.uploaded, ended.stopReason), (1, null));
      expect(sleeps, List.filled(2, const Duration(seconds: 5)));
    });

    test('a_folder_check_busy_for_too_long_says_so', () async {
      library.assetList = [photo(1)];
      final started = clock;

      final ended = await runOnce(
        with_: runner(
          verifyWith: () async =>
              const DeviceFolderLater(wait: Duration(seconds: 30)),
        ),
      );

      expect(ended.stopReason, 'server-busy');
      expect(clock.difference(started), const Duration(minutes: 10));
      expect(library.opened, isEmpty);
    });

    test('a_long_wait_on_the_folder_check_is_not_slept_through', () async {
      library.assetList = [photo(1)];

      final ended = await runOnce(
        with_: runner(
          verifyWith: () async =>
              const DeviceFolderLater(wait: Duration(hours: 1)),
        ),
      );

      expect(ended.stopReason, 'server-busy');
      expect(sleeps, isEmpty);
    });

    test('a_cancel_ends_the_wait_for_the_folder_check', () async {
      library.assetList = [photo(1)];
      final cancel = Completer<void>();
      onSleep = cancel.complete;

      final ended = await runOnce(
        with_: runner(
          verifyWith: () async =>
              const DeviceFolderLater(wait: Duration(seconds: 30)),
        ),
        cancel: cancel.future,
      );

      expect(ended.stopReason, 'cancelled');
    });

    test('a_cancel_ends_the_wait_for_a_busy_server', () async {
      library.assetList = [photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));
      final cancel = Completer<void>();
      onSleep = cancel.complete;

      final ended = await runOnce(cancel: cancel.future);

      expect((ended.uploaded, ended.stopReason), (0, 'cancelled'));
      expect(linker.requests, hasLength(1));
    });

    test(
      'a_long_retry_after_is_not_slept_through_and_its_deadline_is_reported',
      () async {
        library.assetList = [photo(2), photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
        final started = clock;

        final ended = await runOnce();

        expect(
          sleeps,
          isEmpty,
          reason: 'a foreground run does not idle for an hour',
        );
        expect(ended.uploaded, 1, reason: 'the other item went on');
        expect(ended.retryNotBefore, started.add(const Duration(hours: 1)));
        expect(
          linker.requests,
          hasLength(2),
          reason: 'the parked item is not asked again',
        );
        expect(await ledger.uploadQueue('dev-1'), hasLength(1));
      },
    );

    test('a_run_without_a_wait_left_reports_no_deadline', () async {
      library.assetList = [photo(1)];

      expect((await runOnce()).retryNotBefore, isNull);
    });

    test('a_failing_item_counts_and_the_run_goes_on', () async {
      library.assetList = [photo(2), photo(1)];
      library.failOpen = {'p2'};

      final ended = await runOnce();

      expect((ended.uploaded, ended.stopReason), (1, null));
      expect((await ledger.asset(key('p2')))!.attempts, 1);
    });
  });

  group('across restarts', () {
    late DateTime start;

    setUp(() {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular; // one transfer at a time keeps the order exact
      start = clock;
    });

    test(
      'a_short_wait_cut_off_by_a_cancel_is_kept_and_not_sent_early',
      () async {
        library.assetList = [photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));
        final cancel = Completer<void>();
        onSleep = cancel.complete;

        final first = await runOnce(cancel: cancel.future);

        final deadline = start.add(const Duration(seconds: 30));
        expect(first.stopReason, 'cancelled');
        expect(linker.requests, hasLength(1));
        expect(await deadlineOf('p1'), deadline);

        // Restarted one millisecond before the time: it waits for that millisecond and is
        // stopped there, having sent nothing.
        await restart();
        clock = deadline.subtract(const Duration(milliseconds: 1));
        sleeps.clear();
        final stop = Completer<void>();
        onSleep = stop.complete;
        final second = await runOnce(cancel: stop.future);
        expect(second.stopReason, 'cancelled');
        expect(sleeps, [const Duration(milliseconds: 1)]);
        expect(
          linker.requests,
          hasLength(1),
          reason: 'nothing before the deadline',
        );
        expect(await deadlineOf('p1'), deadline, reason: 'kept as it was');

        // Restarted at the time: sent at once, with no wait.
        await restart();
        clock = deadline;
        sleeps.clear();
        onSleep = null;
        final third = await runOnce();
        expect((third.uploaded, third.stopReason), (1, null));
        expect(sleeps, isEmpty);
        expect(linker.requests, hasLength(2));
        expect(await deadlineOf('p1'), isNull);
      },
    );

    test(
      'a_long_wait_survives_a_restart_while_the_other_items_go_on',
      () async {
        library.assetList = [photo(2), photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
        final first = await runOnce();
        final deadline = start.add(const Duration(hours: 1));
        expect((first.uploaded, first.retryNotBefore), (1, deadline));
        expect(linkedNames(), ['IMG_2.jpg', 'IMG_1.jpg']);

        await restart();
        clock = start.add(const Duration(minutes: 10));
        library.assetList = [photo(3), photo(2), photo(1)];
        final second = await runOnce();

        expect(second.uploaded, 1, reason: 'the new photo');
        expect(linkedNames().skip(2), [
          'IMG_3.jpg',
        ], reason: 'the waiting one is not sent');
        expect(second.retryNotBefore, deadline);
        expect(await status('p2'), anyOf('uploading', 'linking'));
        expect(await deadlineOf('p2'), deadline);

        await restart();
        clock = deadline.subtract(const Duration(milliseconds: 1));
        // A millisecond early the run waits for it and is stopped there, having sent nothing.
        final stop = Completer<void>();
        onSleep = stop.complete;
        sleeps.clear();
        final before = await runOnce(cancel: stop.future);
        expect(before.uploaded, 0);
        expect(sleeps, [const Duration(milliseconds: 1)]);
        expect(linker.requests, hasLength(3));
        expect(await deadlineOf('p2'), deadline);
        onSleep = null;

        await restart();
        clock = deadline;
        final atTheTime = await runOnce();
        expect(atTheTime.uploaded, 1);
        expect(linkedNames().last, 'IMG_2.jpg');
        expect(atTheTime.retryNotBefore, isNull);
      },
    );

    test('an_edited_item_is_a_new_generation_and_does_not_wait', () async {
      library.assetList = [photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
      await runOnce();
      expect(await deadlineOf('p1'), isNotNull);

      await restart();
      clock = start.add(const Duration(minutes: 1));
      library.assetList = [
        photo(1, modified: _t0.add(const Duration(days: 99))),
      ];
      final ended = await runOnce();

      expect((ended.uploaded, ended.retryNotBefore), (1, null));
      expect(linker.requests, hasLength(2));
      expect(await deadlineOf('p1'), isNull);
    });

    test(
      'a_wait_is_kept_when_the_run_is_cancelled_before_it_can_send_again',
      () async {
        library.assetList = [photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
        await runOnce();
        await restart();

        final ended = await runOnce(cancel: Future<void>.value());

        expect(ended.stopReason, 'cancelled');
        expect(linker.requests, hasLength(1));
        expect(await deadlineOf('p1'), start.add(const Duration(hours: 1)));
      },
    );

    test('a_full_store_pauses_scheduled_runs_until_its_recheck_time', () async {
      library.assetList = [photo(1)];
      linker.answers.add(const LinkStorageFull(StorageScope.household));
      final first = await runOnce(origin: RunOrigin.scheduled);
      expect(first.stopReason, 'storage-full');
      final recheck = start.add(const Duration(hours: 6));
      final pause = (await ledger.storagePause('dev-1'))!;
      expect((pause.scope, pause.recheckAt), (StorageScope.household, recheck));

      await restart();
      clock = recheck.subtract(const Duration(milliseconds: 1));
      final checks = folderChecks;
      final scans = library.enumerations;
      final held = await runOnce(origin: RunOrigin.scheduled);

      expect(held.stopReason, 'storage-full');
      expect(held.storageFull!.scope, StorageScope.household);
      expect(held.storageFull!.recheckAfter, const Duration(milliseconds: 1));
      expect(folderChecks, checks, reason: 'Files is not asked');
      expect(library.enumerations, scans);
      expect(linker.requests, hasLength(1));
      expect(await ledger.storagePause('dev-1'), isNotNull);

      await restart();
      clock = recheck;
      final again = await runOnce(origin: RunOrigin.scheduled);
      expect((again.uploaded, again.stopReason), (1, null));
      expect(await ledger.storagePause('dev-1'), isNull);
    });

    test(
      'a_run_the_person_asked_for_tries_again_and_ends_the_pause_when_it_works',
      () async {
        library.assetList = [photo(1)];
        linker.answers.add(const LinkStorageFull(StorageScope.account));
        await runOnce(origin: RunOrigin.scheduled);
        await restart();
        clock = start.add(const Duration(minutes: 5));

        final asked = await runOnce();

        expect((asked.uploaded, asked.stopReason), (1, null));
        expect(await ledger.storagePause('dev-1'), isNull);
      },
    );

    test('a_run_the_person_asked_for_renews_the_pause_when_the_store_is_still_full', () async {
      library.assetList = [photo(1)];
      linker.answers.addAll([
        const LinkStorageFull(StorageScope.account),
        const LinkStorageFull(StorageScope.instance),
      ]);
      await runOnce(origin: RunOrigin.scheduled);
      await restart();
      clock = start.add(const Duration(hours: 1));

      final asked = await runOnce();

      expect(asked.stopReason, 'storage-full');
      expect(asked.storageFull!.scope, StorageScope.instance);
      final pause = (await ledger.storagePause('dev-1'))!;
      expect(pause.scope, StorageScope.instance);
      expect(pause.recheckAt, clock.add(const Duration(hours: 6)));
    });

    test(
      'a_pause_past_its_time_is_forgotten_at_the_start_of_the_next_run',
      () async {
        library.assetList = [photo(1)];
        await ledger.pauseForStorage(
          'dev-1',
          StorageScope.account,
          recheckAt: start.subtract(const Duration(minutes: 1)),
        );

        final ended = await runOnce(origin: RunOrigin.scheduled);

        expect((ended.uploaded, ended.stopReason), (1, null));
        expect(await ledger.storagePause('dev-1'), isNull);
      },
    );

    test('a_paused_run_stops_on_a_cancel_before_it_reads_the_pause', () async {
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.account,
        recheckAt: start.add(const Duration(hours: 1)),
      );

      final ended = await runOnce(
        origin: RunOrigin.scheduled,
        cancel: Future<void>.value(),
      );

      expect(ended.stopReason, 'cancelled');
      expect(ended.storageFull, isNull);
    });
  });

  group('an item queued by an earlier run and the same key staged again', () {
    late DateTime start;

    setUp(() {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      start = clock;
    });

    // The earlier run: p1 sent, its link asked to wait 30 s, the run stopped meanwhile.
    Future<void> leaveAShortWait() async {
      library.assetList = [photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));
      final cancel = Completer<void>();
      onSleep = cancel.complete;
      await runOnce(cancel: cancel.future);
      onSleep = null;
      await restart();
      sleeps.clear();
    }

    final edited = _t0.add(const Duration(days: 99));

    test('the_old_item_is_not_sent_again_for_the_replacement', () async {
      await leaveAShortWait();
      clock = start.add(const Duration(seconds: 10));
      library.assetList = [photo(1, modified: edited)];

      final ended = await runOnce();

      expect(ended.uploaded, 1, reason: 'once, not once for each queued item');
      expect(linker.requests, hasLength(2), reason: 'one link in each run');
      expect(sleeps, isEmpty, reason: 'the old 20 s wait is nobody\'s now');
      expect(await status('p1'), 'done');
      expect(await deadlineOf('p1'), isNull);
    });

    test(
      'the_old_waits_time_does_not_release_a_replacement_that_must_wait_longer',
      () async {
        await leaveAShortWait();
        clock = start.add(const Duration(seconds: 10));
        library.assetList = [photo(1, modified: edited)];
        // The replacement's first link is told to wait a minute.
        linker.answers.add(const LinkLater(wait: Duration(minutes: 1)));
        final at = clock;

        final ended = await runOnce();

        final deadline = at.add(const Duration(minutes: 1));
        expect(ended.uploaded, 1);
        expect(sleeps, [const Duration(minutes: 1)]);
        expect(
          linker.times.skip(1),
          [at, deadline],
          reason:
              'the second link of the replacement waited for its own deadline, '
              'not the old 30 s one',
        );
        expect(linker.requests, hasLength(3));
      },
    );

    test('a_wait_that_the_ledger_refuses_parks_nothing', () async {
      library.assetList = [photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));
      var edit = false;
      linker.onLink = (_) => edit = true;
      final inner = clockOverride;
      clockOverride = () {
        // The edit is scanned between the pipeline's answer and the run's write of the wait.
        if (edit) {
          edit = false;
          unawaited(
            ledger.recordScan('dev-1', [
              ScannedResource(
                localId: 'p1',
                resource: 'photo',
                modifiedAt: edited,
              ),
            ]),
          );
        }
        return inner?.call() ?? clock;
      };

      final ended = await runOnce();

      expect(
        sleeps,
        isEmpty,
        reason: 'nothing is parked for a row that is gone',
      );
      expect(ended.retryNotBefore, isNull);
      expect(linker.requests, hasLength(1));
      expect(await deadlineOf('p1'), isNull);
    });
  });

  group('a full store and the items still in flight', () {
    late DateTime start;

    setUp(() {
      start = clock;
    });

    Future<void> untilPausedAt(DateTime at) async {
      final waited = Stopwatch()..start();
      while (waited.elapsed < const Duration(seconds: 20)) {
        final pause = await ledger.storagePause('dev-1');
        if (pause != null && pause.recheckAt == at) return;
        await Future<void>.delayed(Duration.zero);
      }
      fail('the pause was never written');
    }

    test('a_sibling_that_finishes_after_a_507_does_not_end_the_renewed_pause', () async {
      library.assetList = [photo(2), photo(1)];
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.account,
        recheckAt: start.add(const Duration(hours: 1)),
      );
      // The order is explicit, not a race between two workers: the newest
      // (IMG_2) is answered 507 only once the sibling (IMG_1) is at the linker
      // and held there, and the sibling is released only once the renewed
      // pause has been observed in the ledger.
      final siblingAtLinker = Completer<void>();
      final releaseSibling = Completer<void>();
      linker.replies['IMG_2.jpg'] = const LinkStorageFull(
        StorageScope.household,
      );
      linker.hold = (r) {
        if (r.name == 'IMG_1.jpg') {
          if (!siblingAtLinker.isCompleted) siblingAtLinker.complete();
          return releaseSibling.future;
        }
        return r.name == 'IMG_2.jpg' ? siblingAtLinker.future : null;
      };
      addTearDown(() {
        // A failed expectation never leaves a held request behind.
        if (!releaseSibling.isCompleted) releaseSibling.complete();
      });

      final running =
          runOnce(); // asked for by the person: tries the paused store
      await untilPausedAt(start.add(const Duration(hours: 6)));
      expect(
        siblingAtLinker.isCompleted,
        isTrue,
        reason: 'the sibling was at the linker when the 507 was answered',
      );
      releaseSibling.complete();
      final ended = await running;

      expect(ended.stopReason, 'storage-full');
      expect(ended.uploaded, 1, reason: 'the sibling did finish');
      final pause = (await ledger.storagePause('dev-1'))!;
      expect(
        (pause.scope, pause.recheckAt),
        (StorageScope.household, start.add(const Duration(hours: 6))),
      );
    });

    test('a_sibling_that_finishes_before_a_507_clears_the_old_pause_and_the_507_sets_the_new', () async {
      library.assetList = [photo(2), photo(1)];
      await ledger.pauseForStorage(
        'dev-1',
        StorageScope.account,
        recheckAt: start.add(const Duration(hours: 1)),
      );
      final release = Completer<void>();
      // The newest, p2, is answered 507 only once p1 has made the old pause end.
      linker.replies['IMG_2.jpg'] = const LinkStorageFull(
        StorageScope.household,
      );
      linker.hold = (r) => r.name == 'IMG_2.jpg' ? release.future : null;

      final running = runOnce();
      for (var i = 0; i < 2000; i++) {
        if (await ledger.storagePause('dev-1') == null) break;
        await Future<void>.delayed(Duration.zero);
      }
      expect(
        await ledger.storagePause('dev-1'),
        isNull,
        reason: 'p1 went through',
      );
      release.complete();
      final ended = await running;

      expect(ended.stopReason, 'storage-full');
      final pause = (await ledger.storagePause('dev-1'))!;
      expect(
        (pause.scope, pause.recheckAt),
        (StorageScope.household, start.add(const Duration(hours: 6))),
      );
    });

    test(
      'a_second_507_that_asks_for_less_does_not_shorten_the_pause',
      () async {
        library.assetList = [photo(2), photo(1)];
        linker.answers.addAll([
          const LinkStorageFull(StorageScope.household),
          const LinkStorageFull(
            StorageScope.account,
            recheckAfter: Duration(hours: 1),
          ),
        ]);

        final ended = await runOnce();

        expect(ended.stopReason, 'storage-full');
        expect(ended.storageFull!.scope, StorageScope.household);
        final pause = (await ledger.storagePause('dev-1'))!;
        expect(
          (pause.scope, pause.recheckAt),
          (StorageScope.household, start.add(const Duration(hours: 6))),
        );
      },
    );
  });

  group('presence checks', () {
    bool isCheck(Seen r) => r.path == '/api/v1/blobs/check';
    bool isCreation(Seen r) =>
        r.method == 'POST' && r.path.endsWith('/uploads');
    List<Seen> checks() => server.seen.where(isCheck).toList();
    List<Seen> creations() => server.seen.where(isCreation).toList();
    List<String> asked(Seen r) =>
        ((jsonDecode(utf8.decode(r.body)) as Map)['hashes'] as List).cast();
    String hashOfAsset(int n) => _hashOf(_bytes(n));

    // The Files side as the server would have it: a link is refused as a lost claim until
    // the content really is stored for the account, and a link then stores it for good.
    BackupLinker truthful({bool lapse = false}) =>
        _Truthful(server, lapse: lapse);

    http.StreamedResponse problem(
      int status,
      String type, {
      Map<String, String> headers = const {},
    }) => http.StreamedResponse(
      Stream.value(
        utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
      ),
      status,
      headers: {'content-type': 'application/problem+json', ...headers},
    );

    test(
      'one_request_asks_for_every_item_that_is_ready_newest_first',
      () async {
        library.assetList = [for (var n = 6; n >= 1; n--) photo(n)];

        final ended = await runOnce(with_: runner(stagedAhead: 6));

        expect(ended.uploaded, 6);
        expect(checks(), hasLength(1), reason: 'no check of an item\'s own');
        expect(asked(checks().single), [
          for (var n = 6; n >= 1; n--) hashOfAsset(n),
        ]);
        expect(creations(), hasLength(6));
      },
    );

    test('an_item_the_server_holds_is_linked_without_any_upload', () async {
      library.assetList = [for (var n = 4; n >= 1; n--) photo(n)];
      server.present.addAll({hashOfAsset(4), hashOfAsset(2)});

      final ended = await runOnce(with_: runner(stagedAhead: 4));

      expect((ended.uploaded, ended.stopReason), (4, null));
      expect(checks(), hasLength(1));
      expect(
        creations(),
        hasLength(2),
        reason: 'only the two that were missing',
      );
      expect(server.requests('PATCH'), isNotEmpty);
      for (final id in ['p1', 'p2', 'p3', 'p4']) {
        expect(await status(id), 'done');
      }
      expect(linker.requests, hasLength(4));
    });

    test('items_with_the_same_content_are_in_a_batch_once', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular; // one after the other, so the order is exact
      library
        ..assetList = [photo(3), photo(2), photo(1)]
        ..sameContentAs['p3'] = 1;

      final ended = await runOnce(
        with_: runner(stagedAhead: 3, linkWith: truthful()),
      );

      expect(ended.uploaded, 3);
      expect(asked(checks().first), [hashOfAsset(1), hashOfAsset(2)]);
      expect(
        creations(),
        hasLength(2),
        reason:
            'the duplicate is found stored by its own check, not sent again',
      );
    });

    test(
      'a_small_ready_batch_goes_at_once_and_later_items_get_their_own',
      () async {
        library.assetList = [for (var n = 6; n >= 1; n--) photo(n)];

        final ended = await runOnce(with_: runner(stagedAhead: 2));

        expect(ended.uploaded, 6);
        final all = [for (final r in checks()) ...asked(r)];
        expect(all.toSet(), hasLength(6));
        expect(
          all,
          hasLength(6),
          reason: 'each hash is asked once, never again',
        );
        expect(checks().first, isNotNull);
        expect(
          asked(checks().first),
          hasLength(lessThanOrEqualTo(2)),
          reason: 'the first batch is what was ready, not a wait to fill it',
        );
        expect(checks().length, greaterThan(1));
      },
    );

    test(
      'a_batch_is_cut_at_the_limit_newest_first_and_the_rest_follows',
      () async {
        library.assetList = [for (var n = 7; n >= 1; n--) photo(n)];
        server.present.addAll([for (var n = 1; n <= 7; n++) hashOfAsset(n)]);

        final ended = await runOnce(
          with_: runner(stagedAhead: 7, presenceBatchLimit: 3),
        );

        expect(ended.uploaded, 7);
        expect(
          [for (final r in checks()) asked(r)],
          [
            [for (var n = 7; n >= 5; n--) hashOfAsset(n)],
            [for (var n = 4; n >= 2; n--) hashOfAsset(n)],
            [hashOfAsset(1)],
          ],
        );
        expect(creations(), isEmpty);
      },
    );

    test('the_limit_is_the_servers_thousand_and_no_more', () {
      expect(maxPresenceHashes, 1000);
      expect(
        () => ForegroundRun(
          ledger: ledger,
          deviceId: 'dev-1',
          source: library,
          copies: copies,
          pipeline: pipelineOver(linker),
          verifyFolder: verify,
          policy: policy,
          conditions: () async => now,
          lockFile: lockFile,
          freeBytes: () async => 1 << 30,
          presenceBatchLimit: 1001,
        ),
        throwsArgumentError,
      );
    });

    test('an_item_the_policy_holds_back_is_not_asked_about', () async {
      library
        ..assetList = [video(2)]
        ..onOpen = (_) => now = _offline;
      await runOnce();
      library.onOpen = null;
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [photo(3), video(2), photo(1)];
      server.seen.clear();

      await runOnce();

      final all = [for (final r in checks()) ...asked(r)];
      expect(all, unorderedEquals([hashOfAsset(3), hashOfAsset(1)]));
      expect(all, isNot(contains(hashOfAsset(2))));
    });

    test('an_item_waiting_for_its_deadline_is_not_asked_about', () async {
      library.assetList = [photo(2), photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
      await runOnce();
      final parked = (await ledger.uploadQueue('dev-1')).single;
      server.seen.clear();

      await runOnce();

      final all = [for (final r in checks()) ...asked(r)];
      expect(all, isEmpty, reason: 'the parked item ${parked.localId} waits');
      expect(creations(), isEmpty);
    });

    test(
      'a_denied_check_ends_the_run_as_access_denied_with_nothing_sent',
      () async {
        library.assetList = [photo(2), photo(1)];
        server.intercept = (r) =>
            isCheck(r) ? problem(403, 'urn:stube:problem:forbidden') : null;

        final ended = await runOnce(with_: runner(stagedAhead: 2));

        expect(ended.stopReason, 'access-denied');
        expect(checks(), hasLength(1));
        expect(creations(), isEmpty);
        expect(linker.requests, isEmpty);
        expect(await status('p2'), 'uploading');
      },
    );

    test('a_signed_out_account_ends_the_run_on_the_check', () async {
      sessionIs = UploadSession.signedOut;
      library.assetList = [photo(2), photo(1)];
      server.intercept = (r) =>
          isCheck(r) ? problem(401, 'urn:stube:problem:unauthenticated') : null;

      final ended = await runOnce(with_: runner(stagedAhead: 2));

      expect(ended.stopReason, 'sign-in-required');
      expect(checks(), hasLength(1));
      expect(creations(), isEmpty);
    });

    test(
      'a_refused_check_does_not_end_a_run_with_a_transfer_under_way',
      () async {
        library.assetList = [photo(2), photo(1)];
        final gate = Completer<void>();
        linker.hold = (request) =>
            request.name == 'IMG_2.jpg' ? gate.future : null;
        var asked = 0;
        server.intercept = (r) {
          if (!isCheck(r) || ++asked != 2) return null;
          // The first item's transfer is still under way when this is refused.
          Timer(const Duration(milliseconds: 100), gate.complete);
          return problem(
            429,
            'urn:stube:problem:rate-limited',
            headers: {'retry-after': '60'},
          );
        };

        final ended = await runOnce(
          with_: runner(
            presenceBatchLimit: 1,
            maxServerWait: const Duration(seconds: 30),
          ),
        );

        expect((ended.uploaded, ended.stopReason), (2, null));
      },
    );

    test('a_refused_batch_waits_until_one_time', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      clockOverride = () =>
          clock = clock.add(const Duration(milliseconds: 100));
      final cancel = Completer<void>();
      onSleep = cancel.complete;
      server.intercept = (r) => isCheck(r)
          ? problem(
              429,
              'urn:stube:problem:rate-limited',
              headers: {'retry-after': '30'},
            )
          : null;

      await runOnce(with_: runner(stagedAhead: 3), cancel: cancel.future);

      expect({
        for (final id in ['p1', 'p2', 'p3']) await deadlineOf(id),
      }, hasLength(1));
    });

    test('a_refused_check_leaves_later_checks_batched', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      var refused = false;
      server.intercept = (r) {
        if (!isCheck(r) || refused) return null;
        refused = true;
        return problem(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '2'},
        );
      };

      final ended = await runOnce(with_: runner(stagedAhead: 3));

      expect(ended.uploaded, 3);
      expect([for (final r in checks()) asked(r).length], [3, 3]);
    });

    test('a_retry_after_on_the_check_parks_every_item_of_the_batch_across_a_restart', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      server.intercept = (r) => isCheck(r)
          ? problem(
              429,
              'urn:stube:problem:rate-limited',
              headers: {'retry-after': '3600'},
            )
          : null;
      final start = clock;
      final deadline = start.add(const Duration(hours: 1));

      final first = await runOnce(with_: runner(stagedAhead: 3));

      expect(first.uploaded, 0);
      expect(first.retryNotBefore, deadline);
      expect(first.stopReason, 'server-busy');
      expect(checks(), hasLength(1));
      expect(creations(), isEmpty);
      for (final id in ['p1', 'p2', 'p3']) {
        expect(await deadlineOf(id), deadline, reason: id);
      }

      // Before the deadline, after a restart: nothing is asked or sent.
      server.intercept = null;
      await restart();
      clock = deadline.subtract(const Duration(minutes: 3));
      server.seen.clear();
      final early = await runOnce();
      expect(early.uploaded, 0);
      expect(server.seen, isEmpty);

      // At the deadline: one request for all three, and they go.
      clock = deadline;
      final due = await runOnce();
      expect(due.uploaded, 3);
      expect(checks(), hasLength(1));
      expect(asked(checks().single), hasLength(3));
    });

    test('a_failed_batch_leaves_every_item_to_ask_for_itself', () async {
      library.assetList = [for (var n = 4; n >= 1; n--) photo(n)];
      var failed = false;
      server.intercept = (r) {
        if (isCheck(r) && !failed) {
          failed = true;
          return problem(500, 'urn:stube:problem:internal');
        }
        return null;
      };

      final ended = await runOnce(with_: runner(stagedAhead: 4));

      expect(ended.uploaded, 4);
      expect(
        checks(),
        hasLength(5),
        reason: 'the batch, then one for each item',
      );
      expect([for (final r in checks().skip(1)) asked(r).length], [1, 1, 1, 1]);
    });

    test(
      'an_answer_for_replaced_content_is_not_applied_to_the_replacement',
      () async {
        library.assetList = [photo(1)];
        server.present.add(hashOfAsset(1));
        var edited = false;
        server.intercept = (r) async {
          if (isCheck(r) && !edited) {
            edited = true;
            // The photo is edited while the answer is on its way.
            await ledger.recordScan('dev-1', [
              ScannedResource(
                localId: 'p1',
                resource: 'photo',
                modifiedAt: _t0.add(const Duration(days: 99)),
              ),
            ]);
          }
          return null;
        };

        final stale = await runOnce();

        expect(
          stale.uploaded,
          0,
          reason: 'the old content is not linked as present',
        );
        expect(linker.requests, isEmpty);

        // The next run stages the new content, which is asked about under its own hash.
        library
          ..assetList = [photo(1, modified: _t0.add(const Duration(days: 99)))]
          ..sameContentAs['p1'] = 9;
        server.intercept = null;
        server.seen.clear();

        final next = await runOnce();

        expect(next.uploaded, 1);
        expect(asked(checks().single), [hashOfAsset(9)]);
        expect(creations(), hasLength(1), reason: 'sent, not taken as present');
        expect(linker.requests, hasLength(1));
      },
    );

    test('an_old_answer_is_asked_for_again', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [for (var n = 4; n >= 1; n--) photo(n)];
      linker.onLink = (_) => clock = clock.add(const Duration(minutes: 11));

      final ended = await runOnce(
        with_: runner(
          stagedAhead: 4,
          presenceMaxAge: const Duration(minutes: 10),
        ),
      );

      expect(ended.uploaded, 4);
      final counts = <String, int>{};
      for (final r in checks()) {
        for (final h in asked(r)) {
          counts[h] = (counts[h] ?? 0) + 1;
        }
      }
      expect(checks().length, greaterThan(1));
      expect(counts[hashOfAsset(1)], greaterThan(1));
    });

    test('a_claim_about_to_lapse_is_not_taken_on_the_batch_answer', () async {
      library.assetList = [photo(1)];
      server.present.add(hashOfAsset(1));

      // The fake server's claim lapses in 2030; a run that trusts answers for 10 000 days
      // sees that as too close.
      final ended = await runOnce(
        with_: runner(presenceMaxAge: const Duration(days: 10000)),
      );

      expect(ended.uploaded, 1);
      expect(checks(), hasLength(2), reason: 'the batch, then the item\'s own');
      expect(creations(), isEmpty);
    });

    group('an answer that turned out wrong', () {
      setUp(() {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        now = _cellular; // one transfer at a time: the items go one after the other
      });

      test(
        'a_lost_claim_is_asked_about_again_and_the_content_is_sent',
        () async {
          library.assetList = [photo(1)];
          final h = hashOfAsset(1);
          server.present.add(h);
          // The claim lapses between the batch answer and the link.
          final linker = truthful(lapse: true);

          final ended = await runOnce(with_: runner(linkWith: linker));

          expect(
            (ended.uploaded, ended.failed, ended.stopReason),
            (1, 0, null),
          );
          expect(await status('p1'), 'done');
          expect(
            checks().length,
            2,
            reason: 'the stale positive is not used twice',
          );
          expect(
            creations(),
            hasLength(1),
            reason: 'sent once the check said absent',
          );
        },
      );

      test(
        'a_sibling_with_the_same_content_does_not_reuse_the_lost_claim',
        () async {
          library
            ..assetList = [photo(2), photo(1)]
            ..sameContentAs['p2'] = 1;
          final h = hashOfAsset(1);
          server.present.add(h);
          final linker = truthful(lapse: true);

          final ended = await runOnce(with_: runner(linkWith: linker));

          expect(
            (ended.uploaded, ended.failed, ended.stopReason),
            (2, 0, null),
          );
          expect(await status('p1'), 'done');
          expect(await status('p2'), 'done');
          expect(
            creations(),
            hasLength(1),
            reason: 'stored once, linked twice',
          );
          expect(
            [for (final r in checks()) asked(r)],
            everyElement([h]),
            reason: 'one hash, whichever batch asks',
          );
          expect(checks().length, greaterThan(1));
        },
      );

      test('a_positive_the_link_confirmed_serves_the_sibling_with_the_same_content', () async {
        library
          ..assetList = [photo(2), photo(1)]
          ..sameContentAs['p2'] = 1;
        server.present.add(hashOfAsset(1));

        final ended = await runOnce(with_: runner(linkWith: truthful()));

        expect((ended.uploaded, ended.failed), (2, 0));
        expect(checks(), hasLength(1), reason: 'one batch, no second look');
        expect(creations(), isEmpty);
      });

      test(
        'an_absence_is_not_used_for_a_later_item_once_the_content_is_stored',
        () async {
          library
            ..assetList = [photo(2), photo(1)]
            ..sameContentAs['p2'] = 1;
          // Absent for both when the batch asks; stored by the first one's upload.
          final linker = truthful();

          final ended = await runOnce(with_: runner(linkWith: linker));

          expect((ended.uploaded, ended.failed), (2, 0));
          expect(
            creations(),
            hasLength(1),
            reason: 'the second is a duplicate, not sent again',
          );
          expect(await status('p1'), 'done');
          expect(await status('p2'), 'done');
        },
      );
    });

    test('a_later_run_does_not_reuse_an_earlier_answer', () async {
      library.assetList = [photo(1)];
      final cancel = Completer<void>();
      server.intercept = (r) async {
        if (isCreation(r) && !cancel.isCompleted) {
          cancel.complete();
          await Future<void>.delayed(const Duration(milliseconds: 50));
        }
        return null;
      };
      final earlier = await runOnce(cancel: cancel.future);
      expect(earlier.stopReason, 'cancelled');
      expect(
        checks(),
        hasLength(1),
        reason: 'the earlier run was told: absent',
      );
      // Another device of the account stored it meanwhile.
      server.intercept = null;
      server.present.add(hashOfAsset(1));
      server.seen.clear();

      final later = await runOnce();

      expect(later.uploaded, 1);
      expect(checks(), hasLength(1), reason: 'asked anew');
      expect(creations(), isEmpty, reason: 'and told: present');
    });

    test(
      'a_cancel_while_the_batch_is_in_flight_stops_with_nothing_sent',
      () async {
        library.assetList = [photo(2), photo(1)];
        final cancel = Completer<void>();
        final reached = Completer<void>();
        server.intercept = (r) async {
          if (isCheck(r)) {
            reached.complete();
            await Completer<void>().future.timeout(
              const Duration(seconds: 5),
              onTimeout: () {},
            );
          }
          return null;
        };
        final running = runOnce(
          with_: runner(stagedAhead: 2),
          cancel: cancel.future,
        );
        await reached.future;
        cancel.complete();

        final ended = await running;

        expect(ended.stopReason, 'cancelled');
        expect(creations(), isEmpty);
        expect(linker.requests, isEmpty);
        expect(await status('p2'), 'uploading');
      },
    );

    test(
      'an_account_switch_while_the_batch_is_in_flight_stops_the_run',
      () async {
        library.assetList = [photo(2), photo(1)];
        final switched = Completer<void>();
        final reached = Completer<void>();
        server.intercept = (r) async {
          if (isCheck(r)) {
            reached.complete();
            await Completer<void>().future.timeout(
              const Duration(seconds: 5),
              onTimeout: () {},
            );
          }
          return null;
        };
        final running = runOnce(
          with_: runner(stagedAhead: 2),
          accountSwitched: switched.future,
        );
        await reached.future;
        switched.complete();

        final ended = await running;

        expect(ended.stopReason, 'account-switched');
        expect(creations(), isEmpty);
        expect(linker.requests, isEmpty);
      },
    );
  });

  group('orphans in the staging directory', () {
    var counter = 0;

    // A copy a dead run left: named as `stageResource` names it, last written [age] ago.
    File orphan(Directory in_, {Duration age = const Duration(days: 2)}) {
      final name = (++counter).toRadixString(16).padLeft(16, '0');
      return File('${in_.path}/$name.part')
        ..writeAsStringSync('half a photo')
        ..setLastModifiedSync(clock.subtract(age));
    }

    test('an_old_orphan_is_removed_before_anything_is_staged', () async {
      final old = orphan(staging);
      library.assetList = [photo(1)];
      var seenAtFirstOpen = true;
      library.onOpen = (_) => seenAtFirstOpen = old.existsSync();

      final ended = await runOnce();

      expect(old.existsSync(), isFalse);
      expect(
        seenAtFirstOpen,
        isFalse,
        reason: 'swept before the first original is read',
      );
      expect(ended.uploaded, 1);
    });

    test('live_and_unrelated_entries_stay', () async {
      final young = orphan(staging, age: const Duration(hours: 1));
      final other = File('${staging.path}/notes.txt')
        ..writeAsStringSync('mine');
      final tree = Directory('${staging.path}/${'a' * 16}.part')..createSync();
      final target = File('${dir.path}/outside.txt')..writeAsStringSync('x');
      final link = Link('${staging.path}/${'b' * 16}.part')
        ..createSync(target.path);
      final outsideOld = orphan(dir);
      library.assetList = [photo(1)];

      final ended = await runOnce();

      expect(ended.uploaded, 1);
      for (final kept in [young, other, target, outsideOld]) {
        expect(kept.existsSync(), isTrue, reason: kept.path);
      }
      expect(tree.existsSync(), isTrue);
      expect(link.existsSync(), isTrue);
      expect(target.readAsStringSync(), 'x');
    });

    test(
      'a_copy_an_earlier_run_accepted_survives_the_sweep_and_is_uploaded',
      () async {
        // The earlier run staged p1 and lost the network before it uploaded it, and a
        // copy of another died half written.
        library
          ..assetList = [photo(1)]
          ..onOpen = (_) => now = _offline;
        await runOnce();
        library.onOpen = null;
        now = _wifi;
        expect(await status('p1'), 'uploading');
        expect(await copiesHeld(), 1);
        final dead = orphan(staging);
        final accepted = staging
            .listSync()
            .whereType<File>()
            .where((f) => f.path.endsWith('.staged'))
            .toList();
        // Old by the age rule alone, as after a long stop: only its name protects it.
        for (final f in staging.listSync().whereType<File>()) {
          if (!f.path.endsWith('.part')) {
            f.setLastModifiedSync(clock.subtract(const Duration(days: 9)));
          }
        }
        library.opened.clear();

        final ended = await runOnce();

        expect(dead.existsSync(), isFalse);
        expect(accepted, isNotEmpty);
        expect((ended.uploaded, ended.stopReason), (1, null));
        expect(
          library.opened,
          isEmpty,
          reason: 'the copy was kept, not read again',
        );
        expect(await status('p1'), 'done');
      },
    );

    test('a_run_that_was_interrupted_is_cleaned_up_by_the_next', () async {
      library.assetList = [photo(2), photo(1)];
      final cancel = Completer<void>();
      library.onOpen = (n) {
        if (n == 1) {
          orphan(staging); // the copy that was being written when the app died
          cancel.complete();
        }
      };
      final interrupted = await runOnce(cancel: cancel.future);
      expect(interrupted.stopReason, 'cancelled');
      library.onOpen = null;
      final left = staging
          .listSync()
          .whereType<File>()
          .where((f) => f.path.endsWith('.part'))
          .toList();
      expect(left, hasLength(1));

      final next = await runOnce();

      expect(left.single.existsSync(), isFalse);
      expect(next.stopReason, isNull);
      expect(await status('p1'), 'done');
      expect(await status('p2'), 'done');
    });

    test('a_sweep_that_fails_or_throws_does_not_stop_the_run', () async {
      library.assetList = [photo(1)];

      final failed = await runOnce(
        with_: runner(
          sweepOrphans: (d, {required now}) async =>
              const StagingSweep(failed: 3),
        ),
      );
      expect((failed.uploaded, failed.stopReason), (1, null));

      library.assetList = [photo(2), photo(1)];
      final thrown = await runOnce(
        with_: runner(
          sweepOrphans: (d, {required now}) async =>
              throw const FileSystemException('denied'),
        ),
      );
      expect((thrown.uploaded, thrown.stopReason), (1, null));
    });

    test('a_competing_run_does_not_sweep_and_the_owner_does', () async {
      final old = orphan(staging);
      library.assetList = [photo(1)];
      final held = await BackupRun.tryStart(lockFile);

      final competing = await runner().run(origin: RunOrigin.explicit);

      expect(competing, isA<RunNotStarted>());
      expect(
        old.existsSync(),
        isTrue,
        reason: 'not its lock, not its directory',
      );
      await held!.finish();

      await runOnce();

      expect(old.existsSync(), isFalse);
    });

    test('only_the_runs_own_staging_directory_is_swept', () async {
      final other = Directory('${dir.path}/other-account-staging')
        ..createSync();
      final theirs = orphan(other);
      final mine = orphan(staging);
      library.assetList = [photo(1)];

      await runOnce();

      expect(mine.existsSync(), isFalse);
      expect(theirs.existsSync(), isTrue);
    });

    test('a_staging_directory_that_is_a_link_is_not_entered', () async {
      final real = Directory('${dir.path}/real')..createSync();
      final old = orphan(real);
      final linked = Directory('${dir.path}/linked-staging');
      Link(linked.path).createSync(real.path);
      library.assetList = const [];
      final run = ForegroundRun(
        ledger: ledger,
        deviceId: 'dev-1',
        source: library,
        copies: StagedCopies(linked, deviceId: 'dev-1'),
        pipeline: pipelineOver(linker),
        verifyFolder: verify,
        policy: policy,
        conditions: () async => now,
        lockFile: lockFile,
        freeBytes: () async => 100 << 30,
        clock: () => clock,
      );

      await runOnce(with_: run);

      expect(old.existsSync(), isTrue);
    });

    test('a_cancel_before_the_sweep_leaves_the_orphan', () async {
      final old = orphan(staging);
      final cancel = Completer<void>();
      whenConditionsRead = () {
        if (!cancel.isCompleted) cancel.complete();
      };

      final ended = await runOnce(cancel: cancel.future);

      expect(ended.stopReason, 'cancelled');
      expect(old.existsSync(), isTrue);
    });

    test('a_stopped_policy_does_not_sweep', () async {
      final old = orphan(staging);
      now = _offline;

      final ended = await runOnce();

      expect(ended.stopReason, 'offline');
      expect(old.existsSync(), isTrue);
    });
  });

  group('live progress', () {
    late List<RunProgress> events;

    ForegroundRun watched({
      int stagedAhead = 4,
      BackupLinker? linkWith,
      RunObserver? observer,
    }) => runner(
      stagedAhead: stagedAhead,
      linkWith: linkWith,
      observer: observer ?? events.add,
    );

    setUp(() => events = []);

    int processed(RunProgress p) =>
        p.itemsDone + p.itemsSkipped + p.itemsFailed;

    void expectSane(RunProgress p) {
      expect(p.itemsDone, greaterThanOrEqualTo(0));
      expect(p.itemsActive, inInclusiveRange(0, 2));
      final total = p.itemsTotal;
      if (total != null) {
        expect(processed(p), lessThanOrEqualTo(total), reason: '$p');
        expect(p.itemsFound, total);
      }
      expect(processed(p), lessThanOrEqualTo(p.itemsFound), reason: '$p');
    }

    test(
      'a_run_reports_its_start_with_nothing_known_and_its_end_as_the_result',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];

        final ended = await runOnce(with_: watched());

        final first = events.first;
        expect(first.runId, ended.runId);
        expect(first.phase, RunPhase.discovering);
        expect(
          (first.itemsTotal, first.bytesTotal, first.alreadyBackedUp),
          (null, null, null),
        );
        expect(
          (first.itemsDone, first.bytesDone, first.itemsActive),
          (0, 0, 0),
        );
        final last = events.last;
        expect(last.phase, RunPhase.ended);
        expect(last.stopReason, isNull);
        expect(
          (last.itemsDone, last.itemsSkipped, last.itemsFailed, last.bytesDone),
          (ended.uploaded, ended.skipped, ended.failed, ended.bytes),
        );
        expect(
          (
            last.itemsTotal,
            last.bytesTotal,
            last.itemsWaiting,
            last.itemsActive,
          ),
          (3, 30, 0, 0),
        );
        expect(events.where((e) => e.phase == RunPhase.ended), hasLength(1));
      },
    );

    test(
      'bytes_the_server_confirmed_of_an_item_under_way_are_reported_in_steps',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];

        await runOnce(with_: runner(observer: events.add, progressStep: 1));

        final moved = events.where((e) => e.bytesActive > 0);
        expect(
          moved,
          isNotEmpty,
          reason: 'a chunk of 4 bytes moves the report',
        );
        for (final e in events) {
          expect(e.bytesActive, greaterThanOrEqualTo(0));
        }
        expect(events.last.phase, RunPhase.ended);
        expect(
          events.last.bytesActive,
          0,
          reason: 'nothing is under way at the end',
        );
        expect(events.last.bytesDone, 30);
      },
    );

    test(
      'bytes_under_way_below_one_step_do_not_make_a_report_of_their_own',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];

        await runOnce(with_: watched());

        // Two transfers at once: an ordinary report about one item may carry
        // the bytes of the other. What must not exist is a report whose only
        // news is those bytes.
        Object? withoutBytes(RunProgress e) => (
          e.runId,
          e.phase,
          e.itemsFound,
          e.itemsTotal,
          e.itemsDone,
          e.itemsSkipped,
          e.itemsFailed,
          e.itemsWaiting,
          e.itemsActive,
          e.alreadyBackedUp,
          e.bytesDone,
          e.bytesTotal,
          e.stopReason,
          e.holding,
        );
        for (var i = 1; i < events.length; i++) {
          if (withoutBytes(events[i]) == withoutBytes(events[i - 1])) {
            expect(
              events[i].bytesActive,
              events[i - 1].bytesActive,
              reason:
                  'report $i differs from the one before only in bytes '
                  'under way, which are far below the default step',
            );
          }
        }
      },
    );

    test(
      'totals_stay_unknown_until_the_library_has_been_read_and_never_go_back',
      () async {
        library.assetList = [for (var n = 8; n >= 1; n--) photo(n)];

        await runOnce(with_: watched(stagedAhead: 2));

        final known = events.indexWhere((e) => e.itemsTotal != null);
        expect(known, greaterThan(0), reason: 'discovery came first');
        for (final e in events.take(known)) {
          expect(e.phase, RunPhase.discovering);
          expect((e.itemsTotal, e.bytesTotal), (null, null));
        }
        for (final e
            in events.skip(known).where((e) => e.phase != RunPhase.ended)) {
          expect(e.phase, RunPhase.transferring);
          expect(e.itemsTotal, 8);
          expect(e.bytesTotal, 80);
        }
        // What was found only grows until then.
        var found = 0;
        for (final e in events.take(known)) {
          expect(e.itemsFound, greaterThanOrEqualTo(found));
          found = e.itemsFound;
        }
      },
    );

    test(
      'counts_only_grow_and_two_transfers_at_once_count_each_item_once',
      () async {
        library.assetList = [for (var n = 10; n >= 1; n--) photo(n)];

        final ended = await runOnce(with_: watched());

        var done = 0, bytes = 0, mostActive = 0;
        for (var i = 1; i < events.length; i++) {
          expect(
            events[i],
            isNot(events[i - 1]),
            reason: 'a report says something new',
          );
        }
        for (final e in events) {
          expectSane(e);
          expect(e.itemsDone, greaterThanOrEqualTo(done));
          expect(e.bytesDone, greaterThanOrEqualTo(bytes));
          expect(
            e.bytesDone,
            e.itemsDone * 10,
            reason: 'each item\'s bytes once',
          );
          done = e.itemsDone;
          bytes = e.bytesDone;
          if (e.itemsActive > mostActive) mostActive = e.itemsActive;
        }
        expect(mostActive, 2);
        expect((ended.uploaded, events.last.itemsDone), (10, 10));
      },
    );

    test('a_wait_and_its_retry_count_the_item_once', () async {
      library.assetList = [photo(1)];
      linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));

      final ended = await runOnce(with_: watched());

      expect(ended.uploaded, 1);
      expect(
        events.any(
          (e) => e.itemsWaiting == 1 && processed(e) == 0 && e.itemsTotal == 1,
        ),
        isTrue,
        reason: 'the wait is visible, the item is not counted yet',
      );
      expect(events.last.itemsDone, 1);
      expect(events.last.itemsWaiting, 0);
      expect(events.map((e) => e.itemsDone).toSet(), {0, 1});
      expect(events.last.bytesDone, 10);
      for (final e in events) {
        expectSane(e);
      }
    });

    test(
      'content_the_server_already_holds_counts_once_with_its_bytes_once',
      () async {
        library.assetList = [photo(2), photo(1)];
        server.present.addAll({_hashOf(_bytes(2)), _hashOf(_bytes(1))});

        final ended = await runOnce(with_: watched());

        expect(ended.uploaded, 2);
        expect((events.last.itemsDone, events.last.bytesDone), (2, 20));
        expect(server.requests('PATCH'), isEmpty);
      },
    );

    test('unchanged_items_of_an_earlier_run_are_not_part_of_the_run', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      await runOnce();
      events.clear();

      final ended = await runOnce(with_: watched());

      expect(ended.uploaded, 0);
      final last = events.last;
      expect(
        (last.itemsFound, last.itemsTotal, last.itemsDone, last.bytesTotal),
        (0, 0, 0, 0),
      );
      expect(
        server.seen.where((r) => r.path == '/api/v1/blobs/check').length,
        1,
        reason: 'only the first run asked',
      );
    });

    test(
      'an_edit_that_kept_its_content_is_already_backed_up_not_done_twice',
      () async {
        library.assetList = [photo(2), photo(1)];
        await runOnce();
        events.clear();
        // Touched, not changed: the same bytes under a newer modification time.
        library.assetList = [
          photo(2),
          photo(1, modified: _t0.add(const Duration(days: 99))),
        ];

        final ended = await runOnce(with_: watched());

        expect(ended.alreadyBackedUp, 1);
        expect(
          events.first.alreadyBackedUp,
          isNull,
          reason: 'unknown while reading',
        );
        final last = events.last;
        expect(
          (
            last.itemsTotal,
            last.itemsDone,
            last.alreadyBackedUp,
            last.bytesDone,
          ),
          (0, 0, 1, 0),
        );
        expect(linker.requests, hasLength(2), reason: 'no new link');
      },
    );

    test('a_failed_and_a_skipped_item_count_in_their_own_lanes', () async {
      library.assetList = [photo(3), photo(2), photo(1)];
      library.failOpen = {'p3'};
      server.failCreation(
        'key-1',
        413,
        'urn:stube:problem:core:payload-too-large',
      );

      final ended = await runOnce(with_: watched(stagedAhead: 1));

      final last = events.last;
      expect(
        (last.itemsDone, last.itemsSkipped, last.itemsFailed),
        (ended.uploaded, ended.skipped, ended.failed),
      );
      expect(last.itemsSkipped + last.itemsFailed, greaterThan(0));
      for (final e in events) {
        expectSane(e);
      }
    });

    test(
      'a_live_photo_is_one_item_of_the_run_and_of_the_lock_screen',
      () async {
        library.assetList = [photo(2, paired: 'IMG_2.MOV'), photo(1)];

        final ended = await runOnce(with_: watched());

        expect(ended.uploaded, 3, reason: 'three files');
        final last = events.last;
        expect((last.itemsTotal, last.itemsDone, last.itemsOver), (2, 2, 2));
        for (final e in events.where((e) => e.itemsLeft != null)) {
          expect(e.itemsLeft! + e.itemsOver, 2, reason: '$e');
          // Never a full bar while a part of an item is still to go.
          if (e.itemsLeft! > 0) expect(e.fraction, lessThan(1), reason: '$e');
        }
        expect(
          events.where((e) => e.itemsLeft == 2).map(runCardWords),
          everyElement('2 left'),
        );
        for (final e in events) {
          expectSane(e);
        }
      },
    );

    test(
      'an_item_whose_other_half_failed_earlier_is_not_done_in_progress',
      () async {
        library.assetList = [photo(2, paired: 'IMG_2.MOV'), photo(1)];
        await failedEarlier(2, 'paired_video');

        await runOnce(with_: watched());

        final last = events.last;
        expect(
          (last.itemsDone, last.itemsFailed, last.itemsOver, last.itemsLeft),
          (1, 1, 2, 0),
        );
      },
    );

    test('a_first_failed_attempt_waits_in_progress_as_on_the_card', () async {
      library.assetList = [photo(1)];
      server.intercept = (r) =>
          r.method == 'PATCH' && r.headers['upload-complete'] == '?1'
          ? http.StreamedResponse(
              Stream.value(
                utf8.encode(
                  jsonEncode({
                    'upload_id': r.path.split('/').last,
                    'blake3': 'ff' * 32,
                    'sha256': 'aa' * 32,
                    'size': 10,
                    'media_type': null,
                    'claim_expires_at': '2031-01-01T00:00:00Z',
                  }),
                ),
              ),
              201,
              headers: {
                'content-type': 'application/json',
                'location': r.path,
                'upload-offset': '10',
                'upload-complete': '?1',
              },
            )
          : null;

      final ended = await runOnce(with_: watched());

      final row = await ledger.asset(key('p1'));
      expect((ended.failed, row!.status, row.attempts), (1, 'pending', 1));
      final last = events.last;
      expect((last.itemsFailed, last.itemsDone, last.itemsOver), (0, 0, 1));
      expect(events.map((e) => e.itemsFailed), everyElement(0));
    });

    test('a_read_that_fails_for_the_last_time_is_failed_in_progress', () async {
      library
        ..assetList = [photo(1)]
        ..failOpen.add('p1');
      await ledger.recordScan('dev-1', [
        ScannedResource(
          localId: 'p1',
          resource: 'photo',
          modifiedAt: library.assetList.single.modifiedAt,
          takenAt: library.assetList.single.takenAt,
        ),
      ]);
      for (var i = 1; i < BackupLedger.maxAttempts; i++) {
        await ledger.markHashing(key('p1'));
        await ledger.recordFailure(key('p1'), problem: 'read-failed');
      }

      await runOnce(with_: watched());

      expect((await ledger.asset(key('p1')))!.status, 'failed');
      expect((events.last.itemsFailed, events.last.itemsOver), (1, 1));
    });

    test('a_retry_during_a_run_takes_the_item_out_of_the_failed', () async {
      library.assetList = [photo(2, paired: 'IMG_2.MOV'), photo(1)];
      await failedEarlier(2, 'paired_video');
      final before = <int>[];
      linker.hold = (request) async {
        if (before.isNotEmpty) return;
        before.add(events.last.itemsFailed);
        await ledger.retryFailed('dev-1', includeVideos: true);
      };

      await runOnce(with_: watched());

      final last = events.last;
      expect(last.itemsFailed, 0);
      expect((last.itemsOver, last.itemsLeft), (2, 0));
    });

    test('every_place_says_the_same_number_of_one_state', () async {
      // p3 is a Live Photo whose video failed before, p2 a Live Photo and p1 a still.
      library.assetList = [
        photo(3, paired: 'IMG_3.MOV'),
        photo(2, paired: 'IMG_2.MOV'),
        photo(1),
      ];
      for (final asset in library.assetList) {
        await ledger.recordScan('dev-1', [
          for (final part in [
            'photo',
            if (asset.pairedVideoName != null) 'paired_video',
          ])
            ScannedResource(
              localId: asset.localId,
              resource: part,
              modifiedAt: asset.modifiedAt,
              takenAt: asset.takenAt,
            ),
        ]);
      }
      await failedEarlier(3, 'paired_video');
      // Files made after the backup the restore below goes back to.
      final made = _t0.add(const Duration(hours: 1));
      linker.answers.addAll([
        for (var i = 0; i < 10; i++)
          Linked(fileId: _fileId(made, i), fileName: 'file-$i'),
      ]);

      // The Backup screen, the phone's report and the pill, as the ledger stands.
      Future<PhotosBackupStatus> backupScreen() async {
        final screen = PhotosBackupStatusController(
          ledger: ledger,
          deviceId: 'dev-1',
          now: () => clock,
        );
        addTearDown(screen.dispose);
        await screen.refresh();
        return screen.status.value!;
      }

      Future<LedgerStatusSnapshot> phoneReport() =>
          ledger.readStatus('dev-1', listLimit: 0, includeVideos: true);
      final setupCount =
          await PhotosBackupOnboardingLibrary(
            access: BackupAccessFlow(
              source: library,
              location: _NoLocation(),
              requester: _NoRequester(),
            ),
            source: library,
            settings: _NoSettings(),
            currentScope: () => _scope,
          ).countItems(
            BackupSetupCountRequest(
              scope: _scope,
              since: null,
              includeVideos: true,
            ),
          );

      // One run as the Backup screen shows it, and as the notification and lock screen do.
      final live = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: () => clock,
      );
      addTearDown(live.dispose);
      await live.refresh();
      final shown = <PhotosBackupProgress>[];
      final cards = <({String words, int done, int? total})>[];
      live.status.addListener(() {
        final progress = live.status.value?.progress;
        if (progress != null) shown.add(progress);
      });
      Future<void> watchedRun() async {
        shown.clear();
        cards.clear();
        await runOnce(
          with_: watched(
            observer: (e) {
              live.runObserver(e);
              if (e.isFinal || e.itemsLeft == null) return;
              final keeper = _CardKeeper();
              RunCard(keeper)
                ..show(e)
                ..clear();
              cards.add(keeper.said.single);
            },
          ),
        );
      }

      var card = await backupScreen();
      var report = await phoneReport();
      expect((setupCount, report.total), (3, 3));
      expect((card.failedCount, card.failed.length, report.failed), (1, 1, 1));
      expect(
        (card.waitingCount, card.waiting.length, report.queued),
        (2, 2, 2),
      );
      expect(
        summarizeBackup(card),
        const BackupSummary(BackupPillKind.failed, count: 1),
      );

      await watchedRun();

      // Left in a run is every item with something to send: the two that wait, and the failed
      // one, whose photo has not been read.
      expect((cards.first.words, cards.first.total), ('3 left', 3));
      expect((cards.last.done, cards.last.total), (3, 3));
      expect(
        (shown.last.doneItems, shown.last.failedItems, shown.last.totalItems),
        (2, 1, 3),
      );
      card = await backupScreen();
      report = await phoneReport();
      expect((card.failedCount, card.failed.length, report.failed), (1, 1, 1));
      expect((card.waitingCount, report.queued, report.done), (0, 0, 2));

      expect(await ledger.retryFailed('dev-1', includeVideos: true), 1);
      card = await backupScreen();
      expect((card.failedCount, card.waitingCount), (0, 1));
      await watchedRun();
      expect((cards.first.words, cards.first.total), ('1 left', 1));
      report = await phoneReport();
      expect((report.done, report.total), (setupCount, setupCount));

      // The server is restored; the phone still holds only the Live Photo p3.
      final durable = Directory('${dir.path}/durable')..createSync();
      File('${durable.path}/$backupLedgerFileName').createSync();
      final restore = RestoreCheck.of(
        durable,
        ledger: ledger,
        deviceId: 'dev-1',
      );
      await restore.note([RestoreMarker(id: 'r1', backupTakenAt: _t0)]);
      final checked = await restore.run(
        _AllGone(),
        () async => const PhoneContents(
          present: {'p3'},
          covered: {'p3'},
          includeVideos: true,
          tickedShared: null,
          unreadShared: {},
        ),
      );
      final overdue = await readRestoreAttention(
        durable: durable,
        scope: _scope,
        openLedger: (_, scope) => BackupLedger.open(
          NativeDatabase(File('${dir.path}/ledger.sqlite')),
          scope,
        ),
      );

      // The restore notice: one item is sent again, two are gone. The overdue notice says
      // the same two.
      expect(
        (checked.resent, checked.notOnPhone, checked.notCovered),
        (1, 2, 0),
      );
      expect(overdue?.gone, 2);
      card = await backupScreen();
      report = await phoneReport();
      expect((card.waitingCount, report.queued, report.total), (1, 1, 1));
      expect(
        summarizeBackup(card),
        const BackupSummary(BackupPillKind.waiting, count: 1),
      );
      library.assetList = [photo(3, paired: 'IMG_3.MOV')];
      await watchedRun();
      expect((cards.first.words, cards.first.total), ('1 left', 1));
    });

    test(
      'what_is_left_is_known_before_anything_is_read_and_goes_down_by_one',
      () async {
        library.assetList = [for (var n = 12; n >= 1; n--) photo(n)];
        int? readWhenCounted;

        await runOnce(
          with_: watched(
            stagedAhead: 2,
            observer: (e) {
              events.add(e);
              if (e.itemsLeft != null) {
                readWhenCounted ??= library.opened.length;
              }
            },
          ),
        );

        expect(readWhenCounted, 0);
        final known = events.where((e) => e.itemsLeft != null).toList();
        expect((known.first.itemsLeft, known.first.itemsTotal), (12, null));
        final left = [for (final e in known) e.itemsLeft!];
        for (var i = 1; i < left.length; i++) {
          expect(left[i - 1] - left[i], inInclusiveRange(0, 1));
          expect(left[i] + known[i].itemsOver, 12, reason: 'the whole stays');
        }
        expect(
          known.where((e) => e.itemsTotal == null).map((e) => e.itemsLeft),
          contains(lessThan(12)),
          reason: 'it counts down while the library is still being read',
        );
        expect((left.last, known.last.fraction), (0, 1));
      },
    );

    test('an_item_is_no_longer_left_however_its_turn_ends', () async {
      library.assetList = [photo(6), photo(5)];
      await runOnce();
      events.clear();
      library
        ..assetList = [
          photo(6, modified: _t0.add(const Duration(days: 99))),
          photo(5),
          for (var n = 4; n >= 1; n--) photo(n),
        ]
        // One cannot be read, one is not on the phone, one the server refuses.
        ..failOpen = {'p4'}
        ..unavailable = {'p3'};
      server
        ..present.add(_hashOf(_bytes(1)))
        ..failCreation(
          'key-3',
          413,
          'urn:stube:problem:core:payload-too-large',
        );

      final ended = await runOnce(with_: watched());

      expect((ended.alreadyBackedUp, ended.skipped, ended.uploaded), (1, 1, 1));
      expect(
        events.firstWhere((e) => e.itemsLeft != null).itemsLeft,
        5,
        reason: 'the one that did not change has no turn',
      );
      expect((events.last.itemsLeft, events.last.itemsOver), (0, 5));
    });

    test('a_photo_deleted_after_the_count_is_no_longer_left', () async {
      library
        ..assetList = [photo(3), photo(2), photo(1)]
        ..onOpen = (_) => library.assetList = [photo(3), photo(2)];

      await runOnce(with_: watched());

      expect(events.last.itemsLeft, 0);
    });

    test('nothing_new_leaves_nothing_and_has_no_measure', () async {
      library.assetList = [photo(1)];
      await runOnce();
      events.clear();

      await runOnce(with_: watched());

      expect((events.last.itemsLeft, events.last.fraction), (0, null));
    });

    test(
      'a_busy_server_is_named_also_while_the_library_is_still_read',
      () async {
        library.assetList = [for (var n = 6; n >= 1; n--) photo(n)];
        linker.answers.addAll([
          const LinkLater(wait: Duration(seconds: 30)),
          const LinkLater(wait: Duration(seconds: 30)),
        ]);

        await runOnce(with_: watched(stagedAhead: 2));

        final waits = events.where((e) => e.waitsFor != null);
        expect(waits, isNotEmpty);
        expect(waits.first.itemsTotal, isNull, reason: 'not all read yet');
        expect(waits.map((e) => e.waitsFor).toSet(), {'server-busy'});
        expect((events.last.waitsFor, events.last.itemsLeft), (null, 0));
      },
    );

    test('a_pass_that_could_not_finish_leaves_the_totals_unknown', () async {
      library.level = LibraryAccess.denied;

      final ended = await runOnce(with_: watched());

      expect(ended.stopReason, 'no-library-access');
      expect(events.last.stopReason, 'no-library-access');
      expect(
        (
          events.last.itemsTotal,
          events.last.bytesTotal,
          events.last.alreadyBackedUp,
        ),
        (null, null, null),
      );
      expect(events.last.phase, RunPhase.ended);
    });

    test(
      'every_way_a_run_stops_is_the_last_event_and_names_the_reason',
      () async {
        library.assetList = [photo(2), photo(1)];
        now = _offline;
        var ended = await runOnce(with_: watched());
        expect(
          (events.last.stopReason, events.last.phase),
          (ended.stopReason, RunPhase.ended),
        );
        expect(ended.stopReason, 'offline');

        events.clear();
        now = _wifi;
        final cancel = Completer<void>();
        whenConditionsRead = () {
          if (!cancel.isCompleted) cancel.complete();
        };
        ended = await runOnce(with_: watched(), cancel: cancel.future);
        expect(events.last.stopReason, 'cancelled');
        expect(events.where((e) => e.phase == RunPhase.ended), hasLength(1));

        events.clear();
        whenConditionsRead = null;
        linker.answers.add(const LinkStorageFull(StorageScope.household));
        ended = await runOnce(with_: watched(stagedAhead: 1));
        expect(events.last.stopReason, 'storage-full');
        expect(events.last.itemsDone, ended.uploaded);
      },
    );

    test('a_run_that_fails_ends_its_events_before_it_throws', () async {
      library.assetList = [photo(1)];

      await expectLater(
        runner(
          observer: events.add,
          verifyWith: () async => throw StateError('folder'),
        ).run(origin: RunOrigin.explicit),
        throwsStateError,
      );

      expect(events.last.phase, RunPhase.ended);
      expect(events.last.stopReason, 'error');
    });

    test(
      'an_item_that_was_replaced_is_counted_once_under_its_new_content',
      () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        now = _cellular;
        library.assetList = [photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(seconds: 30)));
        final cancel = Completer<void>();
        onSleep = cancel.complete;
        await runOnce(cancel: cancel.future);
        onSleep = null;
        await restart();
        sleeps.clear();
        clock = clock.add(const Duration(seconds: 10));
        library.assetList = [
          photo(1, modified: _t0.add(const Duration(days: 99))),
        ];

        final ended = await runOnce(with_: watched());

        expect(ended.uploaded, 1);
        expect(
          (
            events.last.itemsTotal,
            events.last.itemsDone,
            events.last.bytesTotal,
          ),
          (1, 1, 10),
        );
        for (final e in events) {
          expectSane(e);
        }
      },
    );

    group('the end of a run', () {
      late _Gate gate;

      setUp(() async {
        // The same ledger file, through a gate that can fail statements on demand.
        await ledger.close();
        gate = _Gate();
        ledger = await BackupLedger.open(
          NativeDatabase(File('${dir.path}/ledger.sqlite')).interceptWith(gate),
          _scope,
        );
      });

      bool endRun(String sql) => sql.contains('"run"');
      bool assetRead(String sql) => sql.contains('"asset"');

      Future<Object?> thrownBy(ForegroundRun run) => run
          .run(origin: RunOrigin.explicit)
          .then<Object?>((_) => null, onError: (Object e) => e);

      test('what_only_the_counts_read_failing_does_not_stop_the_run', () async {
        library.assetList = [photo(2), photo(1)];
        var failed = 0;
        // The read of what stands against an item: the statuses, and in no order.
        gate.failSelect = (sql) {
          final it =
              sql.contains('"status" IN (?, ?)') &&
              !sql.contains('ORDER BY') &&
              !sql.contains('"upload_url" IS NULL');
          if (it) failed++;
          return it;
        };

        final ended = await runOnce(with_: watched());

        expect((failed, ended.uploaded), (1, 2));
        expect((events.last.itemsDone, events.last.itemsOver), (2, 2));
      });

      test('a_failing_final_read_of_the_waits_ends_the_events_with_an_error', () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        now = _cellular;
        library.assetList = [photo(2), photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
        final run = watched(
          observer: (p) {
            events.add(p);
            // Everything else is done: only the read of the left items remains.
            if (p.itemsDone == 1 && p.itemsActive == 0 && p.itemsWaiting == 1) {
              gate.failSelect = assetRead;
            }
          },
        );

        final thrown = await thrownBy(run);

        expect(thrown, isA<LedgerReadFailed>());
        expect(events.where((e) => e.isFinal), hasLength(1));
        expect(events.last.isFinal, isTrue);
        expect(events.last.stopReason, 'error');
        gate.failSelect = null;
        final row = (await ledger.run(events.last.runId))!;
        expect(
          (row.stopReason, row.endedAt != null),
          ('error', true),
          reason: 'the row is closed',
        );
      });

      test('a_failing_end_of_the_run_row_is_an_error_not_a_good_run', () async {
        library.assetList = [photo(1)];
        gate.failUpdate = endRun;

        final thrown = await thrownBy(watched());

        expect(thrown, isNotNull);
        expect(thrown.runtimeType.toString(), startsWith('Ledger'));
        expect(events.where((e) => e.isFinal), hasLength(1));
        expect(
          events.last.stopReason,
          'error',
          reason: 'not a run that took everything',
        );
        expect(events.last.itemsDone, 1);
      });

      test('the_first_error_of_a_run_is_the_one_that_propagates', () async {
        library.assetList = [photo(1)];
        gate.failUpdate = endRun;

        final thrown = await thrownBy(
          runner(
            observer: events.add,
            verifyWith: () async => throw StateError('folder'),
          ),
        );

        expect(thrown, isA<StateError>());
        expect(events.last.stopReason, 'error');
        expect(events.where((e) => e.isFinal), hasLength(1));
      });

      test('an_observer_that_throws_does_not_replace_the_error', () async {
        library.assetList = [photo(1)];
        gate.failUpdate = endRun;

        final thrown = await thrownBy(
          watched(observer: (p) => throw StateError('the screen is gone')),
        );

        expect(thrown.runtimeType.toString(), startsWith('Ledger'));
      });
    });

    group('items left waiting that are gone before the end', () {
      final edited = _t0.add(const Duration(days: 99));

      setUp(() {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        now = _cellular; // one transfer at a time: p2 first (it is the newest), then p1
        library.assetList = [photo(2), photo(1)];
        // p2's link is told to wait an hour: it is left for a later run.
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
      });

      void afterP2Waits(Future<void> Function() act) {
        linker.hold = (r) => r.name == 'IMG_1.jpg' ? act() : null;
      }

      void expectOnlyP1Remains(RunProgress last, RunEnded ended) {
        expect(ended.uploaded, 1);
        expect(ended.retryNotBefore, isNull);
        expect(last.phase, RunPhase.ended);
        expect(
          (last.itemsFound, last.itemsTotal, last.itemsWaiting, last.itemsDone),
          (1, 1, 0, 1),
        );
        expect((last.bytesDone, last.bytesTotal), (10, 10));
      }

      test(
        'a_replacement_before_the_end_leaves_only_the_remaining_work',
        () async {
          afterP2Waits(
            () => ledger
                .recordScan('dev-1', [
                  ScannedResource(
                    localId: 'p2',
                    resource: 'photo',
                    modifiedAt: edited,
                  ),
                ])
                .then((_) {}),
          );

          final ended = await runOnce(with_: watched());

          expectOnlyP1Remains(events.last, ended);
        },
      );

      test('a_release_before_the_end_leaves_only_the_remaining_work', () async {
        afterP2Waits(() async {
          final row = (await ledger.asset(key('p2')))!;
          await ledger.releaseHash(key('p2'), ifGeneration: row.generation);
        });

        final ended = await runOnce(with_: watched());

        expectOnlyP1Remains(events.last, ended);
      });
    });

    test(
      'a_long_wait_replaced_by_staging_in_the_same_run_is_counted_once',
      () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        now = _cellular;
        library.assetList = [photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
        await runOnce(); // leaves p1 waiting an hour
        await restart();
        library.assetList = [
          photo(1, modified: _t0.add(const Duration(days: 99))),
        ];

        final ended = await runOnce(with_: watched());

        expect(ended.uploaded, 1);
        final last = events.last;
        expect(
          (
            last.itemsFound,
            last.itemsTotal,
            last.itemsWaiting,
            last.itemsDone,
            last.bytesTotal,
          ),
          (1, 1, 0, 1, 10),
        );
        for (final e in events) {
          expect(e.itemsFound, lessThanOrEqualTo(1), reason: '$e');
          expect(
            e.itemsWaiting + processed(e),
            lessThanOrEqualTo(1),
            reason: '$e',
          );
        }
      },
    );

    test('an_event_names_no_asset', () async {
      library.assetList = [photo(2), photo(1)];

      await runOnce(with_: watched());

      for (final e in events) {
        final text = e.toString();
        for (final secret in ['IMG_', 'p1', 'p2', 'photo', '.jpg', 'dev-1']) {
          expect(text, isNot(contains(secret)), reason: text);
        }
      }
    });

    test('an_observer_that_throws_cannot_break_the_backup', () async {
      library.assetList = [for (var n = 6; n >= 1; n--) photo(n)];
      var calls = 0;

      final ended = await runOnce(
        with_: watched(
          observer: (p) {
            calls++;
            if (calls.isEven) throw StateError('the screen is gone');
          },
        ),
      );

      expect(
        calls,
        greaterThan(3),
        reason: 'it was still told, after the first failure',
      );
      expect((ended.uploaded, ended.stopReason), (6, null));
      for (final id in ['p1', 'p2', 'p3', 'p4', 'p5', 'p6']) {
        expect(await status(id), 'done');
      }
    });

    test('an_observer_whose_future_fails_cannot_break_the_backup', () async {
      library.assetList = [photo(2), photo(1)];
      var calls = 0;
      Future<void> fails() {
        calls++;
        return Future<void>.error(StateError('late'));
      }

      final ended = await runOnce(with_: watched(observer: (p) => fails()));
      await Future<void>.delayed(Duration.zero);

      expect(calls, greaterThan(1));
      expect((ended.uploaded, ended.stopReason), (2, null));
    });

    test('nothing_is_reported_after_the_run_is_over', () async {
      library.assetList = [photo(2), photo(1)];
      RunProgress? lateCall;
      var over = false;
      final run = watched(
        observer: (p) {
          if (over) lateCall = p;
          events.add(p);
        },
      );

      await runOnce(with_: run);
      over = true;
      await Future<void>.delayed(const Duration(milliseconds: 30));
      await runOnce(); // another run, another observer: this one hears nothing

      expect(lateCall, isNull);
      expect(events.last.phase, RunPhase.ended);
    });

    test('a_run_that_does_not_start_reports_nothing', () async {
      library.assetList = [photo(1)];
      final held = await BackupRun.tryStart(lockFile);

      final result = await watched().run(origin: RunOrigin.explicit);

      expect(result, isA<RunNotStarted>());
      expect(events, isEmpty);
      await held!.finish();
    });
  });

  group('stopping', () {
    test(
      'a_cancel_stops_in_flight_work_and_keeps_every_row_and_copy',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];
        final cancel = Completer<void>();
        final reached = Completer<void>();
        server.intercept = (r) async {
          if (r.method == 'PATCH' && !reached.isCompleted) {
            reached.complete();
            await Completer<void>().future.timeout(
              const Duration(milliseconds: 200),
              onTimeout: () {},
            );
          }
          return null;
        };
        final running = runOnce(cancel: cancel.future);
        await reached.future;
        cancel.complete();

        final ended = await running;
        final sent = server.seen.length;

        expect(ended.stopReason, 'cancelled');
        expect(ended.uploaded, 0);
        expect(linker.requests, isEmpty);
        final free = await BackupRun.tryStart(lockFile);
        expect(free, isNotNull, reason: 'the lock is free');
        await free!.finish();
        for (final id in ['p3', 'p2', 'p1']) {
          expect(await status(id), anyOf('uploading', 'hashing', 'pending'));
        }
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(
          server.seen.length,
          sent,
          reason: 'nothing is sent after the cancel',
        );
        expect((await ledger.run(ended.runId))!.stopReason, 'cancelled');

        // A later run resumes and finishes.
        server.intercept = null;
        final later = await runOnce();
        expect(later.uploaded, 3);
      },
    );

    test('an_account_switch_stops_the_run_and_sends_nothing_more', () async {
      policy = const BackupPolicy(cellular: CellularUse.photos);
      now = _cellular;
      library.assetList = [photo(3), photo(2), photo(1)];
      final switched = Completer<void>();
      linker.onLink = (n) {
        if (n == 1) switched.complete();
      };

      final ended = await runOnce(accountSwitched: switched.future);

      expect(ended.stopReason, 'account-switched');
      expect(linker.requests, hasLength(1));
      expect(await status('p1'), isNot('done'));
    });

    void expectNothingTouched() {
      expect(folderChecks, 0, reason: 'Files is not asked');
      expect(library.enumerations, 0);
      expect(library.opened, isEmpty);
      expect(server.seen, isEmpty);
      expect(linker.requests, isEmpty);
      expect(stagedFiles(), 0);
    }

    test('a_cancel_before_the_start_touches_nothing_but_the_run_row', () async {
      library.assetList = [photo(1)];

      final ended = await runOnce(cancel: Future<void>.value());

      expect(ended.stopReason, 'cancelled');
      expectNothingTouched();
      expect((await ledger.run(ended.runId))!.stopReason, 'cancelled');
    });

    test('a_switch_before_the_start_touches_nothing', () async {
      library.assetList = [photo(1)];

      final ended = await runOnce(accountSwitched: Future<void>.value());

      expect(ended.stopReason, 'account-switched');
      expectNothingTouched();
    });

    test('a_signal_that_fails_counts_as_its_signal', () async {
      library.assetList = [photo(1)];

      final cancelled = await runOnce(
        cancel: Future<void>.error(StateError('gone')),
      );
      final switched = await runOnce(
        accountSwitched: Future<void>.error(StateError('gone')),
      );

      expect(cancelled.stopReason, 'cancelled');
      expect(switched.stopReason, 'account-switched');
      expectNothingTouched();
    });

    test('a_switch_while_the_conditions_are_read_touches_nothing', () async {
      library.assetList = [photo(1)];
      final switched = Completer<void>();
      whenConditionsRead = () {
        if (!switched.isCompleted) switched.complete();
      };

      final ended = await runOnce(accountSwitched: switched.future);

      expect(ended.stopReason, 'account-switched');
      expectNothingTouched();
    });

    test('a_cancel_while_the_conditions_are_read_touches_nothing', () async {
      library.assetList = [photo(1)];
      final cancel = Completer<void>();
      whenConditionsRead = () {
        if (!cancel.isCompleted) cancel.complete();
      };

      final ended = await runOnce(cancel: cancel.future);

      expect(ended.stopReason, 'cancelled');
      expectNothingTouched();
    });
  });

  group('continuing an existing device folder', () {
    const folder = 'stube:files:folder:00000000-0000-4000-8000-0000000000f1';
    const other = 'stube:files:folder:00000000-0000-4000-8000-0000000000f2';
    var reads = 0;

    String fileIdOf(int n) =>
        'stube:files:file:0193a4f2-7c1e-7b3a-9f00-${n.toRadixString(16).padLeft(12, '0')}';

    // What the folder holds: the content of `p<n>` under its server name.
    DeviceFolderHashesRead holding(List<int> ns, {String id = folder}) =>
        DeviceFolderHashesRead(
          ExistingDeviceFolder(id: id, name: 'Pixel'),
          {
            for (final n in ns)
              _hashOf(_bytes(n)): DeviceFolderFile(
                id: fileIdOf(n),
                name: 'Server $n.jpg',
              ),
          },
          withoutHash: 0,
          duplicates: 0,
        );

    Future<DeviceFolderHashes> Function() reading(
      DeviceFolderHashes Function() answer,
    ) => () async {
      reads++;
      return answer();
    };

    setUp(() async {
      reads = 0;
      expect(await ledger.bindRootFolder('dev-1', folder), isTrue);
    });

    test('continue_run_adopts_matches_and_uploads_only_the_misses', () async {
      library.assetList = [photo(3), photo(2), photo(1)];

      final ended = await runOnce(
        with_: runner(continuedFolder: reading(() => holding([1, 2]))),
      );

      expect(
        (ended.uploaded, ended.alreadyBackedUp, ended.failed, ended.stopReason),
        (1, 2, 0, null),
      );
      expect(linkedNames(), ['IMG_3.jpg']);
      for (final n in [1, 2]) {
        final r = (await ledger.asset(key('p$n')))!;
        expect(
          (r.status, r.fileId, r.fileName, r.fileBlake3),
          ('done', fileIdOf(n), 'Server $n.jpg', _hashOf(_bytes(n))),
          reason: 'the server\'s own name and id, together',
        );
      }
      expect(await status('p3'), 'done');
      expect(library.opened, [
        'p3/photo',
        'p2/photo',
        'p1/photo',
      ], reason: 'each eligible resource was read once');
      expect(stagedFiles(), 0);
      expect(reads, 1);
    });

    test(
      'an ordinary backup is the control: every resource is uploaded',
      () async {
        library.assetList = [photo(3), photo(2), photo(1)];

        final ended = await runOnce();

        expect((ended.uploaded, ended.alreadyBackedUp), (3, 0));
        expect(linker.requests, hasLength(3));
        expect(reads, 0);
      },
    );

    test('an empty folder is a valid list: everything is a miss', () async {
      library.assetList = [photo(2), photo(1)];

      final ended = await runOnce(
        with_: runner(continuedFolder: reading(() => holding([]))),
      );

      expect(
        (ended.uploaded, ended.alreadyBackedUp, ended.stopReason),
        (2, 0, null),
      );
    });

    group('a list that is not there fails closed', () {
      const reasons = {
        DeviceFoldersProblem.unavailable: 'files-unreachable',
        DeviceFoldersProblem.unverified: 'backup-folder-unverified',
        DeviceFoldersProblem.shared: 'backup-folder-shared',
        DeviceFoldersProblem.changed: 'folder-changed',
        DeviceFoldersProblem.sessionChanged: 'account-switched',
      };
      for (final entry in reasons.entries) {
        test('${entry.key.name}: the run stops with ${entry.value}', () async {
          library.assetList = [photo(2), photo(1)];

          final ended = await runOnce(
            with_: runner(
              continuedFolder: reading(
                () => DeviceFolderHashesUnknown(entry.key),
              ),
            ),
          );

          expect(ended.stopReason, entry.value);
          expect(ended.uploaded, 0);
          expect(library.opened, isEmpty, reason: 'nothing was read');
          expect(linker.requests, isEmpty, reason: 'nothing was sent');
          expect(await ledger.asset(key('p1')), isNull, reason: 'not scanned');
        });
      }
    });

    test('rows an earlier run left are not sent without the list', () async {
      // The earlier run staged the photo and lost the network before it uploaded.
      library
        ..assetList = [photo(1)]
        ..onOpen = (_) => now = _offline;
      final earlier = await runOnce(
        with_: runner(continuedFolder: reading(() => holding([]))),
      );
      expect(earlier.stopReason, 'offline');
      expect(await status('p1'), 'uploading');
      library.onOpen = null;
      now = _wifi;

      final ended = await runOnce(
        with_: runner(
          continuedFolder: reading(
            () => const DeviceFolderHashesUnknown(
              DeviceFoldersProblem.unavailable,
            ),
          ),
        ),
      );

      expect(ended.stopReason, 'files-unreachable');
      expect(linker.requests, isEmpty, reason: 'nothing left was sent');
      expect(await status('p1'), 'uploading');
    });

    DeviceFolderHashes busy() => const DeviceFolderHashesUnknown(
      DeviceFoldersProblem.unavailable,
      wait: Duration(seconds: 30),
    );

    test('a_busy_folder_listing_is_waited_for', () async {
      library.assetList = [photo(1)];

      final ended = await runOnce(
        with_: runner(
          continuedFolder: reading(() => reads < 3 ? busy() : holding([1])),
        ),
      );

      expect((ended.alreadyBackedUp, ended.stopReason), (1, null));
      expect(sleeps, List.filled(2, const Duration(seconds: 30)));
    });

    test('a_folder_listing_busy_for_too_long_says_so', () async {
      library.assetList = [photo(1)];
      final started = clock;

      final ended = await runOnce(
        with_: runner(continuedFolder: reading(busy)),
      );

      expect(ended.stopReason, 'server-busy');
      expect(clock.difference(started), const Duration(minutes: 10));
      expect(library.opened, isEmpty);
    });

    test('every run reads the list again', () async {
      library.assetList = [photo(2), photo(1)];
      final first = await runOnce(
        with_: runner(continuedFolder: reading(() => holding([1]))),
      );
      expect((first.uploaded, first.alreadyBackedUp), (1, 1));
      library.assetList = [photo(3), photo(2), photo(1)];

      final second = await runOnce(
        with_: runner(continuedFolder: reading(() => holding([1, 3]))),
      );

      expect(reads, 2);
      expect((second.uploaded, second.alreadyBackedUp), (0, 1));
      expect(await status('p3'), 'done', reason: 'matched by the new list');
    });

    group('after the gates, under the lock', () {
      test('a policy that holds the run back reads nothing', () async {
        library.assetList = [photo(1)];
        now = _offline;

        final ended = await runOnce(
          with_: runner(continuedFolder: reading(() => holding([1]))),
        );

        expect(ended.stopReason, 'offline');
        expect(reads, 0);
      });

      test('a folder that is not private reads nothing', () async {
        library.assetList = [photo(1)];

        final ended = await runOnce(
          with_: runner(
            verifyWith: () async =>
                const DeviceFolderBlocked('backup-folder-shared'),
            continuedFolder: reading(() => holding([1])),
          ),
        );

        expect(ended.stopReason, 'backup-folder-shared');
        expect(reads, 0);
      });

      test('another run holding the lock reads nothing', () async {
        library.assetList = [photo(1)];
        final held = await BackupRun.tryStart(lockFile);

        final result = await runner(
          continuedFolder: reading(() => holding([1])),
        ).run(origin: RunOrigin.explicit);

        expect(result, isA<RunNotStarted>());
        expect(reads, 0);
        await held!.finish();
      });
    });

    group('while the list is being read', () {
      Future<RunEnded> held({
        required Future<void> Function() meanwhile,
        Future<void>? cancel,
        Future<void>? accountSwitched,
        DeviceFolderHashes Function()? answer,
      }) async {
        final reached = Completer<void>();
        final release = Completer<void>();
        final running = runOnce(
          with_: runner(
            continuedFolder: () async {
              reads++;
              reached.complete();
              await release.future;
              return (answer ?? () => holding([1]))();
            },
          ),
          cancel: cancel,
          accountSwitched: accountSwitched,
        );
        await reached.future;
        await meanwhile();
        release.complete();
        return running;
      }

      test(
        'a folder rebound meanwhile ends the run before anything is read',
        () async {
          library.assetList = [photo(1)];

          final ended = await held(
            meanwhile: () async {
              await ledger.replaceRootFolder(
                'dev-1',
                other,
                expectedOld: folder,
              );
            },
          );

          expect(ended.stopReason, 'folder-changed');
          expect(library.opened, isEmpty);
          expect(linker.requests, isEmpty);
          expect(await ledger.asset(key('p1')), isNull);
        },
      );

      test('a list of another folder than the device\'s is refused', () async {
        library.assetList = [photo(1)];

        final ended = await held(
          meanwhile: () async {},
          answer: () => holding([1], id: other),
        );

        expect(ended.stopReason, 'folder-changed');
        expect(library.opened, isEmpty);
      });

      test('a session that ended meanwhile stages nothing', () async {
        library.assetList = [photo(1)];
        final gone = Completer<void>();

        final ended = await held(
          meanwhile: () async => gone.complete(),
          accountSwitched: gone.future,
        );

        expect(ended.stopReason, 'account-switched');
        expect(library.opened, isEmpty);
        expect(linker.requests, isEmpty);
      });

      test('a cancel meanwhile stages nothing', () async {
        library.assetList = [photo(1)];
        final stop = Completer<void>();

        final ended = await held(
          meanwhile: () async => stop.complete(),
          cancel: stop.future,
        );

        expect(ended.stopReason, 'cancelled');
        expect(library.opened, isEmpty);
      });
    });

    test(
      'a folder rebound after the first read stops the pass with nothing sent',
      () async {
        library.assetList = [photo(2), photo(1)];
        library.onOpen = (n) {
          if (n == 1) {
            unawaited(
              ledger.replaceRootFolder('dev-1', other, expectedOld: folder),
            );
          }
        };

        final ended = await runOnce(
          with_: runner(continuedFolder: reading(() => holding([]))),
        );

        expect(ended.stopReason, 'folder-changed');
        expect(
          linker.requests,
          isEmpty,
          reason: 'no upload for a folder that is gone',
        );
        expect(await status('p2'), isNot('done'));
      },
    );
  });
}

/// Calls [onLink] when a link starts, then lets [inner] answer.
final class _Watching implements BackupLinker {
  _Watching(this.inner, this.onLink);

  final _Linker inner;
  final Future<void> Function() onLink;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    await onLink();
    return inner.link(request);
  }
}

/// A Files side that is as the server would have it: a link is refused as a lost claim
/// unless the account holds the content (the check says present, or it was uploaded), and a
/// link makes the account hold it. [lapse] lets the first claim lapse before its link.
final class _Truthful implements BackupLinker {
  _Truthful(this._server, {required this.lapse});

  final FakeUploadServer _server;
  bool lapse;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    if (lapse) {
      lapse = false;
      _server.present.remove(request.blake3);
    }
    final stored = _server.seen.any(
      (r) =>
          r.method == 'POST' &&
          r.path.endsWith('/uploads') &&
          r.headers['stube-blake3'] == request.blake3,
    );
    if (!stored && !_server.present.contains(request.blake3)) {
      return const LinkClaimLost();
    }
    _server.present.add(request.blake3);
    return Linked(fileId: 'stube:files:file:x', fileName: request.name);
  }
}

/// A ledger executor that fails the statements a test names.
final class _Gate extends QueryInterceptor {
  bool Function(String sql)? failSelect;
  bool Function(String sql)? failUpdate;

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (failSelect?.call(statement) ?? false) throw StateError('disk read');
    return super.runSelect(executor, statement, args);
  }

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (failUpdate?.call(statement) ?? false) throw StateError('disk write');
    return super.runUpdate(executor, statement, args);
  }
}
