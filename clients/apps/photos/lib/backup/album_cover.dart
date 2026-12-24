import 'package:flutter/foundation.dart';
import 'package:photo_manager/photo_manager.dart';

import 'library_identity.dart';

/// The side of an album's picture in pixels.
const _side = 200;

/// A small picture of the asset [localId] of this phone's library, or null when it is gone or
/// cannot be read.
Future<Uint8List?> deviceAlbumCover(String localId) async {
  try {
    // Android's local ids carry the volume; photo_manager knows the media id alone.
    final id = defaultTargetPlatform == TargetPlatform.android
        ? (LibraryIdentity.parse(
            localId,
            platform: LibraryPlatform.android,
          ) as AndroidMediaIdentity).mediaId
        : localId;
    final entity = await AssetEntity.fromId(id);
    return await entity?.thumbnailDataWithSize(
      const ThumbnailSize.square(_side),
    );
  } on Object {
    return null;
  }
}
