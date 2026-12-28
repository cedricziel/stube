// A library is listed without its names: on an iPhone each name is two reads of the asset's
// resources, about 10 ms an asset, so a scan, a count and a run over a library that is up to date
// must not ask for any, and a run asks for the names of what it backs up, once an asset.

import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/library_scan.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/since_library_source.dart';

import 'support/fake_photo_library_platform.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');

base class _ListingPlatform implements ListingPhotoLibraryPlatform {
  _ListingPlatform(List<PlatformAsset> library, {PlatformPermission? state})
    : _inner = FakePhotoLibraryPlatform(
        library,
        state: state ?? PlatformPermission.authorized,
      );

  final FakePhotoLibraryPlatform _inner;

  List<String> get calls => _inner.calls;

  @override
  Future<PlatformPermission> permission() => _inner.permission();

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) => _inner.assetPage(page: page, size: size);

  @override
  Future<List<PlatformAsset>> listingPage({
    required int page,
    required int size,
  }) async {
    final all = await _inner.assetPage(page: page, size: size);
    calls.add('listing:$page:$size');
    return [
      for (final a in all)
        PlatformAsset(
          id: a.id,
          kind: a.kind,
          title: '',
          modifiedAt: a.modifiedAt,
          createdAt: a.createdAt,
          isLivePhoto: a.isLivePhoto,
        ),
    ];
  }

  @override
  Future<PlatformAsset?> named(String id) async {
    calls.add('named:$id');
    return _inner.library.where((a) => a.id == id).firstOrNull;
  }
}

final class _SharedPlatform extends _ListingPlatform
    implements SharedAlbumPhotoLibraryPlatform {
  _SharedPlatform(this.shared) : super(const []);

  final Map<String, List<String>> shared;

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => [
    for (final MapEntry(:key, :value) in shared.entries)
      LibraryAlbum(id: key, name: key, count: value.length),
  ];

  @override
  Future<List<PlatformAsset>> sharedAlbumPage(
    String albumId, {
    required int page,
    required int size,
  }) async => [
    for (final id
        in (shared[albumId] ?? const <String>[]).skip(page * size).take(size))
      PlatformAsset(
        id: id,
        kind: LibraryKind.photo,
        title: '',
        modifiedAt: DateTime.utc(2026),
      ),
  ];
}

/// A source that lists without names and names an asset on request, counting both.
final class _LazySource implements LibraryListingSource {
  _LazySource(this.library);

  final List<LibraryAsset> library;
  final named_ = <String>[];
  var assetsRead = 0;

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  @override
  Stream<LibraryAsset> assets() async* {
    assetsRead++;
    yield* Stream.fromIterable(library);
  }

  @override
  Stream<LibraryListing> listing() async* {
    for (final a in library) {
      yield LibraryListing(
        localId: a.localId,
        kind: a.kind,
        modifiedAt: a.modifiedAt,
        takenAt: a.takenAt,
        resources: [for (final r in resourcesOf(a)) r.resource],
      );
    }
  }

  @override
  Future<LibraryAsset?> named(String localId) async {
    named_.add(localId);
    return library.where((a) => a.localId == localId).firstOrNull;
  }

  @override
  Stream<List<int>> open(String localId, String resource) =>
      Stream.value([1, 2, 3, localId.length]);
}

LibraryAsset _photo(int n, {bool live = false, DateTime? takenAt}) =>
    LibraryAsset(
      localId: 'p$n',
      kind: LibraryKind.photo,
      originalName: 'IMG_$n.HEIC',
      modifiedAt: DateTime.utc(2026, 3, n),
      takenAt: takenAt,
      pairedVideoName: live ? 'IMG_$n.MOV' : null,
    );

void main() {
  test('a shared item in two albums is listed once, page by page', () async {
    final source = PhotoManagerLibrarySource(
      _SharedPlatform({
        'trip': ['1', '2', '3'],
        'family': ['3', '4'],
      }),
      pageSize: 2,
    );

    expect(
      await source
          .sharedListing({'trip', 'family', 'gone'})
          .map((a) => a.localId)
          .toList(),
      ['1', '2', '3', '4'],
    );
    expect((await source.sharedAlbums()).map((a) => a.id), ['trip', 'family']);
  });

  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  group('the platform listing', () {
    test('lists_with_no_name_asked_and_the_resources_of_assets', () async {
      final platform = _ListingPlatform([
        photo('a', 'IMG_1.HEIC', livePhoto: true),
        video('b', 'VID_2.MOV'),
        photo('c', 'IMG_3.HEIC'),
      ]);
      final source = PhotoManagerLibrarySource(platform);

      final listed = await source.listing().toList();
      final named = await source.assets().toList();

      expect(listed.map((l) => l.localId), ['a', 'b', 'c']);
      expect(
        [for (final l in listed) l.resources],
        [
          for (final a in named) [for (final r in resourcesOf(a)) r.resource],
        ],
        reason: 'the same resources as the named assets have',
      );
      expect(listed.every((l) => l.asset == null), isTrue);
      expect(
        platform.calls.where((c) => c.startsWith('named')),
        isEmpty,
        reason: 'listing asks for no name',
      );
      expect(platform.calls.where((c) => c.startsWith('page')), isNotEmpty);
    });

    test('an_asset_is_named_on_request_and_a_gone_one_is_null', () async {
      final platform = _ListingPlatform([photo('a', 'IMG_1.HEIC')]);
      final source = PhotoManagerLibrarySource(platform);

      final found = await source.named('a');

      expect(found?.originalName, 'IMG_1.HEIC');
      expect(await source.named('missing'), isNull);
    });

    test('a_platform_without_a_lazy_listing_lists_from_its_assets', () async {
      final platform = FakePhotoLibraryPlatform([photo('a', 'IMG_1.HEIC')]);
      final source = PhotoManagerLibrarySource(platform);

      final listed = await source.listing().toList();

      expect(listed.single.asset?.originalName, 'IMG_1.HEIC');
      expect(await source.named('a'), isNull);
    });

    test('a_listing_has_no_access_without_permission', () async {
      final platform = _ListingPlatform([
        photo('a', 'IMG_1.HEIC'),
      ], state: PlatformPermission.denied);

      expect(
        await PhotoManagerLibrarySource(platform).listing().toList(),
        isEmpty,
      );
      expect(platform.calls, ['permission']);
    });
  });

  group('a source range', () {
    test('judges_a_listing_by_the_same_date_as_an_asset', () async {
      final inner = _LazySource([
        _photo(1, takenAt: DateTime.utc(2026, 1, 1)),
        _photo(2, takenAt: DateTime.utc(2026, 6, 1)),
      ]);
      final since = SinceLibrarySource(inner, DateTime.utc(2026, 3, 1));

      expect((await since.listing().toList()).map((l) => l.localId), ['p2']);
      expect((await since.assets().toList()).map((a) => a.localId), ['p2']);
      expect(inner.named_, isEmpty);
    });
  });

  group('a run', () {
    late BackupLedger ledger;
    late Directory staging;

    setUp(() async {
      ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
      await ledger.registerDevice(
        id: 'dev-1',
        owner: _scope,
        household: 'h1',
        name: 'Phone',
        createdAt: DateTime.utc(2026, 3, 1),
      );
      staging = Directory.systemTemp.createTempSync('listing_stage');
    });
    tearDown(() async {
      await ledger.close();
      staging.deleteSync(recursive: true);
    });

    Future<StagePassOutcome> stage(
      LibrarySource source,
      List<StagedBackupItem> handed,
    ) => stageBackup(
      source: source,
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: () async => 100 << 30,
      onStaged: (item) async => handed.add(item),
    );

    test('a_scan_records_the_library_without_asking_for_a_name', () async {
      final source = _LazySource([_photo(1, live: true), _photo(2)]);

      final outcome = await scanLibrary(source, ledger, 'dev-1');

      expect((outcome as ScanCompleted).summary.added, 3);
      expect(source.named_, isEmpty);
      expect(source.assetsRead, 0);
    });

    test('the_count_of_what_is_not_recorded_asks_for_no_name', () async {
      final source = _LazySource([_photo(1, live: true), _photo(2), _photo(3)]);
      await scanLibrary(_LazySource([_photo(1, live: true)]), ledger, 'dev-1');

      final count = await countNotRecorded(
        source,
        ledger,
        'dev-1',
        includeVideos: true,
      );

      expect(count, 2, reason: 'p2 and p3 have no row; p1 is recorded');
      expect(source.named_, isEmpty);
      expect(source.assetsRead, 0, reason: 'nothing was read with names');
    });

    test(
      'names_are_asked_for_what_is_staged_once_an_asset_and_for_nothing_else',
      () async {
        final source = _LazySource([_photo(1, live: true), _photo(2)]);
        final handed = <StagedBackupItem>[];

        final outcome = await stage(source, handed);

        expect((outcome as StageFinished).counts.staged, 3);
        expect(handed.map((i) => i.uploadName), [
          'IMG_1.HEIC',
          'IMG_1.MOV',
          'IMG_2.HEIC',
        ]);
        expect(source.named_, [
          'p1',
          'p2',
        ], reason: 'a Live Photo is named once for both of its files');

        // Everything is handed over now: the next pass names nothing.
        for (final item in handed) {
          await item.staged.discard();
        }
        source.named_.clear();
        final again = await stage(source, <StagedBackupItem>[]);

        expect((again as StageFinished).counts.staged, 0);
        expect(source.named_, isEmpty);
      },
    );

    test(
      'an_asset_with_no_name_any_more_is_skipped_and_stays_pending',
      () async {
        final source = _LazySource([_photo(1)]);
        await scanLibrary(source, ledger, 'dev-1');
        source.library.clear();
        final both = _ForgottenAfterListing(source);
        final handed = <StagedBackupItem>[];

        final outcome = await stage(both, handed);

        expect((outcome as StageFinished).counts.skippedStale, 1);
        expect(handed, isEmpty);
        final row = await ledger.asset(
          AssetKey(deviceId: 'dev-1', localId: 'p1', resource: 'photo'),
        );
        expect(row!.status, 'pending', reason: 'nothing was started on it');
      },
    );
  });
}

/// Lists an asset that [named] no longer finds.
final class _ForgottenAfterListing implements LibraryListingSource {
  _ForgottenAfterListing(this._inner);

  final _LazySource _inner;

  @override
  Future<LibraryAccess> access() => _inner.access();

  @override
  Stream<LibraryAsset> assets() => const Stream.empty();

  @override
  Stream<LibraryListing> listing() async* {
    yield LibraryListing(
      localId: 'p1',
      kind: LibraryKind.photo,
      modifiedAt: DateTime.utc(2026, 3, 1),
      resources: const ['photo'],
    );
  }

  @override
  Future<LibraryAsset?> named(String localId) async => null;

  @override
  Stream<List<int>> open(String localId, String resource) =>
      throw StateError('nothing may be opened');
}
