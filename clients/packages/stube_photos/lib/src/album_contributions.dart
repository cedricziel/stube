import 'package:stube_core/stube_core.dart';

/// Who besides the caller can see an album: everyone in the household, or [accounts].
typedef AlbumAudience = ({bool everyone, List<String> accounts});

/// What a server says about a shared album that others may add to. A server without that
/// says nothing, which offers no adding.
abstract interface class AlbumContributions {
  /// Who can see [album], or null when the account may not add to it.
  Future<AlbumAudience?> audience(Future<PhotosAlbum> Function() read);

  /// The account that added each photo of [page], by photo id.
  Map<String, String> addedBy(PhotosAlbumAssetPage page);
}

/// [AlbumContributions] over the album routes.
final class CoreAlbumContributions implements AlbumContributions {
  /// Reads `audience` and `added_by`.
  const CoreAlbumContributions();

  @override
  Future<AlbumAudience?> audience(Future<PhotosAlbum> Function() read) async {
    final audience = (await read()).audience;
    return audience == null
        ? null
        : (everyone: audience.everyone, accounts: audience.accounts);
  }

  @override
  Map<String, String> addedBy(PhotosAlbumAssetPage page) => {
    for (final item in page.items) item.id: ?item.addedBy,
  };
}
