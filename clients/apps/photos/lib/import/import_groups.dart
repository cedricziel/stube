import 'import_queue.dart';

/// How far a Live Photo group (or a single item) got.
final class GroupStatus {
  /// The status of [parts], the rows of one group in the order they were added,
  /// among the [batchItems] of their batch.
  const GroupStatus(this.parts, [this.batchItems = const []]);

  /// The parts of the group.
  final List<ImportItemRow> parts;

  /// The items of the batch, to find what covers a part left out as a copy.
  final List<ImportItemRow> batchItems;

  /// Whether [part] is covered: it is `done` (imported, or already in the
  /// library), or it was left out as a copy of an item of the batch that is
  /// `done`. A part that failed, is held, was refused or is too large is not.
  bool covered(ImportItemRow part) {
    if (part.state == 'done') return true;
    if (part.state != 'skipped' || part.reason != 'duplicate') return false;
    return batchItems.any(
      (i) =>
          i.id != part.id &&
          i.blake3 != null &&
          i.blake3 == part.blake3 &&
          i.state == 'done',
    );
  }

  /// How many parts are covered.
  int get doneCount => parts.where(covered).length;

  /// Whether the group is done: only when every part is covered. Whether the
  /// server paired the parts is its own business and changes nothing here
  /// (design D9).
  bool get isDone => parts.isNotEmpty && doneCount == parts.length;

  /// Whether the group is done because every part is a copy of an earlier item
  /// (the same Live Photo shared twice): terminal, and nothing is lost.
  bool get isDuplicate => isDone && parts.every((p) => p.state == 'skipped');

  /// Whether a part needs the person: held, failed, cancelled, or left out for
  /// a reason that is not a covered copy (too large, refused, unreadable).
  bool get needsAttention => parts.any(
    (p) => !covered(p) && !_awaitsRepresentative(p) && _needy.contains(p.state),
  );

  static const _needy = ['held', 'failed', 'cancelled', 'skipped'];

  // A copy whose representative is still on its way is neither covered nor in
  // need of the person: it is covered when the representative is done.
  bool _awaitsRepresentative(ImportItemRow part) =>
      part.state == 'skipped' &&
      part.reason == 'duplicate' &&
      batchItems.any(
        (i) =>
            i.id != part.id &&
            i.blake3 != null &&
            i.blake3 == part.blake3 &&
            !_needy.contains(i.state),
      );
}

/// The names of a group's parts after a conflict is avoided (design D9: if
/// either part needs a rename, both take the same ` (n)` suffix).
///
/// [names] are the parts' file names, [taken] the names in the landing folder.
/// Returns null when none of [names] is taken. Otherwise the smallest `n` from
/// 2 for which no part's suffixed name is taken, applied to every part.
Map<String, String>? sharedSuffixNames(
  Map<String, String> names,
  Set<String> taken,
) {
  if (!names.values.any(taken.contains)) return null;
  for (var n = 2; ; n++) {
    final renamed = {
      for (final e in names.entries) e.key: suffixed(e.value, n),
    };
    if (!renamed.values.any(taken.contains)) return renamed;
  }
}

/// [name] with ` (n)` before its extension: `IMG_1.HEIC` is `IMG_1 (2).HEIC`.
String suffixed(String name, int n) {
  final dot = name.lastIndexOf('.');
  if (dot <= 0) return '$name ($n)';
  return '${name.substring(0, dot)} ($n)${name.substring(dot)}';
}

/// What the import knows about Live Photo groups: the two parts are two items
/// that share a `group_id`, each with its own keys and state (design D9).
final class ImportGroups {
  /// Groups over [queue]'s items.
  const ImportGroups(this.queue);

  /// The queue.
  final ImportQueue queue;

  /// The status of group [groupId] in [batchId], from one read of the batch:
  /// the parts are filtered out of the very list that covers a copy, so a
  /// restage between two reads can never show the parts of one moment and the
  /// batch of another. The parts keep the order they were added in.
  Future<GroupStatus> status(String batchId, String groupId) async {
    final items = await queue.items(batchId);
    return GroupStatus([
      for (final i in items)
        if (i.groupId == groupId) i,
    ], items);
  }

  /// The items of [batchId] whose asset the album add names: a single item and
  /// the still of a Live Photo, never a motion clip (it is not an album entry
  /// of its own).
  Future<List<ImportItemRow>> albumTargets(String batchId) async => [
    for (final i in await queue.items(batchId))
      if (i.part != 'motion') i,
  ];

  /// The person asked to retry group [groupId]: every part that failed or was
  /// held goes on from its own step, and a part that is done or still running
  /// is left alone, so nothing finished is uploaded again. Returns the ids of
  /// the parts that were moved.
  Future<List<String>> retry(
    String batchId,
    String groupId, {
    required DateTime now,
  }) async => [
    for (final p in await queue.groupItems(batchId, groupId))
      if (await queue.retryPart(p.id, now: now)) p.id,
  ];
}
