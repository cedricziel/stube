/// The platforms a library identity can come from.
enum LibraryPlatform {
  /// MediaStore.
  android,

  /// PhotoKit.
  ios,
}

/// How a stored Android identity relates to the library as it is now.
enum IdentityCurrency {
  /// The volume is listed and its version is the one the identity was made
  /// under, so the media id still means the same item.
  current,

  /// The volume is listed under a different version. MediaStore ids are only
  /// stable within a version, so the id may now name another item.
  stale,

  /// The volume is not listed (unmounted, removed or not readable).
  unavailable,
}

/// The identity of one library asset: what the ledger stores as `local_id`
/// (mobile-apps design D6).
///
/// Never decoded to a platform call here and never printed: [toString] and
/// every error name no volume, version, media id or local identifier.
sealed class LibraryIdentity {
  const LibraryIdentity();

  /// Reads the [canonical] text a ledger row holds for [platform].
  ///
  /// The platform is explicit because an iOS identity is a bare
  /// `localIdentifier`, taken as it is and never parsed as the Android tuple
  /// even when it happens to start with `a1:`. Throws a [FormatException]
  /// that names nothing if [text] is not exactly what [canonical] writes.
  static LibraryIdentity parse(
    String text, {
    required LibraryPlatform platform,
  }) => switch (platform) {
    LibraryPlatform.ios => _parseIos(text),
    LibraryPlatform.android => _parseAndroid(text),
  };

  /// The text the ledger stores; [parse] reads it back.
  String get canonical;

  @override
  String toString() => '$runtimeType(…)';
}

/// An Android item: its MediaStore [volume], that volume's [version] and the
/// item's [mediaId].
///
/// MediaStore ids repeat across volumes and are reassigned when a volume's
/// version changes, so all three parts make the identity. There is no form
/// with a bare id or a made-up version.
///
/// Later layers must: skip a volume that is [IdentityCurrency.unavailable] and
/// keep its rows; refuse to open (mobile-apps 12.2, through that volume's own
/// content URI) any identity that is not [IdentityCurrency.current]; and, when
/// a volume's version changes during a scan, abandon the old version's
/// namespace instead of reading across it.
final class AndroidMediaIdentity extends LibraryIdentity {
  /// An identity on [volume] under [version] for [mediaId], a canonical
  /// positive decimal up to 9223372036854775807 (`1001`, not `01` or `-1`). Throws an [ArgumentError]
  /// that names nothing if any part is missing or malformed.
  AndroidMediaIdentity({
    required this.volume,
    required this.version,
    required this.mediaId,
  }) {
    if (volume.isEmpty || version.isEmpty || !_isMediaId(mediaId)) {
      throw ArgumentError('invalid library identity');
    }
  }

  /// MediaStore's volume name, such as `external_primary`.
  final String volume;

  /// `MediaStore.getVersion` of [volume] when the identity was made.
  final String version;

  /// `MediaStore.MediaColumns._ID`, as decimal text (at most a signed 64-bit
  /// integer).
  final String mediaId;

  /// Whether this identity still holds, given the version of [volume] as it is
  /// now: null (or empty, which no identity is ever made under) when the volume
  /// is not listed or has no readable version.
  IdentityCurrency currency(String? currentVersion) {
    if (currentVersion == null || currentVersion.isEmpty) {
      return IdentityCurrency.unavailable;
    }
    return currentVersion == version
        ? IdentityCurrency.current
        : IdentityCurrency.stale;
  }

  /// `a1:<volume>:<version>:<id>`, each part strictly percent-encoded so a
  /// colon only ever separates parts.
  @override
  String get canonical =>
      '$_androidTag:${Uri.encodeComponent(volume)}:'
      '${Uri.encodeComponent(version)}:${Uri.encodeComponent(mediaId)}';

  @override
  bool operator ==(Object other) =>
      other is AndroidMediaIdentity &&
      other.volume == volume &&
      other.version == version &&
      other.mediaId == mediaId;

  @override
  int get hashCode => Object.hash(volume, version, mediaId);
}

/// An iOS item: PhotoKit's `localIdentifier`, unchanged.
final class IosAssetIdentity extends LibraryIdentity {
  /// An identity for [localIdentifier]. Throws an [ArgumentError] that names
  /// nothing if it is empty.
  IosAssetIdentity(this.localIdentifier) {
    if (localIdentifier.isEmpty) {
      throw ArgumentError('invalid library identity');
    }
  }

  /// `PHAsset.localIdentifier`.
  final String localIdentifier;

  @override
  String get canonical => localIdentifier;

  @override
  bool operator ==(Object other) =>
      other is IosAssetIdentity && other.localIdentifier == localIdentifier;

  @override
  int get hashCode => localIdentifier.hashCode;
}

const _androidTag = 'a1';

final _canonicalId = RegExp(r'^[1-9][0-9]*$');

const _maxMediaId = '9223372036854775807';

/// A canonical positive decimal no larger than a signed 64-bit integer (a
/// MediaStore `_ID` is a `long`). Compared as text, by length and then
/// lexically, so no integer overflows; ASCII digits only.
bool _isMediaId(String text) =>
    _canonicalId.hasMatch(text) &&
    (text.length < _maxMediaId.length ||
        (text.length == _maxMediaId.length &&
            text.compareTo(_maxMediaId) <= 0));

FormatException _invalid() => const FormatException('invalid library identity');

LibraryIdentity _parseIos(String text) {
  if (text.isEmpty) throw _invalid();
  return IosAssetIdentity(text);
}

LibraryIdentity _parseAndroid(String text) {
  final parts = text.split(':');
  if (parts.length != 4 || parts[0] != _androidTag) throw _invalid();
  final decoded = <String>[];
  for (final part in parts.skip(1)) {
    if (part.isEmpty) throw _invalid();
    final String value;
    try {
      value = Uri.decodeComponent(part);
    } on Object {
      throw _invalid();
    }
    // Only the exact text `canonical` writes is accepted, so one identity has
    // one spelling and a ledger key never has twins.
    if (Uri.encodeComponent(value) != part) throw _invalid();
    decoded.add(value);
  }
  if (!_isMediaId(decoded[2])) throw _invalid();
  return AndroidMediaIdentity(
    volume: decoded[0],
    version: decoded[1],
    mediaId: decoded[2],
  );
}
