import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_library_platform.dart';

/// A platform the test controls; records every call so a test can prove what
/// was (and was not) asked of it.
final class FakePhotoLibraryPlatform implements PhotoLibraryPlatform {
  FakePhotoLibraryPlatform(
    this.library, {
    this.state = PlatformPermission.authorized,
    this.permissionFailure,
    this.pageFailure,
    this.failOnPage = 0,
  });

  /// Newest first, as the contract requires.
  final List<PlatformAsset> library;
  PlatformPermission state;
  Object? permissionFailure;
  Object? pageFailure;

  /// The page whose request throws [pageFailure].
  int failOnPage;

  /// Every call, in order: `permission` or `page:<n>:<size>`.
  final List<String> calls = [];

  @override
  Future<PlatformPermission> permission() async {
    calls.add('permission');
    final f = permissionFailure;
    if (f != null) throw f;
    return state;
  }

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    calls.add('page:$page:$size');
    final f = pageFailure;
    if (f != null && page == failOnPage) throw f;
    final start = page * size;
    if (start >= library.length) return const [];
    final end = start + size > library.length ? library.length : start + size;
    return library.sublist(start, end);
  }
}

/// A photo taken at [takenAt] and last modified at [modifiedAt].
PlatformAsset photo(
  String id,
  String title, {
  DateTime? takenAt,
  DateTime? modifiedAt,
  bool livePhoto = false,
}) => PlatformAsset(
  id: id,
  kind: LibraryKind.photo,
  title: title,
  modifiedAt: modifiedAt ?? DateTime.utc(2026, 3, 2),
  createdAt: takenAt,
  isLivePhoto: livePhoto,
);

/// A video taken at [takenAt].
PlatformAsset video(String id, String title, {DateTime? takenAt}) =>
    PlatformAsset(
      id: id,
      kind: LibraryKind.video,
      title: title,
      modifiedAt: DateTime.utc(2026, 3, 2),
      createdAt: takenAt,
    );
