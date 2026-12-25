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

final class _Library implements LibraryAlbumSource, SharedAlbumSource {
  var own = [_asset('own')];
  var trip = [_asset('s')];
  var level = LibraryAccess.full;

  /// What opening or naming an id does instead of working.
  final openFails = <String, Object>{};
  final hangs = <String>{};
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
        resources: const ['photo'],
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
      retrySharedNow: backUpNow,
      clock: () => now,
      sharedReadTimeout: const Duration(milliseconds: 100),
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
}
