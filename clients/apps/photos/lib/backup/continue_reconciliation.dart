import 'backup_ledger.dart';

final _blake3Hex = RegExp(r'^[0-9a-f]{64}$');

// A Files file id exactly as `stube-files` answers it and the client reads it
// (`FilesNode.parse`): `stube:files:file:` and a lowercase hyphenated UUID in groups of
// 8-4-4-4-12.
final _fileGlobalId = RegExp(
  r'^stube:files:file:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
);

/// A local resource whose content was hashed: what the reconciliation of a continued backup
/// matches against the chosen folder (mobile-apps 17.2).
final class LocalCandidate {
  /// The resource [resource] (one of [ledgerResources]) of the asset [localId], last modified at
  /// [modifiedAt] (the value the library scan reports, which keeps the row unchanged for the
  /// next scan), holding [size] bytes whose BLAKE3 is [blake3]. [fileName] is the name the app
  /// would give the file.
  LocalCandidate({
    required this.localId,
    required this.resource,
    required this.modifiedAt,
    required this.fileName,
    required this.blake3,
    required this.size,
    this.takenAt,
  }) {
    if (!ledgerResources.contains(resource)) {
      throw ArgumentError('resource is not a ledger resource');
    }
    if (size < 0) throw ArgumentError('size is negative');
  }

  /// The platform's asset id.
  final String localId;

  /// One of [ledgerResources].
  final String resource;

  /// The platform's last-modified time.
  final DateTime modifiedAt;

  /// When the media was taken, if the platform knows.
  final DateTime? takenAt;

  /// The name the file has, or would be uploaded under.
  final String fileName;

  /// The lowercase hex BLAKE3 of the content as it is on the phone now.
  final String blake3;

  /// The content's length in bytes.
  final int size;
}

/// What a reconciliation did, in resources. Every candidate is counted once.
final class ContinueReconciliation {
  /// A result.
  const ContinueReconciliation({
    required this.marked,
    required this.unmatched,
    required this.kept,
    required this.invalid,
  });

  /// Resources made `done`, linked to the file the folder holds with their content.
  final int marked;

  /// Resources whose content the folder does not hold: nothing was written for them.
  final int unmatched;

  /// Resources the ledger already had in another state or of another modification, or with a
  /// link of their own (active work, finished work, an earlier backup): left as they are.
  final int kept;

  /// Candidates whose hash is not a lowercase BLAKE3 hex, or whose matching file id is not a
  /// Files file id: never matched.
  final int invalid;
}

/// Why a reconciliation was not started.
enum ContinueRefusal {
  /// The ledger holds no such device.
  unknownDevice,

  /// The device has no folder bound, or not the one the files were read from.
  folderNotBound,
}

/// A reconciliation that did nothing, because [reason].
final class ContinueRefused implements Exception {
  /// A refusal for [reason].
  const ContinueRefused(this.reason);

  /// Why.
  final ContinueRefusal reason;

  @override
  String toString() => 'ContinueRefused(${reason.name})';
}

/// Rebuilds, for a device that continues a backup into an existing folder (mobile-apps 17.2),
/// what the ledger would hold had the folder's files been uploaded by this device: every
/// [candidates] resource whose BLAKE3 is a key of [files] (the hash of every file the chosen
/// folder holds, mapped to its Files id) becomes `done`, linked to that file with its own content
/// as the evidence, and nothing is sent.
///
/// **Exact and explicit.** [deviceId] is the device the person chose, and its ledger folder must
/// be [folderId], the folder [files] was read from (binding it is not done here). Only the
/// resources of that device are looked at or written. A resource is matched only by its own
/// content: a Live Photo's photo and paired video, an original and its edit, each stand alone, and
/// a hash that is absent, malformed or mapped to something that is not a Files file id is never
/// matched. Nothing is written for a resource that did not match, so no row is made for it (the
/// library scan does that).
///
/// **Work is preserved.** One match is one guarded ledger write
/// ([BackupLedger.adoptContinuedFile]): the row becomes `done` with its link only if, at that
/// moment, the device still has [folderId] as its folder and the row is absent, or `pending`
/// with no link and the candidate's modification time. A row with a link of its own or of
/// another modification, or in any other state (`hashing`, `uploading`, `linking`, `done`,
/// `skipped`, `failed`: active work, finished work, an earlier backup), is
/// [ContinueReconciliation.kept] untouched, also when another writer got to it meanwhile. The
/// row is never `hashing` or `linking` on the way, so an interruption cannot strand it there.
/// A write that fails rolls back with nothing of it left and the error is thrown; the matches
/// before it stay, and a retry finishes the rest. A folder that stops being the device's folder
/// meanwhile ends the run with [ContinueRefused], the matches before it as they were.
///
/// The caller holds the account's backup lock (no run is going) while this runs; it is the lock
/// that keeps a run from reading the same rows.
Future<ContinueReconciliation> reconcileContinuedDevice(
  BackupLedger ledger, {
  required String deviceId,
  required String folderId,
  required Map<String, String> files,
  required Iterable<LocalCandidate> candidates,
}) async {
  final device = (await ledger.devices())
      .where((d) => d.id == deviceId)
      .firstOrNull;
  if (device == null) {
    throw const ContinueRefused(ContinueRefusal.unknownDevice);
  }
  if (device.rootFolderId != folderId) {
    throw const ContinueRefused(ContinueRefusal.folderNotBound);
  }
  var marked = 0, unmatched = 0, kept = 0, invalid = 0;
  for (final candidate in candidates) {
    if (!_blake3Hex.hasMatch(candidate.blake3)) {
      invalid++;
      continue;
    }
    final fileId = files[candidate.blake3];
    if (fileId == null) {
      unmatched++;
      continue;
    }
    if (!_fileGlobalId.hasMatch(fileId)) {
      invalid++;
      continue;
    }
    final outcome = await ledger.adoptContinuedFile(
      AssetKey(
        deviceId: deviceId,
        localId: candidate.localId,
        resource: candidate.resource,
      ),
      folderId: folderId,
      modifiedAt: candidate.modifiedAt,
      takenAt: candidate.takenAt,
      blake3: candidate.blake3,
      size: candidate.size,
      fileId: fileId,
      fileName: candidate.fileName,
    );
    switch (outcome) {
      case AdoptOutcome.adopted:
        marked++;
      case AdoptOutcome.kept:
        kept++;
      case AdoptOutcome.folderNotBound:
        throw const ContinueRefused(ContinueRefusal.folderNotBound);
    }
  }
  return ContinueReconciliation(
    marked: marked,
    unmatched: unmatched,
    kept: kept,
    invalid: invalid,
  );
}
