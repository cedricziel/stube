import 'backup_policy.dart';
import 'ledger_upload_state_store.dart';
import 'native_uploads.dart';

/// What [NativeReconcile.run] did.
final class NativeReconciled {
  /// A result.
  const NativeReconciled({
    this.moved = 0,
    this.dropped = 0,
    this.stillRunning = 0,
    this.failed = false,
    this.held = const {},
    this.journalUnreadable = false,
  });

  /// Chunks put into the session their item's policy now asks for.
  final int moved;

  /// Chunks deleted: their item is gone, or they could not be moved.
  final int dropped;

  /// Chunks whose task did not stop in time and which are left as they are.
  final int stillRunning;

  /// Whether the channel failed; what was not reached is left for the next run.
  final bool failed;

  /// The items whose chunks could not be put in order (a task that does not stop, a move or a drop
  /// that failed, an item the ledger could not answer for). A scheduled run hands nothing new over
  /// for these: their old chunk may still be going where the person does not want it to.
  final Set<String> held;

  /// Whether the journal as a whole could not be read: nothing is known about what the system
  /// holds, so a scheduled run hands nothing over at all.
  final bool journalUnreadable;
}

/// Brings the chunks the system holds in line with what the person wants now, before a scheduled
/// run hands over any more:
///
/// * chunk files nobody owns any more (the app was killed before it handed them over) are
///   deleted;
/// * with automatic backup off, every task stops and, once none runs, everything is dropped (a task
///   that does not end is counted in [NativeReconciled.stillRunning] and left for the next try);
/// * the chunk of an item that is no longer in the ledger is stopped and dropped (a second copy of a
///   photo nobody asks to back up);
/// * a chunk in a session that allows more networks than its item's policy does now is stopped and
///   moved to the right session, so nothing of it goes over mobile data after the person chose
///   Wi-Fi only; a stricter session's idle chunk is moved too, a running one finishes where it is.
///
/// A moved chunk has no task and no result: the handoff sends it again only when `HEAD` reports the
/// chunk's own offset, and drops it otherwise. Nothing is logged here.
final class NativeReconcile {
  /// A reconcile of the account [accountKey].
  const NativeReconcile({required this.uploads, required this.accountKey});

  /// The system's sessions.
  final NativeUploads uploads;

  /// The account's key.
  final String accountKey;

  /// Applies [automatic] (the switch) and [policy]; [wanted] says whether the ledger still has the
  /// item. With automatic off, [stillWanted] (when given) says whether it still is, and is asked
  /// right before each stop. Every step stands on its own: one that fails (the sweep, the stop, one item) is reported
  /// in [NativeReconciled.failed] and never keeps the next from running, so a failing tidy-up cannot
  /// leave uploads going after the person turned automatic backup off, or on a network they refused.
  Future<NativeReconciled> run({
    required bool automatic,
    required BackupPolicy policy,
    required Future<bool> Function(String itemKey) wanted,
    Future<bool> Function()? stillWanted,
  }) async {
    var moved = 0, dropped = 0, stillRunning = 0;
    var failed = false, journalUnreadable = false;
    final held = <String>{};
    NativeReconciled result() => NativeReconciled(
      moved: moved,
      dropped: dropped,
      stillRunning: stillRunning,
      failed: failed,
      held: held,
      journalUnreadable: journalUnreadable,
    );

    // Chunk files a killed app wrote and never handed over are deleted first (only the old ones: a
    // file that is just being written stays). The rest does not wait on it.
    try {
      await uploads.sweep();
    } on Object {
      failed = true;
    }
    if (!automatic) {
      try {
        // Stopped first, dropped only once nothing runs: a task that does not end in time is
        // counted, so the person can be told, and the next apply tries again. [stillWanted] is
        // asked right before each stop: a person who turned automatic backup on meanwhile keeps
        // what they turned on.
        if (stillWanted != null && !await stillWanted()) return result();
        await uploads.stopAll(accountKey, drop: false);
        final running = [
          for (final c in await uploads.list(accountKey))
            if (c.running) c,
        ];
        if (running.isNotEmpty) {
          stillRunning = running.length;
        } else if (stillWanted == null || await stillWanted()) {
          await uploads.stopAll(accountKey, drop: true);
        }
      } on Object {
        failed = true;
      }
      return result();
    }
    final List<NativeChunk> chunks;
    try {
      chunks = await uploads.list(accountKey);
    } on Object {
      failed = true;
      journalUnreadable = true;
      return result();
    }
    final gone = <String>{};
    for (final item in {for (final c in chunks) c.itemKey}) {
      try {
        if (!await wanted(item)) gone.add(item);
      } on Object {
        // An item the ledger cannot answer for is kept as it is, and gets nothing new.
        failed = true;
        held.add(item);
      }
    }
    for (final item in gone) {
      final mine = [
        for (final c in chunks)
          if (c.itemKey == item) c,
      ];
      try {
        if (mine.any((c) => c.running) &&
            !await uploads.quiesce(accountKey, item)) {
          stillRunning += mine.where((c) => c.running).length;
          held.add(item);
          continue;
        }
        for (final chunk in mine) {
          // Each on its own: one that fails or whose task started again does not keep the rest.
          try {
            if (await uploads.acknowledge(chunk)) {
              dropped++;
            } else {
              stillRunning++;
              held.add(item);
            }
          } on Object {
            failed = true;
            held.add(item);
          }
        }
      } on Object {
        failed = true;
        held.add(item);
      }
    }
    for (final chunk in chunks.where((c) => !gone.contains(c.itemKey))) {
      try {
        final target = NativeTransferPolicy.forResource(
          policy,
          ItemKeyCodec.decode(chunk.itemKey).resource,
        );
        final now = NativeTransferPolicy.ofSession(chunk.session);
        if (now == null || now == target) continue;
        if (chunk.running) {
          // A running chunk of a stricter session finishes where it is.
          if (!now.exceeds(target)) continue;
          if (!await uploads.quiesce(accountKey, chunk.itemKey)) {
            stillRunning++;
            held.add(chunk.itemKey);
            continue;
          }
        }
        if (await uploads.move(chunk, accountKey, target)) {
          moved++;
        } else if (await uploads.acknowledge(chunk)) {
          dropped++;
        } else {
          // It runs now: not dropped, and not sent anywhere new either.
          stillRunning++;
          held.add(chunk.itemKey);
        }
      } on Object {
        failed = true;
        held.add(chunk.itemKey);
      }
    }
    return result();
  }
}
