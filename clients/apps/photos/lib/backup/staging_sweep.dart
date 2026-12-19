import 'dart:io';

import 'plain_directory.dart';
import 'resource_staging.dart';

/// How old, by its last write, a copy must be before a sweep takes it for an orphan. A copy
/// that is being written changes every few chunks, so a day without a change is a dead one.
const stagingOrphanAge = Duration(days: 1);

// The name `stageResource` gives a copy: 8 random bytes in lowercase hex, then `.part`.
final _ownedName = RegExp(r'^[0-9a-f]{16}\.part$');

/// What a sweep did.
final class StagingSweep {
  /// A tally of one sweep.
  const StagingSweep({this.removed = 0, this.failed = 0});

  /// Orphans deleted.
  final int removed;

  /// Orphans that could not be deleted; the next sweep tries again.
  final int failed;
}

/// Deletes copies that `stageResource` left in [directory] when a run died: regular files
/// named exactly as it names them, last written at least [olderThan] before [now], that no
/// copy of this isolate is writing and [inUse] does not name (mobile-apps D6, risks: a
/// crash leaves temp files).
///
/// [inUse] holds the paths (or just the names) of copies a receiver still means to upload,
/// which the receiver's own durable record knows and the ledger does not; with no receiver
/// yet it is empty by default and the age rule is the only guard besides this isolate's own
/// copies, so a caller with queued copies must pass them.
///
/// Only [directory]'s own entries are looked at, never its subdirectories. A symbolic link,
/// a directory, any other kind of entry and any file not named as a copy is left alone, and a
/// [directory] that is itself a link (however its path ends: `link/`, `link//`, `link/.`) or missing is not entered. Nothing is followed: a link
/// that took an owned name is neither deleted nor read through. A file that cannot be removed
/// is counted in [StagingSweep.failed] and the sweep goes on. It reads no content and sends
/// nothing.
Future<StagingSweep> sweepStagingOrphans(
  Directory directory, {
  required DateTime now,
  Duration olderThan = stagingOrphanAge,
  Set<String> inUse = const {},
}) async {
  final plain = await plainDirectory(directory.path);
  if (plain == null) return const StagingSweep();
  final held = {for (final path in inUse) _basename(path)};
  var removed = 0, failed = 0;
  final names = <String>[];
  try {
    await for (final entry in plain.list(followLinks: false)) {
      final name = _basename(entry.path);
      if (_ownedName.hasMatch(name)) names.add(name);
    }
  } on FileSystemException {
    return const StagingSweep();
  }
  for (final name in names) {
    final path = '${plain.path}/$name';
    try {
      if (await FileSystemEntity.type(path, followLinks: false) !=
          FileSystemEntityType.file) {
        continue;
      }
      final modified = (await File(path).stat()).modified;
      if (now.difference(modified) < olderThan) continue;
      // Asked last, so a copy that began while the sweep ran is still seen.
      if (held.contains(name) || _writingNow(path)) continue;
      await File(path).delete();
      removed++;
    } on PathNotFoundException {
      // Gone already.
    } on FileSystemException {
      failed++;
    }
  }
  return StagingSweep(removed: removed, failed: failed);
}

bool _writingNow(String path) =>
    stagingCopiesInProgress.any((p) => _basename(p) == _basename(path));

String _basename(String path) => path.split(Platform.pathSeparator).last;
