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
  });

  /// Chunks put into the session their item's policy now asks for.
  final int moved;

  /// Chunks deleted: their item is gone, or they could not be moved.
  final int dropped;

  /// Chunks whose task did not stop in time and which are left as they are.
  final int stillRunning;

  /// Whether the channel failed; what was not reached is left for the next run.
  final bool failed;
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
  /// item.
  Future<NativeReconciled> run({
    required bool automatic,
    required BackupPolicy policy,
    required Future<bool> Function(String itemKey) wanted,
  }) async {
    var moved = 0, dropped = 0, stillRunning = 0;
    try {
      // Chunk files a killed app wrote and never handed over are deleted first (only the old ones:
      // a file that is just being written stays).
      await uploads.sweep();
      if (!automatic) {
        // Stopped first, dropped only once nothing runs: a task that does not end in time is
        // counted, so the person can be told, and the next apply tries again.
        await uploads.stopAll(accountKey, drop: false);
        final running = [
          for (final c in await uploads.list(accountKey))
            if (c.running) c,
        ];
        if (running.isNotEmpty) {
          return NativeReconciled(stillRunning: running.length);
        }
        await uploads.stopAll(accountKey, drop: true);
        return const NativeReconciled();
      }
      final chunks = await uploads.list(accountKey);
      final gone = <String>{};
      for (final item in {for (final c in chunks) c.itemKey}) {
        if (!await wanted(item)) gone.add(item);
      }
      for (final item in gone) {
        final mine = [
          for (final c in chunks)
            if (c.itemKey == item) c,
        ];
        if (mine.any((c) => c.running) &&
            !await uploads.quiesce(accountKey, item)) {
          stillRunning += mine.where((c) => c.running).length;
          continue;
        }
        for (final chunk in mine) {
          await uploads.acknowledge(chunk);
          dropped++;
        }
      }
      for (final chunk in chunks.where((c) => !gone.contains(c.itemKey))) {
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
            continue;
          }
        }
        if (await uploads.move(chunk, accountKey, target)) {
          moved++;
        } else {
          await uploads.acknowledge(chunk);
          dropped++;
        }
      }
    } on Object {
      return NativeReconciled(
        moved: moved,
        dropped: dropped,
        stillRunning: stillRunning,
        failed: true,
      );
    }
    return NativeReconciled(
      moved: moved,
      dropped: dropped,
      stillRunning: stillRunning,
    );
  }
}
