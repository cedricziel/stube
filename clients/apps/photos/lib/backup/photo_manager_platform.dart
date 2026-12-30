import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, visibleForTesting;
import 'package:photo_manager/photo_manager.dart';

import 'library_source.dart';
import 'photo_kit_content.dart';
import 'photo_library_platform.dart';

/// [PhotoLibraryPlatform] over the `photo_manager` plugin.
///
/// This is the only file that imports the plugin. Its channel traffic is pinned
/// by `photo_manager_platform_test.dart`; what the OS then does (prompts,
/// limited access, Live Photo flags, order) is a device check
/// (clients/TESTING.md, "Photos library access").
///
/// * The permission is read with `getPermissionState`, which never prompts.
///   `IosAccessLevel.readWrite` is the only level that reports a read
///   permission (`addOnly` cannot read); the app never writes. No
///   `ACCESS_MEDIA_LOCATION` is requested (mobile-apps 12.2, 15.2).
/// * On Android the permission read may need an `Activity`, so it can fail
///   from a background isolate. That is a platform failure and nothing more:
///   this class never calls `setIgnorePermissionCheck`, which would skip the
///   check and let a later call fail unpredictably. How a background run reads
///   the library is decided with the scheduler (mobile-apps 15.x).
/// * Assets come from the all-photos path, images and videos only
///   (`RequestType.common`), ordered by creation date, newest first. On
///   Android that date is MediaStore's `DATE_ADDED` (when the item entered the
///   store, not when it was taken), so the order is approximately newest
///   first. Android file names need `needTitle`; iOS names come from the
///   `title` the plugin sends or else `titleAsync`
///   (`PHAssetResource.originalFilename`).
/// * The filter is built on every call and keeps every asset the plugin's
///   defaults would drop silently: items without a creation date or created
///   after the filter was first built, unknown image sizes, videos of unknown
///   or very long duration.
/// * Known gap: hidden iOS assets are not listed, because PhotoKit's default
///   fetch excludes them (`includeHiddenAssets` is the plugin's switch). Hidden
///   photos are therefore not backed up until a product decision is made.
final class PhotoManagerPlatform
    implements
        ListingPhotoLibraryPlatform,
        AlbumPhotoLibraryPlatform,
        SharedAlbumPhotoLibraryPlatform,
        StampingPhotoLibraryPlatform {
  /// The system photo library.
  const PhotoManagerPlatform({this.titleLookup, this.kit = const PhotoKit()});

  /// The PhotoKit calls that name an edited iOS asset's rendition.
  final PhotoKit kit;

  /// Replaces `titleAsync` for assets the plugin sent no title for (tests).
  final Future<String> Function(AssetEntity)? titleLookup;

  static const _permission = PermissionRequestOption(
    iosAccessLevel: IosAccessLevel.readWrite,
    androidPermission: AndroidPermission(
      type: RequestType.common,
      mediaLocation: false,
    ),
  );

  /// Every photo and video, whatever its dates, size or duration. A new group
  /// per call: the plugin stamps "now" into its date conditions when it is
  /// built, and a kept instance would carry that moment forever.
  static FilterOptionGroup _filter({
    bool titles = true,
    OrderOptionType order = OrderOptionType.createDate,
  }) {
    final anyDate = DateTimeCond.def().copyWith(ignore: true);
    const anySize = SizeConstraint(ignoreSize: true);
    return FilterOptionGroup(
      imageOption: FilterOption(needTitle: titles, sizeConstraint: anySize),
      videoOption: FilterOption(
        needTitle: titles,
        sizeConstraint: anySize,
        durationConstraint: const DurationConstraint(
          allowNullable: true,
          max: Duration(days: 36500),
        ),
      ),
      createTimeCond: anyDate,
      updateTimeCond: anyDate,
      orders: [OrderOption(type: order)],
    );
  }

  // iOS: the person's own albums and the system's albums of their own library. Named one by one,
  // because `any` also means cloud-shared albums, the hidden album and the whole library.
  static const _albumPaths = PMPathFilter(
    darwin: PMDarwinPathFilter(
      subType: [
        PMDarwinAssetCollectionSubtype.albumRegular,
        PMDarwinAssetCollectionSubtype.albumSyncedEvent,
        PMDarwinAssetCollectionSubtype.albumSyncedFaces,
        PMDarwinAssetCollectionSubtype.albumSyncedAlbum,
        PMDarwinAssetCollectionSubtype.albumImported,
        PMDarwinAssetCollectionSubtype.smartAlbumFavorites,
        PMDarwinAssetCollectionSubtype.smartAlbumVideos,
        PMDarwinAssetCollectionSubtype.smartAlbumScreenshots,
        PMDarwinAssetCollectionSubtype.smartAlbumScreenRecordings,
        PMDarwinAssetCollectionSubtype.smartAlbumSelfPortraits,
        PMDarwinAssetCollectionSubtype.smartAlbumLivePhotos,
        PMDarwinAssetCollectionSubtype.smartAlbumPanoramas,
        PMDarwinAssetCollectionSubtype.smartAlbumBursts,
        PMDarwinAssetCollectionSubtype.smartAlbumTimelapses,
        PMDarwinAssetCollectionSubtype.smartAlbumSlomoVideos,
        PMDarwinAssetCollectionSubtype.smartAlbumDepthEffect,
        PMDarwinAssetCollectionSubtype.smartAlbumAnimated,
        PMDarwinAssetCollectionSubtype.smartAlbumLongExposures,
        PMDarwinAssetCollectionSubtype.smartAlbumRAW,
        PMDarwinAssetCollectionSubtype.smartAlbumCinematic,
      ],
    ),
  );

  static const _sharedPaths = PMPathFilter(
    darwin: PMDarwinPathFilter(
      type: [PMDarwinAssetCollectionType.album],
      subType: [PMDarwinAssetCollectionSubtype.albumCloudShared],
    ),
  );

  static Future<List<AssetPathEntity>> _sharedPathList(PMFilter filterOption) =>
      PhotoManager.getAssetPathList(
        hasAll: false,
        type: RequestType.common,
        filterOption: filterOption,
        pathFilterOption: _sharedPaths,
      );

  // Only an iPhone has them; Android would answer every folder.
  Future<List<AssetPathEntity>> _sharedAlbumPaths() async =>
      defaultTargetPlatform == TargetPlatform.iOS
      ? _sharedPathList(_filter(titles: false))
      : const [];

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async =>
      _libraryAlbums(await _sharedAlbumPaths());

  @override
  Future<List<PlatformAsset>> sharedAlbumPage(
    String albumId, {
    required int page,
    required int size,
  }) async {
    final path = (await _sharedAlbumPaths())
        .where((p) => p.id == albumId)
        .firstOrNull;
    if (path == null) return const [];
    final entities = await path.getAssetListPaged(page: page, size: size);
    return [for (final entity in entities) await _asset(entity, named: false)];
  }

  Future<List<AssetPathEntity>> _albumPathList() =>
      PhotoManager.getAssetPathList(
        hasAll: false,
        type: RequestType.common,
        filterOption: _filter(titles: false),
        pathFilterOption: _albumPaths,
      );

  /// Whether [path] is one of the iPhone's smart albums. An Android folder never is.
  @visibleForTesting
  static bool isAutomaticGroup(AssetPathEntity path) =>
      path.albumTypeEx?.darwin?.type == PMDarwinAssetCollectionType.smartAlbum;

  @override
  Future<List<LibraryAlbum>> albums() async =>
      _libraryAlbums(await _albumPathList());

  Future<List<LibraryAlbum>> _libraryAlbums(List<AssetPathEntity> paths) async {
    final albums = <LibraryAlbum>[];
    for (final path in paths) {
      final count = await path.assetCountAsync;
      final cover = count == 0
          ? const <AssetEntity>[]
          : await path.getAssetListRange(start: 0, end: 1);
      albums.add(
        LibraryAlbum(
          id: path.id,
          name: path.name,
          count: count,
          coverId: cover.firstOrNull?.id,
          automatic: isAutomaticGroup(path),
        ),
      );
    }
    return albums;
  }

  @override
  Future<Set<String>> assetsInAlbums(
    Set<String> albumIds, {
    required int size,
  }) async {
    final ids = <String>{};
    for (final path in await _albumPathList()) {
      if (!albumIds.contains(path.id)) continue;
      for (var page = 0; ; page++) {
        final batch = await path.getAssetListPaged(page: page, size: size);
        ids.addAll([for (final entity in batch) entity.id]);
        if (batch.length < size) break;
      }
    }
    return ids;
  }

  Future<String> _title(AssetEntity entity) async {
    final title = entity.title;
    if (title != null && title.isNotEmpty) return title;
    return (titleLookup ?? (e) => e.titleAsync)(entity);
  }

  // Only PhotoKit keeps the original beside an edit, under a name of its own.
  Future<String?> _renditionName(AssetEntity entity) async {
    if (defaultTargetPlatform != TargetPlatform.iOS) return null;
    if (!await kit.isEdited(entity)) return null;
    final name = await kit.currentName(entity, pairedVideo: false);
    return namesNoRendition(name) ? null : name;
  }

  @override
  Future<PlatformPermission> permission() async {
    final state = await PhotoManager.getPermissionState(
      requestOption: _permission,
    );
    return switch (state) {
      PermissionState.notDetermined => PlatformPermission.notDetermined,
      PermissionState.restricted => PlatformPermission.restricted,
      PermissionState.denied => PlatformPermission.denied,
      PermissionState.authorized => PlatformPermission.authorized,
      PermissionState.limited => PlatformPermission.limited,
    };
  }

  @override
  Future<String> newestChange() async {
    final paths = await PhotoManager.getAssetPathList(
      onlyAll: true,
      type: RequestType.common,
      filterOption: _filter(titles: false, order: OrderOptionType.updateDate),
    );
    if (paths.isEmpty) return '0';
    final count = await paths.first.assetCountAsync;
    if (count == 0) return '0';
    final newest = await paths.first.getAssetListRange(start: 0, end: 1);
    return '$count:${newest.firstOrNull?.id}:'
        '${newest.firstOrNull?.modifiedDateSecond}';
  }

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    final entities = await _entities(page, size, titles: true);
    return [for (final entity in entities) await _asset(entity, named: true)];
  }

  @override
  Future<List<PlatformAsset>> listingPage({
    required int page,
    required int size,
  }) async {
    final entities = await _entities(page, size, titles: false);
    return [for (final entity in entities) await _asset(entity, named: false)];
  }

  @override
  Future<PlatformAsset?> named(String id) async {
    final entity = await AssetEntity.fromId(id);
    return entity == null ? null : _asset(entity, named: true);
  }

  Future<List<AssetEntity>> _entities(
    int page,
    int size, {
    required bool titles,
  }) async {
    final paths = await PhotoManager.getAssetPathList(
      onlyAll: true,
      type: RequestType.common,
      filterOption: _filter(titles: titles),
    );
    if (paths.isEmpty) return const [];
    return paths.first.getAssetListPaged(page: page, size: size);
  }

  Future<PlatformAsset> _asset(
    AssetEntity entity, {
    required bool named,
  }) async => PlatformAsset(
    id: entity.id,
    kind: entity.type == AssetType.video
        ? LibraryKind.video
        : LibraryKind.photo,
    title: named ? await _title(entity) : '',
    modifiedAt: _utc(entity.modifiedDateSecond) ?? _epoch,
    createdAt: _utc(entity.createDateSecond),
    isLivePhoto: entity.isLivePhoto,
    renditionName: named ? await _renditionName(entity) : null,
  );
}

/// What the plugin sends when a date is unknown: no value or exactly 0 (PhotoKit
/// messages a nil date and gets 0; MediaStore stores 0). A pre-1970 date is a
/// negative number of seconds and is real. A true instant of 1970-01-01T00:00Z
/// cannot be told from "unknown" in the plugin's data and counts as unknown.
final _epoch = DateTime.fromMillisecondsSinceEpoch(0, isUtc: true);

DateTime? _utc(int? seconds) => seconds == null || seconds == 0
    ? null
    : DateTime.fromMillisecondsSinceEpoch(seconds * 1000, isUtc: true);
