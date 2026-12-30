/// Resources an asset can back up (mobile-apps D6).
const List<String> ledgerResources = <String>[
  'photo',
  'video',
  'paired_video',
  'alternate',
];

/// Identifies one backed-up resource of a library asset.
final class AssetKey {
  /// The resource [resource] of asset [localId] on device [deviceId].
  const AssetKey({
    required this.deviceId,
    required this.localId,
    required this.resource,
  });

  /// The ledger device the resource is backed up from.
  final String deviceId;

  /// The platform's asset id.
  final String localId;

  /// One of [ledgerResources].
  final String resource;

  @override
  bool operator ==(Object other) =>
      other is AssetKey &&
      other.deviceId == deviceId &&
      other.localId == localId &&
      other.resource == resource;

  @override
  int get hashCode => Object.hash(deviceId, localId, resource);

  @override
  String toString() => 'AssetKey(…)';
}

/// What a library scan saw for one resource.
final class ScannedResource {
  /// A scan result; [resource] must be one of [ledgerResources].
  ScannedResource({
    required this.localId,
    required this.resource,
    required this.modifiedAt,
    this.takenAt,
    this.sharedAlbums = const {},
  }) {
    if (!ledgerResources.contains(resource)) {
      throw ArgumentError('resource is not a ledger resource');
    }
  }

  /// The platform's asset id.
  final String localId;

  /// One of [ledgerResources].
  final String resource;

  /// The platform's last-modified time.
  final DateTime modifiedAt;

  /// When the media was taken, if the platform knows.
  final DateTime? takenAt;

  /// The ids of the shared albums the item was listed from; empty for the library's own.
  final Set<String> sharedAlbums;
}

/// How many resources a scan added, changed or left alone.
final class ScanSummary {
  /// A summary of one scan.
  const ScanSummary({
    required this.added,
    required this.changed,
    required this.unchanged,
    this.due = const [],
  });

  /// Resources the ledger had not seen.
  final int added;

  /// Resources whose modified time moved.
  final int changed;

  /// Resources left exactly as they were.
  final int unchanged;

  /// The resources seen that a run still has to copy and hash.
  final List<AssetKey> due;
}

final RegExp _problemCode = RegExp(r'^[a-z0-9][A-Za-z0-9._:-]{0,63}$');

/// Returns [code] when it is a short machine code such as `read-failed`.
///
/// Raw error text (spaces, capitals, paths, messages) is refused so a ledger
/// row can never carry a secret or a path a platform error happened to hold.
String requireProblemCode(String code) {
  if (!_problemCode.hasMatch(code)) {
    throw ArgumentError('problem is not a problem code');
  }
  return code;
}
