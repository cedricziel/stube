import 'import_queue.dart';

/// How far a Live Photo group (or a single item) got.
final class GroupStatus {
  /// The status of [parts], the rows of one group in the order they were added.
  const GroupStatus(this.parts);

  /// The parts of the group.
  final List<ImportItemRow> parts;

  /// How many parts are `done`.
  int get doneCount => parts.where((p) => p.state == 'done').length;

  /// Whether the group is done: only when every part is. Whether the server
  /// paired the parts is its own business and changes nothing here (design D9).
  bool get isDone => parts.isNotEmpty && doneCount == parts.length;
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

  /// The status of group [groupId] in [batchId].
  Future<GroupStatus> status(String batchId, String groupId) async =>
      GroupStatus(await queue.groupItems(batchId, groupId));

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
  Future<List<String>> retry(String batchId, String groupId) async => [
    for (final p in await queue.groupItems(batchId, groupId))
      if (await queue.retryPart(p.id)) p.id,
  ];
}
