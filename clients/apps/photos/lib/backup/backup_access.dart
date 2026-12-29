import '../device_word.dart';

import 'library_source.dart';

/// What the app may read of the photo library for backup, and what that means for the person
/// (mobile-apps 15.2, design D7).
///
/// [media] is the photos-and-videos permission as the platform grants it; [location] is whether
/// Android's media-location permission is held. Without it Android hands out an image with its
/// location metadata removed, which is not the original, so photos wait for it instead of being
/// backed up changed ([canBackUpPhotos]). Videos carry no such redaction. None of this prompts:
/// it only describes a state that was read.
final class BackupAccess {
  /// A read state; [selectedCount] is how many items a partial grant shows, if known.
  const BackupAccess({
    required this.media,
    required this.location,
    this.selectedCount,
  });

  /// The photos-and-videos permission.
  final LibraryAccess media;

  /// Whether the media-location permission is held.
  final bool location;

  /// The number of items a partial grant shows.
  final int? selectedCount;

  bool get _readsMedia =>
      media == LibraryAccess.full || media == LibraryAccess.limited;

  /// Photos are backed up, as taken, with their location.
  bool get canBackUpPhotos => _readsMedia && location;

  /// Videos are backed up.
  bool get canBackUpVideos => _readsMedia;

  /// Only the items the person selected are visible.
  bool get selectedOnly => media == LibraryAccess.limited;

  /// One honest sentence about what the app is allowed to do. It speaks only of permission:
  /// whether a backup is running, or has finished, is not known here.
  String get summary {
    switch (media) {
      case LibraryAccess.notDetermined:
        return 'Backup is not allowed to read your photos and videos yet.';
      case LibraryAccess.denied:
        return 'Access to photos and videos is off, so they cannot be backed up.';
      case LibraryAccess.restricted:
        return 'Restrictions on your ${deviceWord()} block access to photos and '
            'videos, so they can’t be backed up.';
      case LibraryAccess.full:
      case LibraryAccess.limited:
        final scope = selectedOnly
            ? 'Allowed to read ${selectedCount == null ? 'only the' : '$selectedCount'} '
                  'selected ${selectedCount == 1 ? 'photo or video' : 'photos and videos'}; '
                  'allow access to all of them to include everything.'
            : 'Allowed to read all photos and videos.';
        return location
            ? '$scope Photos keep their location.'
            : '$scope Photos wait until you allow access to their location; '
                  'videos don’t.';
    }
  }
}
