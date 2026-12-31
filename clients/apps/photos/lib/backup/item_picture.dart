import 'package:flutter/foundation.dart';
import 'package:photo_manager/photo_manager.dart';

import 'album_cover.dart';

/// What the phone's record says of one of its items. A null fact is not known.
typedef BackupItemDetails = ({DateTime? taken, Duration? length, int? bytes});

/// Pictures of this phone's items, for the lists of the Backup screen.
class BackupItemPictures {
  /// The phone's own library.
  const BackupItemPictures();

  /// A row's picture of [localId], or null when there is none to show.
  Future<Uint8List?> thumbnail(String localId) => deviceAlbumCover(localId);

  /// The file name of [localId] as the library records it, or null. Nothing is fetched.
  Future<String?> name(String localId) async {
    try {
      final name = await (await deviceAsset(localId))?.titleAsync;
      return name == null || name.isEmpty ? null : name;
    } on Object {
      return null;
    }
  }

  /// What the phone says of [localId] without fetching it, or null when it is gone.
  Future<BackupItemDetails?> details(String localId) async {
    try {
      final entity = await deviceAsset(localId);
      if (entity == null) return null;
      int? bytes;
      try {
        // Read from the library's record; the content is not fetched.
        bytes = await entity.fileSize;
      } on Object {
        // Not known then.
      }
      return (
        taken: entity.createDateTime,
        length: entity.type == AssetType.video ? entity.videoDuration : null,
        bytes: bytes == null || bytes <= 0 ? null : bytes,
      );
    } on Object {
      return null;
    }
  }

  /// A large picture of [localId], or null. It may have to come from iCloud, so it can take
  /// long or never answer.
  Future<Uint8List?> large(String localId) async {
    try {
      final entity = await deviceAsset(localId);
      return await entity?.thumbnailDataWithSize(
        const ThumbnailSize.square(1200),
      );
    } on Object {
      return null;
    }
  }
}
