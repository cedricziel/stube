import 'asset_model.dart';

/// What the person allowed the app to see of their photo library.
enum LibraryAccess {
  /// Every photo and video.
  full,

  /// Only the items the person selected.
  limited,

  /// The person refused.
  denied,

  /// A parental or device policy forbids access.
  restricted,

  /// The person has not been asked yet.
  notDetermined,
}

/// Whether a library asset is a photo or a video.
enum LibraryKind {
  /// A still image, possibly with a paired video or a RAW alternate.
  photo,

  /// A video.
  video,
}

/// One library asset, as a platform-neutral description.
final class LibraryAsset {
  /// An asset [localId] of [kind] whose current rendition is [originalName].
  ///
  /// [pairedVideoName] marks a Live Photo (the video next to the still) and
  /// [alternateName] a RAW+JPEG pair (the second file); a video has neither.
  /// The constructor's errors never repeat the values.
  LibraryAsset({
    required this.localId,
    required this.kind,
    required this.originalName,
    required this.modifiedAt,
    this.takenAt,
    this.renditionName,
    this.pairedVideoName,
    this.alternateName,
  }) {
    if (localId.isEmpty || originalName.isEmpty) {
      throw ArgumentError('an asset needs a local id and a file name');
    }
    if (kind == LibraryKind.video &&
        (pairedVideoName != null || alternateName != null)) {
      throw ArgumentError('a video has no paired video or alternate');
    }
  }

  /// The platform's asset id.
  final String localId;

  /// Photo or video.
  final LibraryKind kind;

  /// The file name of the asset's main resource, such as `IMG_1234.HEIC`.
  final String originalName;

  /// When the asset was last modified; an edit moves it.
  final DateTime modifiedAt;

  /// When the media was taken, if the platform knows.
  final DateTime? takenAt;

  /// The file name of the asset's current rendition when it differs from
  /// [originalName] (an edited iOS photo's `FullSizeRender.jpg`). Only its
  /// extension is used: the stem always comes from [originalName].
  final String? renditionName;

  /// The Live Photo video's file name, such as `IMG_1234.MOV`.
  final String? pairedVideoName;

  /// The second file of a RAW+JPEG pair.
  final String? alternateName;

  /// Whether this photo has a paired video.
  bool get isLivePhoto => pairedVideoName != null;

  /// This asset without its Live Photo video, for a backup that leaves videos out.
  LibraryAsset withoutPairedVideo() => pairedVideoName == null
      ? this
      : LibraryAsset(
          localId: localId,
          kind: kind,
          originalName: originalName,
          modifiedAt: modifiedAt,
          takenAt: takenAt,
          renditionName: renditionName,
          alternateName: alternateName,
        );
}

/// One library asset as listed: what a scan, a count and a date range need, and nothing that costs
/// the platform a call per asset (the file names; on an iPhone, two reads of the asset's resources
/// each). Its [resources] are the ones [resourcesOf] gives the same asset.
final class LibraryListing {
  /// A listed asset [localId] of [kind] with its [resources].
  const LibraryListing({
    required this.localId,
    required this.kind,
    required this.modifiedAt,
    required this.resources,
    this.takenAt,
    this.asset,
    this.sharedAlbums = const {},
  });

  /// The listing of an asset a source already knows by name.
  factory LibraryListing.of(LibraryAsset asset) => LibraryListing(
    localId: asset.localId,
    kind: asset.kind,
    modifiedAt: asset.modifiedAt,
    takenAt: asset.takenAt,
    resources: [for (final r in resourcesOf(asset)) r.resource],
    asset: asset,
  );

  /// The platform's asset id.
  final String localId;

  /// Photo or video.
  final LibraryKind kind;

  /// When the asset was last modified.
  final DateTime modifiedAt;

  /// When the media was taken, if the platform knows.
  final DateTime? takenAt;

  /// The ledger resources of the asset, such as `photo` and `paired_video`.
  final List<String> resources;

  /// The asset with its names, when the listing already had them; otherwise it is asked for with
  /// [LibraryListings.namedAsset] and only for what needs backing up.
  final LibraryAsset? asset;

  /// The ids of the ticked iCloud Shared Albums it is listed from; empty for the library's own.
  final Set<String> sharedAlbums;

  /// Whether it is listed from a shared album: its bytes may not be readable, and it then waits
  /// (mobile-apps A37).
  bool get shared => sharedAlbums.isNotEmpty;

  /// This listing as one of a shared album.
  LibraryListing asShared(Set<String> albumIds) => LibraryListing(
    localId: localId,
    kind: kind,
    modifiedAt: modifiedAt,
    takenAt: takenAt,
    resources: resources,
    asset: asset,
    sharedAlbums: albumIds,
  );

  /// The date that decides whether the asset is inside a backup's range.
  DateTime get date => takenAt ?? modifiedAt;

  /// This listing without a Live Photo's video.
  LibraryListing withoutPairedVideo() => LibraryListing(
    localId: localId,
    kind: kind,
    modifiedAt: modifiedAt,
    takenAt: takenAt,
    resources: [
      for (final r in resources)
        if (r != 'paired_video') r,
    ],
    asset: asset?.withoutPairedVideo(),
    sharedAlbums: sharedAlbums,
  );
}

/// A source that can list its assets without their names and name one on request.
abstract interface class LibraryListingSource implements LibrarySource {
  /// The assets the app may see, newest first, without the names ([LibraryListing.asset] null).
  Stream<LibraryListing> listing();

  /// The asset [localId] with its names, or null when it is gone or has none.
  Future<LibraryAsset?> named(String localId);
}

/// An album of the phone's library: an iPhone's own or system album, a folder of an Android's
/// media.
final class LibraryAlbum {
  /// The album [id] called [name], with [count] photos and videos.
  const LibraryAlbum({
    required this.id,
    required this.name,
    required this.count,
    this.coverId,
    this.automatic = false,
  });

  /// The platform's album id, which stays the same across runs.
  final String id;

  /// The name the phone shows.
  final String name;

  /// How many photos and videos it holds, as far as the app may see.
  final int count;

  /// The local id of the asset shown for it, when it has one.
  final String? coverId;

  /// Whether the phone puts it together by itself, as an iPhone does its "Videos" or
  /// "Favourites": it can be backed up, and never becomes an album in Stube.
  final bool automatic;
}

/// A source that knows the phone's albums.
abstract interface class LibraryAlbumSource implements LibraryListingSource {
  /// The albums that hold anything the app may see, and, where the phone knows of them, the
  /// empty ones with a count of 0. It never prompts.
  Future<List<LibraryAlbum>> albums();

  /// The local ids of the assets in any of [albumIds]; an unknown id adds nothing.
  Future<Set<String>> assetsInAlbums(Set<String> albumIds);
}

/// Stands for every iCloud Shared Album the phone has when a backup looks, instead of the ids of
/// ticked ones: what "All photos" covers (mobile-apps A40). It is never saved.
const everySharedAlbum = {_everyShared};

const _everyShared = '*';

/// Whether [ids] names the shared album [id], or every one.
bool namesSharedAlbum(Set<String> ids, String id) =>
    ids.contains(_everyShared) || ids.contains(id);

/// [ids], with [everySharedAlbum] replaced by the albums [source] has now.
Future<Set<String>> sharedAlbumIds(
  LibrarySource source,
  Set<String> ids,
) async {
  if (!ids.contains(_everyShared)) return ids;
  if (source is! SharedAlbumSource) return const {};
  return {for (final album in await source.sharedAlbums()) album.id};
}

/// A source that knows the iCloud Shared Albums (mobile-apps A37). Their items are not part of
/// [LibrarySource.assets].
abstract interface class SharedAlbumSource implements LibrarySource {
  /// The shared albums the app may see.
  Future<List<LibraryAlbum>> sharedAlbums();

  /// The assets of [albumIds], each once, without names; an unknown id adds nothing.
  Stream<LibraryListing> sharedListing(Set<String> albumIds);
}

/// The listing of any source.
extension LibraryListings on LibrarySource {
  /// The assets as listed: without names where the source can, else from [LibrarySource.assets].
  Stream<LibraryListing> listing() => switch (this) {
    final LibraryListingSource source => source.listing(),
    _ => assets().map(LibraryListing.of),
  };

  /// [listed] with its names: the ones it carries, else asked of the source; null when the
  /// source has none for it any more.
  Future<LibraryAsset?> namedAsset(LibraryListing listed) async =>
      listed.asset ?? await namedById(listed.localId);

  /// The asset [localId] with its names, when the source can name one on request.
  Future<LibraryAsset?> namedById(String localId) async => switch (this) {
    final LibraryListingSource source => await source.named(localId),
    _ => null,
  };
}

/// One resource of an asset that is backed up, with the name it is stored as.
final class LibraryResource {
  /// A [resource] (one of [ledgerResources]) stored as [fileName].
  const LibraryResource(this.resource, this.fileName);

  /// One of [ledgerResources].
  final String resource;

  /// The resource's file name.
  final String fileName;
}

/// The resources of [asset] that are backed up: the main one, a Live Photo's
/// video, a RAW+JPEG pair's second file. An edited asset is its current
/// rendition, named with the original stem and the rendition's extension.
List<LibraryResource> resourcesOf(LibraryAsset asset) => [
  LibraryResource(
    asset.kind == LibraryKind.video ? 'video' : 'photo',
    _currentName(asset.originalName, asset.renditionName),
  ),
  if (asset.pairedVideoName case final name?)
    LibraryResource('paired_video', name),
  if (asset.alternateName case final name?) LibraryResource('alternate', name),
];

/// Whether what PhotoKit calls an edited item's current resource is no rendition: the
/// adjustment data, or nothing. Then there is no edited version to copy.
bool namesNoRendition(String currentName) {
  final name = currentName.toLowerCase();
  return name.isEmpty || name.endsWith('.plist') || name.endsWith('.aae');
}

String _currentName(String originalName, String? renditionName) {
  final extension = renditionName == null ? null : _extensionOf(renditionName);
  if (extension == null) return originalName;
  final dot = _dotOf(originalName);
  return '${dot == null ? originalName : originalName.substring(0, dot)}$extension';
}

int? _dotOf(String name) {
  final dot = name.lastIndexOf('.');
  return dot <= 0 || dot == name.length - 1 ? null : dot;
}

String? _extensionOf(String name) {
  final dot = _dotOf(name);
  return dot == null ? null : name.substring(dot);
}

/// The name an edited asset is uploaded under: `<stem> (edited yyyy-mm-dd).<ext>`,
/// where the date is the calendar date of [editedAt] at [utcOffset] (the offset
/// in force at that instant, passed in so no machine zone is read here). The
/// name is deterministic, so two edits on one day collide. The link step
/// (mobile-apps 13.3) creates with `on_conflict: "fail"`; on a 409 name-conflict
/// it reads `existing`: the same blake3 means that file already holds the
/// content (record it, no new file), a different one repeats the create with
/// `on_conflict: "rename"` under its own idempotency key.
String editedName(
  String originalName,
  DateTime editedAt, {
  required Duration utcOffset,
}) {
  final local = editedAt.toUtc().add(utcOffset);
  String two(int n) => n.toString().padLeft(2, '0');
  final date =
      '${local.year.toString().padLeft(4, '0')}-${two(local.month)}-${two(local.day)}';
  final dot = _dotOf(originalName);
  if (dot == null) return '$originalName (edited $date)';
  return '${originalName.substring(0, dot)} (edited $date)${originalName.substring(dot)}';
}

/// The bytes of the library's resources; one implementation per platform.
abstract interface class LibraryContent {
  /// The bytes of [resource] of asset [localId].
  Stream<List<int>> open(String localId, String resource);
}

/// The device's photo library.
abstract interface class LibrarySource {
  /// The access the person granted.
  Future<LibraryAccess> access();

  /// The assets the app may see, newest first (by when the media was taken,
  /// or the nearest date the platform has), as a stream so a large library is
  /// never held in memory. Under
  /// [LibraryAccess.limited] these are only the selected items.
  Stream<LibraryAsset> assets();

  /// The bytes of [resource] of asset [localId]. A scan never calls this; the
  /// hashing step does, and only for resources that need backing up.
  Stream<List<int>> open(String localId, String resource);
}

/// The platform photo library failed. Carries no id, name or path, only the
/// runtime type of what was thrown.
final class LibraryPlatformFailed implements Exception {
  /// A platform failure whose cause had runtime type [causeType].
  const LibraryPlatformFailed(this.causeType);

  /// The cause's runtime type, never its message.
  final String causeType;

  @override
  String toString() => 'LibraryPlatformFailed';
}

/// This platform cannot say which albums the library has. Nothing falls back to the whole
/// library.
final class LibraryAlbumsUnsupported implements Exception {
  /// The fixed-code refusal.
  const LibraryAlbumsUnsupported();

  @override
  String toString() => 'LibraryAlbumsUnsupported';
}

/// A source cannot read content yet (mobile-apps 12.2).
final class LibraryOpenUnsupported implements Exception {
  /// The fixed-code refusal.
  const LibraryOpenUnsupported();

  @override
  String toString() => 'LibraryOpenUnsupported';
}

/// A library that can say cheaply, without reading every item, whether it changed.
abstract interface class ChangeStampSource implements LibrarySource {
  /// A value that differs once an item was added, removed or edited, or an album of [albums]
  /// gained or lost one. Null when it cannot tell.
  Future<String?> changeStamp(Set<String> albums);
}
