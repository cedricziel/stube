import 'library_source.dart';
import 'media_store_content.dart';
import 'photo_library_platform.dart';

/// The device's photo and video library, read through a [PhotoLibraryPlatform]
/// (in the app, `PhotoManagerPlatform`).
///
/// Read-only and non-prompting: it reports the permission it finds and lists
/// what that permission shows. Mapping rules:
///
/// * Permission: authorized is full, limited is limited; denied, restricted
///   and not determined keep their names.
/// * A Live Photo's video is named `<still stem>.MOV`. photo_manager exposes no
///   field for the video resource's own name, and its one route to it
///   (`titleAsyncWithSubtype`, darwin `filenameWithOptions:`) reads the
///   full-size paired video of an edited Live Photo first, whose
///   `originalFilename` is a rendition name, and costs a channel call per
///   asset. The name is therefore derived and the derivation is the gap to
///   close on a device (mobile-apps 12.2).
/// * No alternate (RAW+JPEG) and no rendition name: photo_manager cannot
///   enumerate an iOS asset's resources, and Android keeps a RAW and its JPEG
///   as two separate assets.
/// * An asset with no id or no file name cannot be recorded or named on the
///   server, so it is left out rather than failing the scan.
///
/// Without full or limited access [assets] is empty and the platform is asked
/// for nothing but the permission.
///
/// A library that changes between pages can repeat or skip an asset; both are
/// harmless because a scan is idempotent and the next one catches up.
final class PhotoManagerLibrarySource implements LibrarySource {
  /// A source over [platform] that reads [pageSize] assets at a time.
  PhotoManagerLibrarySource(this._platform, {this.pageSize = 200, this.content})
    : assert(pageSize > 0, 'pageSize must be positive');

  final PhotoLibraryPlatform _platform;

  /// Reads content on Android; without it nothing can be opened.
  final LibraryContent? content;

  /// How many assets one platform call returns.
  final int pageSize;

  @override
  Future<LibraryAccess> access() async {
    final PlatformPermission state;
    try {
      state = await _platform.permission();
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
    return switch (state) {
      PlatformPermission.authorized => LibraryAccess.full,
      PlatformPermission.limited => LibraryAccess.limited,
      PlatformPermission.denied => LibraryAccess.denied,
      PlatformPermission.restricted => LibraryAccess.restricted,
      PlatformPermission.notDetermined => LibraryAccess.notDetermined,
    };
  }

  @override
  Stream<LibraryAsset> assets() async* {
    // Enumerating without access would prompt on some platforms and fail on
    // others; the scan checks first too, this keeps a direct caller honest.
    final granted = await access();
    if (granted != LibraryAccess.full && granted != LibraryAccess.limited) {
      return;
    }
    for (var page = 0; ; page++) {
      final List<PlatformAsset> batch;
      try {
        batch = await _platform.assetPage(page: page, size: pageSize);
      } on Object catch (cause) {
        throw LibraryPlatformFailed(cause.runtimeType.toString());
      }
      for (final asset in batch) {
        if (asset.id.isEmpty || asset.title.isEmpty) continue;
        yield LibraryAsset(
          localId: asset.id,
          kind: asset.kind,
          originalName: asset.title,
          modifiedAt: asset.modifiedAt,
          takenAt: asset.createdAt,
          renditionName: asset.renditionName,
          pairedVideoName: asset.kind == LibraryKind.photo && asset.isLivePhoto
              ? _videoName(asset.title)
              : null,
        );
      }
      if (batch.length < pageSize) return;
    }
  }

  /// Reading content is the hashing step's job (mobile-apps 12.2). Only a
  /// source given Android [MediaStoreContent] can open anything; the others
  /// refuse.
  @override
  Stream<List<int>> open(String localId, String resource) => switch (content) {
    final reader? => reader.open(localId, resource),
    null => throw const LibraryOpenUnsupported(),
  };
}

String _videoName(String stillName) {
  final dot = stillName.lastIndexOf('.');
  final stem = dot <= 0 ? stillName : stillName.substring(0, dot);
  return '$stem.MOV';
}
