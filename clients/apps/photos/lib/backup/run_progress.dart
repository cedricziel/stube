/// Where a run is, as a person would put it (mobile-apps 18.1).
enum RunPhase {
  /// The library is still being read: the totals are not known yet.
  discovering,

  /// Everything this run will take is known and being transferred.
  transferring,

  /// The run is over; this is its last report.
  ended,
}

/// What [ForegroundRun] tells an observer about one run, as it happens.
///
/// A snapshot: every field is the state of the run at that moment, so an observer needs no
/// history, and two snapshots with the same numbers are never reported one after the other.
/// It holds counts and a fixed stop code, never a name, a path, an id of an asset or an error
/// text.
///
/// **Counts.** An item is one resource of the library (a photo, a video, an edited
/// rendition) of the content it has now: an item that was edited meanwhile is counted under
/// its new content only. [itemsFound] is how many the run has taken in charge so far
/// (rows an earlier run left and items staged by this one); [itemsTotal] is the same number
/// once the whole library has been read, and `null` until then, or for good when the pass
/// could not finish (no access, no room, a failure, a stop). Items done in an earlier run
/// and unchanged are not looked at and not counted anywhere; an item that was edited but whose
/// content is what its Files link already holds is [alreadyBackedUp] (nothing is sent), not
/// part of either count and also unknown until the library has been read.
///
/// Every item is counted once in [itemsDone], [itemsSkipped] or [itemsFailed], when its turn
/// ends that way; a wait and its retry, content the server already held and two transfers at
/// once change nothing about that. [itemsWaiting] are those a wait was asked for (the
/// server's `Retry-After` or the backoff) and not yet over, also the ones left for a later
/// run; [itemsActive] are the transfers under way. [bytesDone] adds the sizes of the done
/// items, as [RunEnded.bytes] does at the end; [bytesTotal] is the sum of all items' sizes,
/// known with [itemsTotal]. Bytes sent of an item still under way are not reported.
final class RunProgress {
  /// A snapshot.
  const RunProgress({
    required this.runId,
    required this.phase,
    required this.itemsFound,
    required this.itemsTotal,
    required this.itemsDone,
    required this.itemsSkipped,
    required this.itemsFailed,
    required this.itemsWaiting,
    required this.itemsActive,
    required this.alreadyBackedUp,
    required this.bytesDone,
    required this.bytesTotal,
    required this.stopReason,
    this.holding,
    this.bytesActive = 0,
  });

  /// The ledger's row of this run.
  final int runId;

  /// Where the run is.
  final RunPhase phase;

  /// Items taken in charge so far.
  final int itemsFound;

  /// Items this run will take, once known.
  final int? itemsTotal;

  /// Items made done, by sending them or by linking content the server held.
  final int itemsDone;

  /// Items the server will never take.
  final int itemsSkipped;

  /// Items that counted a failed attempt.
  final int itemsFailed;

  /// Items waiting for a retry, now or in a later run.
  final int itemsWaiting;

  /// Items being transferred right now.
  final int itemsActive;

  /// Items whose content their Files link already held, once the library has been read.
  final int? alreadyBackedUp;

  /// Bytes of the items made done.
  final int bytesDone;

  /// Bytes of all items of the run, once known.
  final int? bytesTotal;

  /// Bytes the server has confirmed of the items under way, not yet in [bytesDone]. Reported in
  /// steps, not at every chunk; it moves while one large item goes, so a caller that must show
  /// life (the phone's progress card) has something to show between two items.
  final int bytesActive;

  /// Why the run stopped early (the codes of `RunEnded.stopReason`); set only in the last
  /// report, and `null` there when the run took everything.
  final String? stopReason;

  /// What a run that is still going sits out before it goes on, as a stop reason would name it.
  final String? holding;

  /// Whether the run is over; no report follows.
  bool get isFinal => phase == RunPhase.ended;

  @override
  bool operator ==(Object other) =>
      other is RunProgress &&
      other.runId == runId &&
      other.phase == phase &&
      other.itemsFound == itemsFound &&
      other.itemsTotal == itemsTotal &&
      other.itemsDone == itemsDone &&
      other.itemsSkipped == itemsSkipped &&
      other.itemsFailed == itemsFailed &&
      other.itemsWaiting == itemsWaiting &&
      other.itemsActive == itemsActive &&
      other.alreadyBackedUp == alreadyBackedUp &&
      other.bytesDone == bytesDone &&
      other.bytesTotal == bytesTotal &&
      other.stopReason == stopReason &&
      other.holding == holding &&
      other.bytesActive == bytesActive;

  @override
  int get hashCode => Object.hash(
    runId,
    phase,
    itemsFound,
    itemsTotal,
    itemsDone,
    itemsSkipped,
    itemsFailed,
    itemsWaiting,
    itemsActive,
    alreadyBackedUp,
    bytesDone,
    bytesTotal,
    stopReason,
    holding,
    bytesActive,
  );

  @override
  String toString() =>
      'RunProgress(run $runId, ${phase.name}, found $itemsFound of ${itemsTotal ?? '?'}, '
      'done $itemsDone, skipped $itemsSkipped, failed $itemsFailed, waiting $itemsWaiting, '
      'active $itemsActive, already ${alreadyBackedUp ?? '?'}, bytes $bytesDone of '
      '${bytesTotal ?? '?'}${stopReason == null ? '' : ', stop $stopReason'})';
}

/// Told about a run as it goes (see [RunProgress]). It is called on the run's isolate, in
/// order, and must return quickly; an error it throws, or a future it returns that fails, is
/// ignored and the run goes on.
typedef RunObserver = void Function(RunProgress progress);
