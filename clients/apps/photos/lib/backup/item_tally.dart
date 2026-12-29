/// How far a run is, in items as backup counts them (see `library_items.dart`): the parts of one
/// photo or video of the library have their turns apart, and the item's turn ends with the last.
library;

/// How a part's turn ended; a later value is worse, and an item ends as its worst part did.
enum PartEnd {
  /// Stube already had it.
  already,

  /// Sent and confirmed.
  uploaded,

  /// Left out.
  skipped,

  /// Not this run's work after all: left for a later run, also after a failed attempt,
  /// replaced or unreadable.
  left,

  /// Failed.
  failed,
}

/// The turns of a run, by item. Every change costs the same however large the run is.
final class ItemTally {
  // The parts still to have their turn, and how the others ended, by library id.
  final _open = <String, Set<String>>{};
  final _ended = <String, Map<String, PartEnd>>{};
  final _closed = <String, PartEnd>{};
  final _counts = <PartEnd, int>{};

  /// Items with a part still to have its turn.
  int get left => _open.length;

  /// Items whose turn is over.
  int get over => _closed.length;

  /// Items whose turn ended as [end].
  int ended(PartEnd end) => _counts[end] ?? 0;

  /// How many parts of [localId] still have their turn.
  int openParts(String localId) => _open[localId]?.length ?? 0;

  /// [resource] of [localId] stands as [end] from before: without a turn of its own, it counts
  /// when the turn of the item's other parts ends.
  void stands(String localId, String resource, PartEnd end) =>
      (_ended[localId] ??= {})[resource] = end;

  /// [resource] of [localId] is to have its turn, also again.
  void open(String localId, String resource) {
    _reopen(localId);
    _ended[localId]?.remove(resource);
    (_open[localId] ??= {}).add(resource);
  }

  /// The turn of [resource] of [localId] ended as [end].
  void close(String localId, String resource, PartEnd end) {
    final open = _open[localId];
    if (open == null || !open.remove(resource)) return;
    (_ended[localId] ??= {})[resource] = end;
    if (open.isNotEmpty) return;
    _open.remove(localId);
    _settle(localId);
  }

  /// The failed parts were put back to be sent: their items count as open again, as the Backup
  /// screen says, whether or not this run still gives them a turn.
  void retried() {
    for (final MapEntry(key: localId, value: ends) in _ended.entries) {
      if (!ends.containsValue(PartEnd.failed)) continue;
      final over = _closed.containsKey(localId);
      _reopen(localId);
      ends.updateAll((_, end) => end == PartEnd.failed ? PartEnd.left : end);
      if (over) _settle(localId);
    }
  }

  void _settle(String localId) {
    final worst = _ended[localId]!.values.reduce(
      (a, b) => a.index > b.index ? a : b,
    );
    _closed[localId] = worst;
    _counts[worst] = ended(worst) + 1;
  }

  void _reopen(String localId) {
    final was = _closed.remove(localId);
    if (was != null) _counts[was] = ended(was) - 1;
  }
}
