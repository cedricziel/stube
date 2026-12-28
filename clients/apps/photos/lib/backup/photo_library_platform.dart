import 'library_source.dart';

/// What the operating system says about the app's photo-library permission.
///
/// The values are the platform's own, kept apart from [LibraryAccess] so the
/// adapter owns the mapping and a test can cover every one.
enum PlatformPermission {
  /// The person has not been asked.
  notDetermined,

  /// A policy forbids access and the person cannot change it.
  restricted,

  /// The person refused.
  denied,

  /// The person allowed the whole library.
  authorized,

  /// The person allowed a selection.
  limited,
}

/// One asset as the platform reports it, in plain fields.
final class PlatformAsset {
  /// An asset [id] of [kind] named [title].
  const PlatformAsset({
    required this.id,
    required this.kind,
    required this.title,
    required this.modifiedAt,
    this.createdAt,
    this.isLivePhoto = false,
    this.renditionName,
  });

  /// The platform's asset id (Android MediaStore `_id`, iOS
  /// `localIdentifier`).
  final String id;

  /// Photo or video; the platform seam returns nothing else.
  final LibraryKind kind;

  /// The main resource's file name; empty when the platform has none.
  final String title;

  /// When the platform last modified the asset, in UTC.
  final DateTime modifiedAt;

  /// When the media was taken, in UTC, if the platform knows.
  final DateTime? createdAt;

  /// Whether the asset is a Live Photo (iOS only; Android is always false).
  final bool isLivePhoto;

  /// The file name of the current rendition of an edited asset (iOS only).
  final String? renditionName;
}

/// The two things the backup reads from the operating system's photo library.
///
/// Nothing here can ask the person for access, so a caller cannot prompt by
/// accident: asking is a screen's decision (mobile-apps 15.2), not the scan's.
abstract interface class PhotoLibraryPlatform {
  /// The permission as it stands now, without prompting.
  Future<PlatformPermission> permission();

  /// Page [page] (from 0) of [size] photos and videos, newest first by the
  /// platform's creation date (approximately: Android's is when the item
  /// entered MediaStore); an empty list past the end. Every asset the person
  /// allowed appears, whatever its dates, size or duration.
  Future<List<PlatformAsset>> assetPage({required int page, required int size});
}

/// A platform that can list its assets without the names that cost a call per asset, and name one
/// asset on request (an iPhone: each name is two reads of the asset's resources).
abstract interface class ListingPhotoLibraryPlatform
    implements PhotoLibraryPlatform {
  /// Like [assetPage], but with an empty [PlatformAsset.title] and no rendition name.
  Future<List<PlatformAsset>> listingPage({
    required int page,
    required int size,
  });

  /// The asset [id] with its names, or null when it is gone.
  Future<PlatformAsset?> named(String id);
}

/// A platform that knows the albums of the library. Both calls are for an app that may read it.
abstract interface class AlbumPhotoLibraryPlatform
    implements PhotoLibraryPlatform {
  /// The albums, without the one that holds everything and without what is not the person's own
  /// library (cloud-shared and hidden). Where the phone knows of empty albums they are listed
  /// with a count of 0.
  Future<List<LibraryAlbum>> albums();

  /// The ids of the assets in any of [albumIds], read [size] at a time; an unknown id adds
  /// nothing.
  Future<Set<String>> assetsInAlbums(Set<String> albumIds, {required int size});
}

/// A platform with iCloud Shared Albums, which [AlbumPhotoLibraryPlatform] leaves out.
abstract interface class SharedAlbumPhotoLibraryPlatform
    implements PhotoLibraryPlatform {
  /// The shared albums, as far as the app may see.
  Future<List<LibraryAlbum>> sharedAlbums();

  /// Page [page] (from 0) of [size] items of the shared album [albumId], without names; an empty
  /// list past the end and for an unknown id.
  Future<List<PlatformAsset>> sharedAlbumPage(
    String albumId, {
    required int page,
    required int size,
  });
}

/// A platform that can tell from a few calls whether the library changed.
abstract interface class StampingPhotoLibraryPlatform
    implements PhotoLibraryPlatform {
  /// The number of items with the id and time of the one changed last.
  Future<String> newestChange();
}
