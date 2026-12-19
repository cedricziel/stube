import 'dart:convert';
import 'dart:io';

import 'package:stube_core/hashing.dart';

import 'backup_ledger.dart';
import 'backup_stage.dart';
import 'ledger_upload_state_store.dart';
import 'plain_directory.dart';
import 'resource_staging.dart';

/// A staged copy the uploader holds, with the name it will be linked under.
final class StagedCopy {
  /// A copy and the file name chosen for it when it was staged.
  const StagedCopy({required this.resource, required this.uploadName});

  /// The bytes, their BLAKE3 and size.
  final StagedResource resource;

  /// The Files name to create: the resource's own, or the dated edited name.
  final String uploadName;
}

/// The staging directory, or a copy in it, is not what the uploader put there: the directory is
/// a symbolic link, or a link took the place of a copy. Nothing outside the directory is read,
/// written or deleted; the caller pauses and the person is told. Carries no path.
final class StagedCopiesUnsafe implements Exception {
  /// An unsafe staging directory.
  const StagedCopiesUnsafe();

  @override
  String toString() => 'StagedCopiesUnsafe';
}

/// The staged copies the uploader holds, one per resource and content, found again from the
/// resource's ledger row (mobile-apps D6, steps 2 and 4).
///
/// [accept] is the receiver `stageBackup` hands a copy to. It writes the file name chosen for
/// the upload next to the copy, then renames the copy to a name made from the resource's key
/// and its content hash, so the two files are the durable record that the uploader holds the
/// copy and under which name it goes to Files; [find] gets both back after a restart from the
/// ledger row alone. The name ends in [stagedSuffix], never `.part`, so a sweep of orphaned
/// `.part` files cannot take it; the sweep's `inUse` set can be filled from [livePaths] all the
/// same. A copy of other content for the same key (the item was edited) is removed when the
/// new one is accepted, and a copy is only ever found or discarded for the content its row
/// holds, so a run that outlived an edit never takes the replacement's copy.
///
/// The directory is only used when it is a real directory, not a link, and a copy or name file
/// is only read when it is a regular file; a link in their place is not followed (it is
/// replaced by [accept] and unlinked by [discard], never read through). A link further up the
/// path to the directory is the operating system's own business, such as `/var` on macOS.
///
/// A copy belongs to one device: keys of another device are refused with an [ArgumentError]
/// before the file system is touched. Rename is atomic and survives the process being killed;
/// it is not synced to disk, and a copy a power cut damaged fails the size check of [find] and
/// is staged again.
final class StagedCopies {
  /// The copies [deviceId]'s uploader keeps in [directory], the staging directory of
  /// `stageBackup`.
  const StagedCopies(this.directory, {required this.deviceId});

  /// Where the copies are.
  final Directory directory;

  /// The device whose rows these are.
  final String deviceId;

  /// The ending of an accepted copy's name.
  static const stagedSuffix = '.staged';

  /// [directory]'s path as every check and operation here names it: no trailing separator or
  /// `.`, so a link at the end of it is checked as the link, not as its target.
  String get _dir => plainPath(directory.path);

  static const _nameSuffix = '.name';
  static const _longestName = 255;

  String _keyHash(AssetKey key) {
    if (key.deviceId != deviceId) {
      throw ArgumentError('the key belongs to another device');
    }
    final hasher = Blake3Hasher()
      ..update(
        '$deviceId\u0000${ItemKeyCodec.encode(key.localId, key.resource)}'
            .codeUnits,
      );
    return hasher.finalizeHex().substring(0, 32);
  }

  /// Where the copy of [key]'s content ([blake3]) lives: a hash of the key and the content, so
  /// the name holds no local id, no file name and no character a file system refuses.
  File fileFor(AssetKey key, String blake3) =>
      File('$_dir/${_keyHash(key)}-$blake3$stagedSuffix');

  File _nameFile(File copy) => File('${copy.path}$_nameSuffix');

  Future<void> _requireRealDirectory() async {
    if (await plainDirectory(directory.path) == null) {
      throw const StagedCopiesUnsafe();
    }
  }

  /// Takes [item]'s copy over and returns it where it now lives. Throws what the file system
  /// throws, or [StagedCopiesUnsafe]; the copy is then still where it was and still the
  /// caller's.
  Future<StagedCopy> accept(StagedBackupItem item) async {
    final target = fileFor(item.key, item.staged.blake3);
    await _requireRealDirectory();
    final name = _nameFile(target);
    final pending = File('${name.path}.tmp');
    await _remove(
      pending,
    ); // a link left there is unlinked, never written through
    await pending.writeAsString(jsonEncode({'name': item.uploadName}));
    await pending.rename(name.path);
    await item.staged.file.rename(target.path);
    await _removeOtherContent(item.key, keep: target.path);
    return StagedCopy(
      resource: StagedResource.existing(
        target,
        blake3: item.staged.blake3,
        size: item.staged.size,
      ),
      uploadName: item.uploadName,
    );
  }

  /// The copy and name of [row], or null when there is none, it is not a regular file, it does
  /// not have the row's size or its name is missing or unusable. The row's hash is trusted, as
  /// it was recorded from these very bytes.
  Future<StagedCopy?> find(AssetRow row) async {
    final blake3 = row.blake3;
    final size = row.size;
    if (row.deviceId != deviceId || blake3 == null || size == null) {
      return null;
    }
    await _requireRealDirectory();
    final file = fileFor(
      AssetKey(
        deviceId: row.deviceId,
        localId: row.localId,
        resource: row.resource,
      ),
      blake3,
    );
    if (!await _isRegularFile(file) || await file.length() != size) return null;
    final name = _nameFile(file);
    if (!await _isRegularFile(name)) return null;
    final String uploadName;
    try {
      final decoded = jsonDecode(await name.readAsString());
      final value = decoded is Map ? decoded['name'] : null;
      if (value is! String ||
          value.isEmpty ||
          value.length > _longestName ||
          value.contains('/') ||
          value.contains('\u0000')) {
        return null;
      }
      uploadName = value;
    } on FormatException {
      return null;
    }
    return StagedCopy(
      resource: StagedResource.existing(file, blake3: blake3, size: size),
      uploadName: uploadName,
    );
  }

  /// Removes the copy of [key]'s content ([blake3]) and its name, if there are any. A link in
  /// their place is unlinked; what it pointed to is left alone.
  Future<void> discard(AssetKey key, String blake3) async {
    final file = fileFor(key, blake3);
    await _requireRealDirectory();
    await _remove(file);
    await _remove(_nameFile(file));
  }

  /// The paths of every accepted copy now on disk (regular files only), for a sweep's `inUse`.
  Future<Set<String>> livePaths() async {
    if (await FileSystemEntity.type(_dir, followLinks: false) ==
        FileSystemEntityType.notFound) {
      return {};
    }
    await _requireRealDirectory();
    return {
      await for (final entry in Directory(_dir).list(followLinks: false))
        if (entry is File && entry.path.endsWith(stagedSuffix)) entry.path,
    };
  }

  Future<void> _removeOtherContent(AssetKey key, {required String keep}) async {
    final prefix = '$_dir/${_keyHash(key)}-';
    await for (final entry in Directory(_dir).list(followLinks: false)) {
      final path = entry.path;
      if (!path.startsWith(prefix) ||
          path == keep ||
          path == '$keep$_nameSuffix') {
        continue;
      }
      if (path.endsWith(stagedSuffix) ||
          path.endsWith('$stagedSuffix$_nameSuffix')) {
        await _remove(File(path));
      }
    }
  }

  static Future<bool> _isRegularFile(File file) async =>
      await FileSystemEntity.type(file.path, followLinks: false) ==
      FileSystemEntityType.file;

  static Future<void> _remove(File file) async {
    try {
      // Deleting a link removes the link, never its target.
      await file.delete();
    } on PathNotFoundException {
      // Already gone.
    }
  }
}
