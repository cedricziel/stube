import 'package:stube_core/upload.dart';

import 'backup_ledger.dart';

/// The item keys the uploader uses for one device's resources.
///
/// A key is `<resource>:<percent-encoded local id>`. Decoding is strict: only
/// the canonical encoding of a known resource and a non-empty local id is
/// accepted, so two different strings never name the same item.
abstract final class ItemKeyCodec {
  /// The key of [resource] of asset [localId].
  static String encode(String localId, String resource) {
    if (localId.isEmpty) throw ArgumentError('localId is empty');
    if (!ledgerResources.contains(resource)) {
      throw ArgumentError('resource is not a ledger resource');
    }
    return '$resource:${Uri.encodeComponent(localId)}';
  }

  /// The local id and resource of [key]; a [FormatException] (naming nothing
  /// from the key) when it is not a canonical key.
  static ({String localId, String resource}) decode(String key) {
    const malformed = FormatException('malformed item key');
    final colon = key.indexOf(':');
    if (colon <= 0) throw malformed;
    final resource = key.substring(0, colon);
    final encoded = key.substring(colon + 1);
    if (!ledgerResources.contains(resource) || encoded.isEmpty) throw malformed;
    final String localId;
    try {
      localId = Uri.decodeComponent(encoded);
    } on Object {
      throw malformed;
    }
    if (Uri.encodeComponent(localId) != encoded) throw malformed;
    return (localId: localId, resource: resource);
  }
}

/// Stores the resumable uploader's state in a device's ledger rows.
///
/// The upload URL and idempotency key live in the resource's own row, so a
/// restart resumes the same upload. The store never answers with state that
/// does not belong to the row's fresh hash, and [save] refuses content the row
/// did not hash. A refusal throws; the uploader reports it as
/// `stateUnavailable`.
///
/// With a [generation], the store is bound to one scan of the row: it answers `load` only for
/// that generation, refuses `save` for another ([LedgerRowReplaced]), and ignores `clear`
/// for another, so a call that outlived a replacement of its source (an edit, even one that
/// kept the bytes) neither reads, overwrites nor wipes the replacement's upload. The check
/// runs inside the ledger transaction that writes.
///
/// Opening the ledger (file location, isolate or background executor, bundled
/// SQLite on a device) is the app wiring's job and is not decided here.
final class LedgerUploadStateStore implements UploadStateStore {
  /// A store for the resources of [deviceId] in [ledger].
  LedgerUploadStateStore(this._ledger, this._deviceId, {this.generation});

  final BackupLedger _ledger;
  final String _deviceId;

  /// The scan of the row this store is bound to, or null for any.
  final AssetGeneration? generation;

  AssetKey _asset(String itemKey) {
    final key = ItemKeyCodec.decode(itemKey);
    return AssetKey(
      deviceId: _deviceId,
      localId: key.localId,
      resource: key.resource,
    );
  }

  /// The saved state, or null when nothing usable is saved: no such asset, no
  /// idempotency key, or an upload that does not belong to the row's fresh hash
  /// (the content changed, or it is being hashed again). The upload URL may be
  /// absent: the key is saved before the server creates the upload.
  @override
  Future<UploadState?> load(String itemKey) async {
    final row = await _ledger.asset(_asset(itemKey));
    if (row == null) return null;
    if (generation != null && row.generation != generation) return null;
    final blake3 = row.blake3;
    final size = row.size;
    final idemKey = row.idemKey;
    if (blake3 == null || size == null || idemKey == null) return null;
    if (row.uploadBlake3 != blake3 || row.uploadSize != size) return null;
    return UploadState(
      blake3: blake3,
      size: size,
      idempotencyKey: idemKey,
      uploadPath: row.uploadUrl,
    );
  }

  @override
  Future<void> save(String itemKey, UploadState state) async =>
      _ledger.saveUploadState(
        _asset(itemKey),
        blake3: state.blake3,
        size: state.size,
        idemKey: state.idempotencyKey,
        uploadUrl: state.uploadPath,
        ifGeneration: generation,
      );

  @override
  Future<void> clear(String itemKey) async =>
      _ledger.clearUploadState(_asset(itemKey), ifGeneration: generation);
}
