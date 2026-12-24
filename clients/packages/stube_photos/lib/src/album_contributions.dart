import 'package:stube_core/stube_core.dart';

/// Who besides the caller can see an album: everyone in the household, or [accounts].
typedef AlbumAudience = ({bool everyone, List<String> accounts});

/// What a server that lets others add says about a shared album.
abstract interface class AlbumContributions {
  /// Whether [audience] and [addedBy] can be read at all. When false nothing more is asked.
  bool get supported;

  /// Who can see [album], or null when the account may not add to it.
  Future<AlbumAudience?> audience(
    OwnerAlbumContentsClient client,
    String album,
  );

  /// The account that added each photo of [page], by photo id.
  Map<String, String> addedBy(PhotosAlbumAssetPage page);
}

/// [AlbumContributions] over the generated client, which knows neither `audience` nor
/// `added_by` yet. This is the place to connect them.
final class CoreAlbumContributions implements AlbumContributions {
  /// Reads nothing.
  const CoreAlbumContributions();

  @override
  bool get supported => false;

  @override
  Future<AlbumAudience?> audience(
    OwnerAlbumContentsClient client,
    String album,
  ) async => null;

  @override
  Map<String, String> addedBy(PhotosAlbumAssetPage page) => const {};
}

/// The name of the account [id] in the household's member list.
String albumPersonName(Map<String, String> names, String id) =>
    names[id] ?? 'Someone who left';
