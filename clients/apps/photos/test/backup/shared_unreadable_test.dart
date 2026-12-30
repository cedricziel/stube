// Items of a ticked iCloud Shared Album that cannot be read (mobile-apps 46.2, A37): they wait,
// longer each time and never more than a day, hold nothing up, and stop waiting only when a
// listing no longer has them.
import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/covered_library.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_content.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1);

LibraryAsset _asset(String id) => LibraryAsset(
  localId: id,
  kind: LibraryKind.photo,
  originalName: '$id.jpg',
  modifiedAt: _t0,
);

LibraryAsset _video(String id) => LibraryAsset(
  localId: id,
  kind: LibraryKind.video,
  originalName: '$id.mov',
  modifiedAt: _t0,
);

final class _Library implements LibraryAlbumSource, SharedAlbumSource {
  var own = [_asset('own')];
  var trip = [_asset('s')];
  var level = LibraryAccess.full;

  /// What opening or naming an id does instead of working.
  final openFails = <String, Object>{};
  final hangs = <String>{};

  /// Ids that report progress this many times, 60 ms apart, before their bytes come.
  final moving = <String, int>{};

  /// Ids that give their bytes only after this long, reporting nothing.
  final slow = <String, Duration>{};
  final unnamed = <String>{};
  var listingFails = false;
  final opened = <String>[];

  @override
  Future<LibraryAccess> access() async => level;

  @override
  Stream<LibraryAsset> assets() => Stream.fromIterable(own);

  @override
  Stream<LibraryListing> listing() => assets()
      .map(LibraryListing.of)
      .map(
        (a) => LibraryListing(
          localId: a.localId,
          kind: a.kind,
          modifiedAt: a.modifiedAt,
          resources: a.resources,
        ),
      );

  @override
  Future<LibraryAsset?> named(String localId) async => unnamed.contains(localId)
      ? null
      : [...own, ...trip].where((a) => a.localId == localId).firstOrNull;

  @override
  Stream<List<int>> open(String localId, String resource) async* {
    opened.add(localId);
    if (hangs.contains(localId)) await Completer<void>().future;
    for (var i = 0; i < (moving[localId] ?? 0); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 60));
      yield const [];
    }
    await Future<void>.delayed(slow[localId] ?? Duration.zero);
    final failure = openFails[localId];
    if (failure != null) throw failure;
    yield Uint8List.fromList(localId.codeUnits);
  }

  @override
  Future<List<LibraryAlbum>> albums() async => const [];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {};

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => [
    LibraryAlbum(id: 'trip', name: 'trip', count: trip.length),
  ];

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) async* {
    if (listingFails) throw const LibraryPlatformFailed('X');
    if (!albumIds.contains('trip')) return;
    for (final a in trip) {
      yield LibraryListing(
        localId: a.localId,
        kind: a.kind,
        modifiedAt: a.modifiedAt,
        resources: [a.kind == LibraryKind.video ? 'video' : 'photo'],
      );
    }
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late Directory staging;
  late _Library library;
  late DateTime now;
  final handed = <String>[];

  setUp(() async {
    handed.clear();
    library = _Library();
    now = DateTime.utc(2026, 3, 2);
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _t0,
    );
    staging = Directory.systemTemp.createTempSync('shared_unreadable');
  });
  tearDown(() async {
    await ledger.close();
    staging.deleteSync(recursive: true);
  });

  Future<StageCounts> run({bool backUpNow = false}) async {
    var unlisted = false;
    final outcome = await stageBackup(
      source: coveredLibrary(
        library,
        sharedAlbums: {'trip'},
        onSharedUnlisted: () => unlisted = true,
      ),
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: () async => 100 << 30,
      onStaged: (item) async => handed.add(item.key.localId),
      sharedStillThere: () => assetsStillShared(library, {'trip'}),
      covers: (row) =>
          listingWouldHave(row, includeVideos: true, sharedUnlisted: unlisted),
      retrySharedNow: backUpNow,
      clock: () => now,
      readTimeout: const Duration(milliseconds: 100),
      videoReadTimeout: const Duration(seconds: 2),
    );
    expect(unlisted, library.listingFails);
    return (outcome as StageFinished).counts;
  }

  Future<AssetRow?> row(String id) =>
      ledger.asset(AssetKey(deviceId: 'dev-1', localId: id, resource: 'photo'));

  Duration wait(AssetRow row) => DateTime.fromMillisecondsSinceEpoch(
    row.retryNotBefore!,
    isUtc: true,
  ).difference(now);

  test('an_unreadable_shared_item_does_not_stop_the_run', () async {
    library.trip = [_asset('bad'), _asset('s')];
    for (final failure in <Object>[
      const LibraryOriginalUnavailable(),
      const LibraryIdentityNotCurrent(IdentityCurrency.stale),
      StateError('cloud'),
    ]) {
      library.openFails['bad'] = failure;

      final counts = await run(backUpNow: true);

      expect(counts.waitingForShared, 1, reason: '$failure');
      expect(counts.waitingForOriginal, 1);
      expect(counts.failed, 0);
      expect((await row('bad'))!.status, 'pending');
    }
    expect(handed, containsAll(['own', 's']));
  });

  test('unread_items_are_counted_once_each', () async {
    library.trip = [_asset('bad'), _asset('s')];
    library.openFails['bad'] = StateError('cloud');
    await run();

    expect(await ledger.unreadSharedIds('dev-1'), {'bad'});
    final status = await ledger.readStatus(
      'dev-1',
      listLimit: 10,
      includeVideos: true,
    );
    expect(status.unreadShared, 1);

    expect(await ledger.unreadSharedByAlbum('dev-1'), {'trip': 1});

    library.openFails.clear();
    await run(backUpNow: true);
    expect(await ledger.unreadSharedIds('dev-1'), isEmpty);
  });

  test('a_shared_item_waits_longer_each_time', () async {
    library.openFails['s'] = StateError('cloud');
    final waits = <Duration>[];
    for (var i = 0; i < 12; i++) {
      await run();
      waits.add(wait((await row('s'))!));
      // Before its time it is not tried, and still counted.
      library.opened.clear();
      expect((await run()).waitingForShared, 1);
      expect(library.opened, isNot(contains('s')));
      now = now.add(waits.last);
    }
    expect(waits.first, const Duration(minutes: 15));
    expect(waits[1], greaterThan(waits[0]));
    expect(waits.last, const Duration(days: 1));
    expect((await row('s'))!.status, 'pending', reason: 'never given up');
  });

  test('back_up_now_tries_waiting_items_once', () async {
    library.openFails['s'] = StateError('cloud');
    await run();
    library.opened.clear();

    await run(backUpNow: true);

    expect(library.opened.where((id) => id == 's'), hasLength(1));
    library.openFails.clear();
    await run(backUpNow: true);
    expect(handed, contains('s'));
    final read = (await row('s'))!;
    // The upload has its full number of attempts.
    expect(
      (read.attempts, read.lastProblem, read.retryNotBefore),
      (0, null, null),
    );
  });

  test('a_shared_item_not_found_is_not_skipped', () async {
    library.unnamed.add('s');

    final counts = await run();

    expect((counts.waitingForShared, counts.skippedStale), (1, 0));
    expect((await row('s'))!.status, 'pending');
  });

  test('a_read_that_does_not_end_is_given_up', () async {
    library.hangs.add('s');

    final counts = await run();

    expect(counts.waitingForShared, 1);
    expect(handed, ['own']);
    expect(staging.listSync().length, 1, reason: 'only the own copy');
  });

  test('a_slow_download_that_moves_gets_through', () async {
    // 300 ms in all, three times the limit, but never 100 ms without a word.
    library.moving['s'] = 5;

    final counts = await run();

    expect(counts.waitingForShared, 0);
    expect(handed, containsAll(['own', 's']));
  });

  test('a_video_has_a_longer_limit_than_a_photo', () async {
    library.trip = [_asset('s'), _video('v')];
    library.slow.addAll({
      's': const Duration(milliseconds: 300),
      'v': const Duration(milliseconds: 300),
    });

    final counts = await run();

    expect(counts.waitingForShared, 1);
    expect(handed, containsAll(['own', 'v']));
    expect(handed, isNot(contains('s')));
  });

  test('an_item_removed_from_the_album_stops_waiting', () async {
    library.openFails['s'] = StateError('cloud');
    await run();
    library.trip = [];

    final counts = await run();

    expect(counts.waitingForShared, 0);
    expect(await row('s'), isNull);
  });

  test('a_failed_listing_drops_nothing', () async {
    library.openFails['s'] = StateError('cloud');
    await run();

    library.listingFails = true;
    await run();
    expect(await row('s'), isNotNull);
    expect(handed, contains('own'), reason: 'the library is not held up');

    library
      ..listingFails = false
      ..trip = []
      ..level = LibraryAccess.limited;
    await run();
    expect(await row('s'), isNotNull);
  });

  group('an item of the own library', () {
    Future<LedgerStatusSnapshot> status() =>
        ledger.readStatus('dev-1', listLimit: 10, includeVideos: true);

    test('a_read_that_does_not_end_waits_and_holds_nothing_up', () async {
      library.own = [_asset('stuck'), _asset('own')];
      library.hangs.add('stuck');

      final counts = await run();

      expect((counts.waitingForOriginal, counts.waitingForShared), (1, 0));
      expect(handed, containsAll(['own', 's']));
      expect((await row('stuck'))!.lastProblem, 'original-unavailable');

      library.hangs.clear();
      await run();
      expect(handed, contains('stuck'));
    });

    test('one_the_phone_says_nothing_about_is_named_as_waiting', () async {
      library.unnamed.add('own');

      final counts = await run();

      expect((counts.waitingForOriginal, counts.skippedStale), (1, 0));
      expect((await row('own'))!.lastProblem, 'original-unavailable');
      library.unnamed.clear();
      await run();
      expect(handed, contains('own'));
    });

    test('one_gone_before_it_was_sent_no_longer_waits', () async {
      library.own = [_asset('gone'), _asset('own')];
      library.openFails['gone'] = const LibraryOriginalUnavailable();
      await run();
      expect(await row('gone'), isNotNull);

      library.own = [_asset('own')];
      await run();

      expect(await row('gone'), isNull);
      expect(
        (await status()).openRows.map((r) => r.localId),
        isNot(contains('gone')),
      );
    });

    test('one_not_listed_waits_on_without_the_whole_library', () async {
      library.own = [_asset('gone'), _asset('own')];
      library.openFails['gone'] = const LibraryOriginalUnavailable();
      await run();
      library.own = [_asset('own')];

      library.level = LibraryAccess.limited;
      await run();
      expect(await row('gone'), isNotNull);
    });

    test('one_gone_does_not_wait_for_a_shared_album_to_be_listed', () async {
      library.own = [_asset('gone'), _asset('own')];
      library.openFails['gone'] = const LibraryOriginalUnavailable();
      await run();
      library
        ..own = [_asset('own')]
        ..listingFails = true;

      await run();

      expect(await row('gone'), isNull);
    });

    test('one_that_failed_and_is_gone_is_forgotten', () async {
      library.own = [_asset('gone'), _asset('own')];
      library.openFails['gone'] = StateError('damaged');
      for (var i = 0; i < BackupLedger.maxAttempts; i++) {
        await run();
      }
      expect((await row('gone'))!.status, 'failed');

      library.own = [_asset('own')];
      await run();

      expect(await row('gone'), isNull);
    });

    test('one_changed_after_its_backup_and_gone_is_backed_up', () async {
      const key = AssetKey(
        deviceId: 'dev-1',
        localId: 'gone',
        resource: 'photo',
      );
      library.own = [_asset('gone'), _asset('own')];
      await run();
      await ledger.markLinking(key);
      await ledger.markDone(
        key,
        fileId: 'stube:files:file:1',
        fileName: 'gone.jpg',
      );
      final sent = (await row('gone'))!.fileBlake3;
      final changed = LibraryAsset(
        localId: 'gone',
        kind: LibraryKind.photo,
        originalName: 'gone.jpg',
        modifiedAt: _t0.add(const Duration(days: 1)),
      );
      library.own = [changed, _asset('own')];
      library.openFails['gone'] = const LibraryOriginalUnavailable();
      await run();
      expect((await row('gone'))!.status, 'hashing');

      library.own = [_asset('own')];
      await run();

      final settled = (await row('gone'))!;
      expect((settled.status, settled.lastProblem), ('done', null));
      expect((settled.fileId, settled.blake3), ('stube:files:file:1', sent));

      // Taken back out of the trash, its change still has to be sent.
      library.own = [changed, _asset('own')];
      final counts = await run();
      expect(counts.waitingForOriginal, 1);
    });
  });
}
