import 'album_guard.dart';
import 'import_queue.dart';
import 'remote_access.dart';

/// Where a share goes (design D7): nowhere but the library, or one of the
/// person's own albums.
sealed class Destination {
  const Destination();

  /// The album id a batch is created with; null for the library only.
  String? get albumId;

  /// The role the person confirmed for the album; null without one.
  String? get albumRole;
}

/// The default: the photos join the library and no album. Nothing is asked.
final class PrivateDestination extends Destination {
  /// The library only.
  const PrivateDestination();

  @override
  String? get albumId => null;

  @override
  String? get albumRole => null;
}

/// How much is known about who can see an album.
enum AudienceLevel {
  /// The server does not say who can see the album (the list's `shared` is a
  /// constant `false` while albums are owner-only): neither "private" nor
  /// "shared" is claimed.
  unverified,

  /// The list reports the album as shared, or the caller is not its owner.
  shared,
}

/// What the person is told, and has to acknowledge, when an album is chosen.
final class AudienceWarning {
  const AudienceWarning._(this.level, this.text);

  /// How strong the warning is.
  final AudienceLevel level;

  /// The words shown. They never say the album is private.
  final String text;

  static const _unverified = AudienceWarning._(
    AudienceLevel.unverified,
    "Stube Photos can't check who can see this album. Photos you add join "
    'it, with their location, for everyone who can see it.',
  );

  static const _shared = AudienceWarning._(
    AudienceLevel.shared,
    'This album is shared. Photos you add join it, with their location, for '
    'everyone who can see it.',
  );

  static const _theirs = AudienceWarning._(
    AudienceLevel.shared,
    'This album is shared. Photos you add join it, with their location, for '
    'everyone who can see it.$_more',
  );

  // Of an album shared with the person: the audience is not theirs to keep.
  static const _more = ' Its owner can share it with more people later.';

  /// The words when the album is known to be shared with [names]; [theirs]
  /// when it is someone else's.
  static String sharedWith(String names, {bool theirs = false}) =>
      'This album is shared with $names. Photos you add join it, with their '
      'location, for everyone who can see it.${theirs ? _more : ''}';

  /// The warning for [album]: the stronger one whenever the list says anything
  /// but "owner, not shared", never the softer one for an album that may be
  /// shared.
  static AudienceWarning of(AlbumListing album) => !_strong(album)
      ? _unverified
      : album.role == 'contributor'
      ? _theirs
      : _shared;

  static bool _strong(AlbumListing album) =>
      album.shared || album.role != 'owner';
}

/// An album the person chose, with the warning that goes with it.
final class AlbumDestination extends Destination {
  const AlbumDestination._(this.listing);

  /// The album as the list shows it.
  final AlbumListing listing;

  @override
  String get albumId => listing.id;

  @override
  String get albumRole => listing.role;

  /// What the list said about sharing when it was chosen. The choice does not
  /// change it and cannot.
  bool get shared => listing.shared;

  /// The warning to show for this choice.
  AudienceWarning get warning => AudienceWarning.of(listing);

  /// Every choice of an album is acknowledged, for that album, before an add.
  bool get needsAcknowledgement => true;

  /// The acknowledgement of [warning] at [at]: the stored `AudienceAck`, with
  /// the album id, the role and the `shared` the person was shown.
  AudienceAck acknowledge(DateTime at) => AudienceAck(
    albumId: listing.id,
    role: listing.role,
    shared: listing.shared,
    at: at,
  );
}

/// Whether the own-albums list could be read.
enum AlbumListState {
  /// It was read.
  listed,

  /// The caller may not read it (403).
  denied,

  /// It could not be read now.
  unavailable,
}

/// The destinations on offer for one share: the library only, and the albums,
/// own or shared with them, the person may add to.
final class DestinationOffer {
  DestinationOffer._(this.albums, this.listState, [this._audiences]);

  /// The offer made from [listed], the caller's albums.
  ///
  /// Only an album with a role that may add is offered. An id listed twice is
  /// offered once, as its strongest listing.
  factory DestinationOffer.of(
    List<AlbumListing> listed, {
    AlbumAudiences? audiences,
  }) {
    final byId = <String, AlbumListing>{};
    for (final album in listed) {
      if (!album.writable) continue;
      final kept = byId[album.id];
      if (kept == null ||
          (!AudienceWarning._strong(kept) && AudienceWarning._strong(album))) {
        byId[album.id] = album;
      }
    }
    return DestinationOffer._(
      List.unmodifiable(byId.values),
      AlbumListState.listed,
      audiences,
    );
  }

  /// Reads the own-albums list and offers from it. A list that is denied or
  /// cannot be read offers no album, and the library-only import stays open.
  static Future<DestinationOffer> read(AlbumList source) async {
    try {
      return DestinationOffer.of(
        await source.list(),
        audiences: switch (source) {
          final AlbumAudiences audiences => audiences,
          _ => null,
        },
      );
    } on RemoteAccessDenied {
      return DestinationOffer._(const [], AlbumListState.denied);
    } on RemoteFailure {
      return DestinationOffer._(const [], AlbumListState.unavailable);
    }
  }

  /// The albums that may be chosen.
  final List<AlbumListing> albums;

  /// Whether the list was read.
  final AlbumListState listState;

  final AlbumAudiences? _audiences;

  /// The names of who sees [chosen], or null when the plain [AudienceWarning] has to do.
  /// Only an album the list reports as shared is asked about.
  Future<String?> sharedNames(AlbumDestination chosen) async =>
      chosen.shared ? await _audiences?.audience(chosen.albumId) : null;

  /// The English warning of [chosen] with the names of who sees it, or null as for
  /// [sharedNames].
  Future<String?> namedWarning(AlbumDestination chosen) async {
    final names = await sharedNames(chosen);
    return names == null
        ? null
        : AudienceWarning.sharedWith(
            names,
            theirs: chosen.albumRole == 'contributor',
          );
  }

  /// The default: private.
  Destination get initial => const PrivateDestination();

  /// Importing without an album never depends on the list.
  bool get privateAllowed => true;

  /// The choice of the album [id], or null when it is not on offer (not in the
  /// own list, or not one the person may add to).
  AlbumDestination? choose(String id) {
    for (final album in albums) {
      if (album.id == id) return AlbumDestination._(album);
    }
    return null;
  }
}
