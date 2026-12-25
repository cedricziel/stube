import 'package:stube_core/stube_core.dart';

/// What a share of an album allows.
enum AlbumRole {
  /// Look at and save the photos.
  view('viewer', 'Can view'),

  /// Also add their own photos.
  add('contributor', 'Can view and add');

  const AlbumRole(this.api, this.label);

  /// The role's name in the share API.
  final String api;

  /// The role in words.
  final String label;

  /// The role named [api] in the share API, or null for one albums do not offer.
  static AlbumRole? fromApi(String api) =>
      values.where((role) => role.api == api).firstOrNull;
}

/// One share of an album. [role] is null when it was not read or is not one albums offer,
/// [etag] when the server cannot change a share in place.
typedef AlbumShare = ({
  String id,
  String subject,
  AlbumRole? role,
  String? etag,
});

/// What came of choosing another role for a share. Only [done] changed anything: the share
/// was [removed] or [changed] by someone else meanwhile.
enum RoleChange {
  /// The share has the role now.
  done,

  /// The share was ended meanwhile.
  removed,

  /// The share was changed meanwhile.
  changed,
}

/// What the owner's album read tells the share screen. [offersAdding] is whether it names an
/// `audience`, which only a server that lets others add sends.
typedef SharedAlbumFacts = ({int? notShown, bool offersAdding});

/// Who an album is shared with, and how its owner changes that.
abstract interface class AlbumSharing {
  /// Reads [album]. Without [SharedAlbumFacts.offersAdding] no role is shown or chosen.
  Future<SharedAlbumFacts> album(String album);

  /// Every share of [album].
  Future<List<AlbumShare>> shares(String album);

  /// Shares [album] with [subject], an account or the household.
  Future<void> share(
    String album, {
    required String subject,
    required AlbumRole role,
  });

  /// Gives [share] another role without removing it, or says why nothing was changed.
  Future<RoleChange> setRole(String album, AlbumShare share, AlbumRole role);

  /// Ends the share [id].
  Future<void> end(String id);
}

/// [AlbumSharing] over the generated client.
final class CoreAlbumSharing implements AlbumSharing {
  /// Sharing through [client], reading the album through [contents].
  const CoreAlbumSharing(this.client, this.contents);

  /// The core's sharing routes.
  final SharingClient client;

  /// The album routes.
  final OwnerAlbumContentsClient contents;

  @override
  Future<SharedAlbumFacts> album(String album) async {
    final read = await contents.album(album);
    return (
      notShown: read.notShownToOthers,
      offersAdding: read.audience != null,
    );
  }

  @override
  Future<List<AlbumShare>> shares(String album) async => [
    for (final share in await client.shares(album))
      (
        id: share.id,
        subject: share.subject,
        role: AlbumRole.fromApi(share.role),
        etag: share.etag,
      ),
  ];

  @override
  Future<void> share(
    String album, {
    required String subject,
    required AlbumRole role,
  }) => client.share(album, subject: subject, role: role.api);

  @override
  Future<RoleChange> setRole(
    String album,
    AlbumShare share,
    AlbumRole role,
  ) async {
    if (share.etag case final etag?) {
      try {
        await client.changeRole(share.id, etag: etag, role: role.api);
        return RoleChange.done;
      } on StubeProblem catch (problem) {
        if (problem.status == 404) return RoleChange.removed;
        if (problem.status == 412) return RoleChange.changed;
        rethrow;
      }
    }
    // An older server can only share again. Read now: posting for a share that has ended since would bring it back.
    final current = (await client.shares(album))
        .where((other) => other.id == share.id)
        .firstOrNull;
    if (current == null) return RoleChange.removed;
    await client.share(
      album,
      subject: current.subject,
      role: role.api,
      expiresAt: current.expiresAt,
      audience: current.audience,
    );
    return RoleChange.done;
  }

  @override
  Future<void> end(String id) => client.end(id);
}
