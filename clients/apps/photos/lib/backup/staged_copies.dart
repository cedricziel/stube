import 'dart:io';

import 'package:stube_core/hashing.dart';

import 'backup_ledger.dart';
import 'backup_stage.dart';
import 'ledger_upload_state_store.dart';
import 'resource_staging.dart';

/// The staged copies the uploader holds, one per resource, found again by the resource's key
/// (mobile-apps D6, steps 2 and 4).
///
/// [accept] is the receiver `stageBackup` hands a copy to: it renames the copy to a name made
/// from the resource's key, so the file itself is the durable record that the uploader holds
/// it, and [find] gets it back after a restart from the ledger row alone. The name is
/// [stagedSuffix], never `.part`, so a sweep of orphaned `.part` files cannot take it; the
/// sweep's `inUse` set can be filled from [livePaths] all the same.
///
/// Rename is atomic and keeps the copy under one name, so accepting the same key again (a
/// handover repeated after a crash) replaces the earlier copy and leaves one file. It survives
/// the process being killed; it is not synced to disk, and a copy a power cut damaged fails the
/// size check of [find] and is staged again.
final class StagedCopies {
  /// The copies kept in [directory], the staging directory of `stageBackup`.
  const StagedCopies(this.directory);

  /// Where the copies are.
  final Directory directory;

  /// The ending of an accepted copy's name.
  static const stagedSuffix = '.staged';

  /// Where the copy of [key] lives: a hash of the key, so the name holds no local id, no file
  /// name and no character a file system refuses.
  File fileFor(AssetKey key) {
    final hasher = Blake3Hasher()
      ..update(
        '${key.deviceId}\u0000${ItemKeyCodec.encode(key.localId, key.resource)}'
            .codeUnits,
      );
    return File('${directory.path}/${hasher.finalizeHex()}$stagedSuffix');
  }

  /// Takes [item]'s copy over under the name of its key and returns it there. Throws what the
  /// file system throws; the copy is then still where it was and still the caller's.
  Future<StagedResource> accept(StagedBackupItem item) async {
    final target = fileFor(item.key);
    final copy = item.staged;
    await copy.file.rename(target.path);
    return StagedResource.existing(
      target,
      blake3: copy.blake3,
      size: copy.size,
    );
  }

  /// The copy of [row], or null when there is none, or it does not have the row's size. The
  /// row's hash is trusted, as it was recorded from these very bytes.
  Future<StagedResource?> find(AssetRow row) async {
    final blake3 = row.blake3;
    final size = row.size;
    if (blake3 == null || size == null) return null;
    final file = fileFor(
      AssetKey(
        deviceId: row.deviceId,
        localId: row.localId,
        resource: row.resource,
      ),
    );
    try {
      if (await file.length() != size) return null;
    } on PathNotFoundException {
      return null;
    }
    return StagedResource.existing(file, blake3: blake3, size: size);
  }

  /// Removes the copy of [key], if there is one.
  Future<void> discard(AssetKey key) async {
    try {
      await fileFor(key).delete();
    } on PathNotFoundException {
      // Already gone.
    }
  }

  /// The paths of every accepted copy now on disk, for a sweep's `inUse`.
  Future<Set<String>> livePaths() async {
    if (!await directory.exists()) return {};
    return {
      await for (final entry in directory.list(followLinks: false))
        if (entry is File && entry.path.endsWith(stagedSuffix)) entry.path,
    };
  }
}
