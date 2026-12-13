import 'package:photo_manager/photo_manager.dart';

import 'library_source.dart';
import 'photo_library_platform.dart';

/// [PhotoLibraryPlatform] over the `photo_manager` plugin.
///
/// This is the only file that imports the plugin, and the only one a device
/// can prove: a unit test cannot reach it without a platform channel.
///
/// * The permission is read with `getPermissionState`, which never prompts.
///   `IosAccessLevel.readWrite` is the only level that reports a read
///   permission (`addOnly` cannot read); the app never writes.
/// * On Android the call may need an `Activity`, so it can fail from a
///   background isolate; that is surfaced as a platform failure, not worked
///   around (mobile-apps 12.2 decides how a background run reads it).
/// * Assets come from the all-photos path, images and videos only, ordered by
///   creation date, newest first. Android file names need `needTitle`; iOS
///   names come from `titleAsync` (`PHAssetResource.originalFilename`).
/// * Hidden iOS assets and audio are not listed: the request type is
///   `RequestType.common`, so the plugin returns only images and videos and a
///   short page always means the end of the library.
final class PhotoManagerPlatform implements PhotoLibraryPlatform {
  /// The system photo library.
  const PhotoManagerPlatform();

  static const _permission = PermissionRequestOption(
    iosAccessLevel: IosAccessLevel.readWrite,
    androidPermission: AndroidPermission(
      type: RequestType.common,
      mediaLocation: false,
    ),
  );

  static final _filter = FilterOptionGroup(
    imageOption: const FilterOption(needTitle: true),
    videoOption: const FilterOption(needTitle: true),
    orders: const [OrderOption(type: OrderOptionType.createDate)],
  );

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
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    final paths = await PhotoManager.getAssetPathList(
      onlyAll: true,
      type: RequestType.common,
      filterOption: _filter,
    );
    if (paths.isEmpty) return const [];
    final entities = await paths.first.getAssetListPaged(
      page: page,
      size: size,
    );
    return [
      for (final entity in entities)
        PlatformAsset(
          id: entity.id,
          kind: entity.type == AssetType.video
              ? LibraryKind.video
              : LibraryKind.photo,
          title: await entity.titleAsync,
          modifiedAt: _utc(entity.modifiedDateSecond) ?? _epoch,
          createdAt: _utc(entity.createDateSecond),
          isLivePhoto: entity.isLivePhoto,
        ),
    ];
  }
}

final _epoch = DateTime.fromMillisecondsSinceEpoch(0, isUtc: true);

DateTime? _utc(int? seconds) => seconds == null || seconds <= 0
    ? null
    : DateTime.fromMillisecondsSinceEpoch(seconds * 1000, isUtc: true);
