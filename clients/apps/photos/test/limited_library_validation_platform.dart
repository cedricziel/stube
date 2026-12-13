import 'package:photos/backup/photo_library_platform.dart';

/// Adds a test-target-only check at the boundary immediately before each page
/// request. PhotoKit permission changes are not atomic with a subsequent query.
final class LimitedLibraryValidationPlatform implements PhotoLibraryPlatform {
  const LimitedLibraryValidationPlatform(this._delegate);

  final PhotoLibraryPlatform _delegate;

  @override
  Future<PlatformPermission> permission() => _delegate.permission();

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    if (await _delegate.permission() != PlatformPermission.limited) {
      throw const LimitedLibraryAccessChanged();
    }
    return _delegate.assetPage(page: page, size: size);
  }
}

/// Fixed, identifier-free refusal when the OS no longer reports limited access.
final class LimitedLibraryAccessChanged implements Exception {
  const LimitedLibraryAccessChanged();
}
