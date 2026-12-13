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

  /// The Live Photo video's file name, such as `IMG_1234.MOV`.
  final String? pairedVideoName;

  /// The second file of a RAW+JPEG pair.
  final String? alternateName;

  /// Whether this photo has a paired video.
  bool get isLivePhoto => pairedVideoName != null;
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
/// rendition, which is what the platform describes.
List<LibraryResource> resourcesOf(LibraryAsset asset) => [
  LibraryResource(
    asset.kind == LibraryKind.video ? 'video' : 'photo',
    asset.originalName,
  ),
  if (asset.pairedVideoName case final name?)
    LibraryResource('paired_video', name),
  if (asset.alternateName case final name?) LibraryResource('alternate', name),
];

/// The name an edited asset is uploaded under: `<stem> (edited yyyy-mm-dd).<ext>`,
/// where the date is the calendar date of [editedAt] at [utcOffset] (the offset
/// in force at that instant, passed in so no machine zone is read here).
String editedName(
  String originalName,
  DateTime editedAt, {
  required Duration utcOffset,
}) {
  final local = editedAt.toUtc().add(utcOffset);
  String two(int n) => n.toString().padLeft(2, '0');
  final date =
      '${local.year.toString().padLeft(4, '0')}-${two(local.month)}-${two(local.day)}';
  final dot = originalName.lastIndexOf('.');
  if (dot <= 0 || dot == originalName.length - 1) {
    return '$originalName (edited $date)';
  }
  return '${originalName.substring(0, dot)} (edited $date)${originalName.substring(dot)}';
}

/// The device's photo library.
abstract interface class LibrarySource {
  /// The access the person granted.
  Future<LibraryAccess> access();

  /// The assets the app may see, newest first (by when the media was taken),
  /// as a stream so a large library is never held in memory. Under
  /// [LibraryAccess.limited] these are only the selected items.
  Stream<LibraryAsset> assets();

  /// The bytes of [resource] of asset [localId]. A scan never calls this; the
  /// hashing step does, and only for resources that need backing up.
  Stream<List<int>> open(String localId, String resource);
}
