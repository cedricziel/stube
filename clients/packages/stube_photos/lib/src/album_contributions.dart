import 'package:stube_core/stube_core.dart';

/// Who besides the caller can see an album: everyone in the household, or [accounts].
typedef AlbumAudience = ({bool everyone, List<String> accounts});

/// What a server says about a shared album that others may add to. A server without that
/// says nothing, which offers no adding.
abstract interface class AlbumContributions {
  /// Who can see [album], or null when the account may not add to it.
  Future<AlbumAudience?> audience(
    OwnerAlbumContentsClient client,
    String album,
  );

  /// The account that added each photo of [page], by photo id.
  Map<String, String> addedBy(PhotosAlbumAssetPage page);
}

/// [AlbumContributions] over the album routes.
final class CoreAlbumContributions implements AlbumContributions {
  /// Reads `audience` and `added_by`.
  const CoreAlbumContributions();

  @override
  Future<AlbumAudience?> audience(
    OwnerAlbumContentsClient client,
    String album,
  ) async {
    final audience = (await client.album(album)).audience;
    return audience == null
        ? null
        : (everyone: audience.everyone, accounts: audience.accounts);
  }

  @override
  Map<String, String> addedBy(PhotosAlbumAssetPage page) => {
    for (final item in page.items) item.id: ?item.addedBy,
  };
}

/// The name of the account [id] in the household's member list.
String albumPersonName(Map<String, String> names, String id) =>
    names[id] ?? 'Someone who left';

/// Who an album is shared with, in words; [people] are the names of the
/// [audience]'s accounts, as far as they are known.
String albumSharedWith(AlbumAudience? audience, List<String> people) {
  if (audience?.everyone ?? false) return 'Shared with everyone at home';
  return switch (people) {
    [] => 'Shared',
    [final one] => 'Shared with $one',
    [final one, final two] => 'Shared with $one and $two',
    [final one, final two, final three] => 'Shared with $one, $two and $three',
    [final one, final two, ...final others] =>
      'Shared with $one, $two and ${others.length} others',
  };
}
