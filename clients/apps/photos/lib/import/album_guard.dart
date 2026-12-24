import 'import_queue.dart';
import 'remote_access.dart';

/// One album of the caller's own list: `GET /api/photos/v1/albums`.
final class AlbumListing {
  /// An album with [id], the caller's [role] on it and whether it is [shared].
  const AlbumListing({
    required this.id,
    required this.role,
    this.shared = false,
    this.name,
  });

  /// The album's id.
  final String id;

  /// The caller's role: `owner` today, `editor` once it exists.
  final String role;

  /// What the list says about sharing. Always false while albums are
  /// owner-only: a constant, not a measurement (design D7).
  final bool shared;

  /// The album's title as the list shows it, for the words of a screen; null
  /// when the list gave none.
  final String? name;

  /// Whether [role] may add photos.
  bool get writable => albumWriterRoles.contains(role);
}

/// The roles that may add photos to an album.
const List<String> albumWriterRoles = ['owner', 'editor'];

/// The album as it stands at execution, against what the person confirmed.
enum AlbumVerdict {
  /// The album is listed, writable and as confirmed: the add may go.
  ok,

  /// The album is not in the list.
  missing,

  /// The album's role no longer allows adding.
  notWritable,

  /// The acknowledgement was given for another album id than the batch's.
  idChanged,

  /// The album's role differs from the confirmed one.
  roleChanged,

  /// No acknowledgement of the audience was given for this album.
  unacknowledged,

  /// The list says something else about sharing than when it was acknowledged.
  audienceChanged,

  /// The list could not be read now; try again.
  unavailable,

  /// The caller may not read the list.
  denied;

  /// The reason a held item names, null when the add may go.
  String? get reason => switch (this) {
    ok => null,
    missing || notWritable || idChanged || roleChanged => 'album_changed',
    unacknowledged => 'audience_unconfirmed',
    audienceChanged => 'audience_changed',
    unavailable => 'unavailable',
    denied => 'access',
  };

  /// Whether the person's acknowledgement can lift this hold.
  bool get askedByAcknowledgement =>
      this == unacknowledged || this == audienceChanged;
}

/// The caller's own albums.
abstract interface class AlbumList {
  /// `GET /api/photos/v1/albums`. Throws [RemoteAccessDenied] on 403 and
  /// [RemoteFailure] on anything it cannot tell from "unknown".
  Future<List<AlbumListing>> list();
}

/// Says in words who sees one of the caller's own albums.
abstract interface class AlbumAudiences {
  /// Who the album [albumId] is shared with, to end "This album is shared with ...". Null when
  /// it cannot be told; an empty list of shares is not told as private, it is null too.
  Future<String?> audience(String albumId);
}

/// Re-reads the album from the live list before an add (design D7), never
/// from the confirmation, and never from a share or link route: the audience of
/// an album is not readable there, so an empty answer would mean nothing.
final class AlbumGuard {
  /// A guard reading [albums].
  const AlbumGuard(this.albums);

  /// The album list.
  final AlbumList albums;

  /// What the live list says about the album of [batch] against what it
  /// confirmed: listed, writable, the id and role confirmed, and the audience
  /// acknowledged as the list shows it now. An acknowledgement dated after
  /// [now] (allowing a little clock skew) or before the batch existed is not
  /// trusted: the person is asked again.
  Future<AlbumVerdict> check(
    ImportBatchRow batch, {
    required DateTime now,
  }) async {
    final List<AlbumListing> listed;
    try {
      listed = await albums.list();
    } on RemoteAccessDenied {
      return AlbumVerdict.denied;
    } on RemoteFailure {
      return AlbumVerdict.unavailable;
    }
    final album = [
      for (final a in listed)
        if (a.id == batch.albumId) a,
    ].firstOrNull;
    if (album == null) return AlbumVerdict.missing;
    if (!album.writable) return AlbumVerdict.notWritable;
    final ack = AudienceAck.parse(batch.albumAck);
    if (ack == null) return AlbumVerdict.unacknowledged;
    if (ack.albumId != batch.albumId) return AlbumVerdict.idChanged;
    if (album.role != batch.albumRole || album.role != ack.role) {
      return AlbumVerdict.roleChanged;
    }
    final created = DateTime.fromMillisecondsSinceEpoch(
      batch.createdAt,
      isUtc: true,
    );
    if (!ack.plausible(now, created)) return AlbumVerdict.unacknowledged;
    if (album.shared != ack.shared) return AlbumVerdict.audienceChanged;
    return AlbumVerdict.ok;
  }
}
