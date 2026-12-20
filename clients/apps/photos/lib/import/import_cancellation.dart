import 'dart:async';

import 'package:flutter/foundation.dart' show visibleForTesting;

import 'import_queue.dart';
import 'staging_area.dart';

/// Aborts an upload on the server: `DELETE /api/v1/uploads/{id}`
/// (`cancelUpload` in the generated client). It is bound to one account: it
/// carries that account's own client, never the app's current session. It needs
/// a live session, so a failure is expected and never stops a cancel or a
/// sign-out.
abstract interface class UploadAborter {
  /// The server and account this aborter's client belongs to.
  AccountScope get scope;

  /// Aborts the upload at [uploadPath].
  Future<void> abort(String uploadPath);
}

/// The time since a cancel or sign-out started, read from a monotonic clock.
typedef ElapsedClock = Duration Function();

/// What a cancel or a sign-out did.
final class CancelReport {
  /// A report.
  const CancelReport({
    required this.items,
    required this.uploadsAborted,
    required this.uploadsNotAborted,
    required this.batchesCleared,
    required this.batchesKept,
    this.unadoptedCleared = 0,
    this.unadoptedKept = 0,
    this.landingCleared = true,
    this.batchesLeft = 0,
    this.fenceLifted = true,
    this.refused,
  });

  /// Items that were stopped (no longer to be sent).
  final int items;

  /// Server uploads the abort reached.
  final int uploadsAborted;

  /// Server uploads the abort did not reach (failed, timed out, skipped for the
  /// session or past the overall bound); the server drops an unfinished upload
  /// by itself.
  final int uploadsNotAborted;

  /// Batches whose staging and rows were deleted.
  final int batchesCleared;

  /// Batches whose staging could not be deleted: their rows stay, so a second
  /// call finds them and finishes.
  final int batchesKept;

  /// Staged entries of the account that had no row (confirmed but not adopted,
  /// parked, unconfirmed, or a directory with no manifest) and were deleted.
  final int unadoptedCleared;

  /// Staged entries without a row that could not be deleted: a second call
  /// finds them again.
  final int unadoptedKept;

  /// Whether the landing folder records of the account were deleted. It does
  /// not depend on the staging.
  final bool landingCleared;

  /// Batch rows of the account that are still there when the sign-out ends
  /// (kept ones, or any that appeared while it ran): a row of any state counts.
  final int batchesLeft;

  /// Whether the fence could be lifted after a clean cleanup (false only when
  /// that write failed; a second call lifts it).
  final bool fenceLifted;

  /// Set when the sign-out did nothing because it does not own the teardown:
  /// another sign-out is live ([TeardownRefusal.active]), this handle is from
  /// before the account signed out and in again ([TeardownRefusal.stale]), or
  /// it lost the teardown on the way ([TeardownRefusal.lost]; what it had
  /// finished stands, nothing more is touched). A second call finishes it.
  final TeardownRefusal? refused;

  /// Whether nothing of the account is left: no row, no staging, no record.
  /// Only a clean sign-out lifts its fence.
  bool get clean =>
      refused == null &&
      batchesKept == 0 &&
      unadoptedKept == 0 &&
      landingCleared &&
      batchesLeft == 0 &&
      fenceLifted;
}

/// Cancels a batch and signs an account out of the import (design D11, D12).
///
/// Both first stop every further send, in one transaction: the batch is
/// `cancelled` and every unfinished item with it, so no claim of any step goes
/// from then on and a late answer to a request already in flight is discarded
/// by the guard of its write. A sign-out stops ALL the account's batches in one
/// transaction, before any remote or filesystem work, and closes the queue
/// handle so nothing can be adopted meanwhile. Only then does it abort the
/// server uploads (each bounded by [abortTimeout], all of them by
/// [abortBudget]), delete the staging and the rows, delete the account's staging
/// that has no row, and delete the landing folder records, each of which runs
/// whatever the others did. Files already linked in Files stay.
///
/// An abort is made only by an aborter of the queue's own account and only while
/// the session is the batch's (account and household); otherwise it is skipped
/// and counted, never made under another account. The local cleanup does not
/// depend on a remote abort: one that never answers is cut off.
final class ImportCancellation {
  /// A cancellation over [queue] for the staging of [area]: it deletes through
  /// [area] and only while [area] is the one of the queue's current epoch and
  /// account. A handle that recovered ([ImportQueue.recoverAfterSignIn]) needs a
  /// cancellation over the area of its new epoch; an older instance is refused
  /// (`refused: stale`) before it touches a row or a file, at the start of each
  /// operation and before each destructive step.
  ImportCancellation({
    required this.queue,
    required this.uploads,
    required StagingArea area,
    this.abortTimeout = const Duration(seconds: 10),
    this.abortBudget = const Duration(seconds: 30),
    this.lease = const Duration(minutes: 2),
    DateTime Function()? now,
    @visibleForTesting ElapsedClock Function()? startClock,
  }) : deleteStaging = area.deleteBatch,
       deleteUnadopted = area.deleteAll,
       _scope = area.scope,
       _epoch = area.epoch,
       _now = now ?? DateTime.now,
       _startClock = startClock ?? _monotonicClock;

  /// For tests that stand in for the staging area. It is bound the same way,
  /// to [boundEpoch] of the account of [queue]; production code uses the default
  /// constructor, which takes the area itself.
  @visibleForTesting
  ImportCancellation.withCallbacks({
    required this.queue,
    required this.uploads,
    required int boundEpoch,
    required this.deleteStaging,
    required this.deleteUnadopted,
    this.abortTimeout = const Duration(seconds: 10),
    this.abortBudget = const Duration(seconds: 30),
    this.lease = const Duration(minutes: 2),
    DateTime Function()? now,
    ElapsedClock Function()? startClock,
  }) : _scope = queue.scope,
       _epoch = boundEpoch,
       _now = now ?? DateTime.now,
       _startClock = startClock ?? _monotonicClock;

  final AccountScope _scope;
  final int _epoch;

  // Whether this instance still cleans up the generation of the account its
  // queue handle works under.
  bool get _bound => queue.epoch == _epoch && queue.scope == _scope;

  /// The queue of the account.
  final ImportQueue queue;

  /// Aborts server uploads.
  final UploadAborter uploads;

  /// Deletes the staging of a batch.
  final Future<void> Function(String batchId) deleteStaging;

  /// Deletes every staged entry of the account, whether or not it has a row.
  final Future<({int deleted, int failed})> Function() deleteUnadopted;

  /// The longest one abort may take.
  final Duration abortTimeout;

  /// The longest all the aborts of one cancel or sign-out may take together.
  final Duration abortBudget;

  /// How long a sign-out keeps the teardown without renewing it. It is renewed
  /// before every abort, every deletion of staging and every sweep. A teardown
  /// idle for longer is taken for a crashed one and another sign-out takes it
  /// over. This is only about who finishes the sign-out: what a paused one can
  /// still delete is bounded by the epoch of the staging directory and the
  /// owner check of the deleting transaction, not by this time.
  final Duration lease;

  final DateTime Function() _now;
  final ElapsedClock Function() _startClock;

  static ElapsedClock _monotonicClock() {
    final watch = Stopwatch()..start();
    return () => watch.elapsed;
  }

  final Map<String, Completer<void>> _signals = {};

  /// Completes when [batchId] is cancelled or its account signs out. Pass it
  /// as the `cancel` of the upload so the request in flight stops too.
  Future<void> signal(String batchId) =>
      (_signals[batchId] ??= Completer<void>()).future;

  void _fire(String batchId) {
    final signal = _signals[batchId] ??= Completer<void>();
    if (!signal.isCompleted) signal.complete();
  }

  /// The person cancelled batch [batchId]: nothing more is sent, the server
  /// uploads are aborted and the staging is deleted. A file already linked stays
  /// in Files.
  Future<CancelReport> cancelBatch(String batchId) async {
    if (!_bound) return _refused(TeardownRefusal.stale);
    _fire(batchId);
    final ({int items, List<String> uploadPaths})? stopped;
    try {
      stopped = await queue.cancelBatch(batchId, epoch: _epoch);
    } on ImportStaleGeneration {
      return _refused(TeardownRefusal.stale);
    }
    if (stopped == null) return _none;
    final aborted = await _abort(batchId, stopped.uploadPaths, _budget());
    final kept = _bound && await _delete(batchId) ? 0 : 1;
    return CancelReport(
      items: stopped.items,
      uploadsAborted: aborted.$1,
      uploadsNotAborted: aborted.$2,
      batchesCleared: 0,
      batchesKept: kept,
    );
  }

  /// The account signed out. In this order:
  ///
  /// 1. the handle is closed (nothing is adopted or recorded from now on), the
  ///    teardown is taken and every batch is stopped in one transaction;
  /// 2. the server uploads are aborted, within the bounds;
  /// 3. each batch's staging is deleted and then the batch is forgotten; one
  ///    whose staging cannot be deleted keeps its (stopped) rows;
  /// 4. the account's staging that has no row is deleted;
  /// 5. the landing folder records are deleted;
  /// 6. when nothing is left, the fence is lifted.
  ///
  /// One sign-out tears an account down at a time, whatever handle it runs on:
  /// the teardown is owned in the database. A sign-out that cannot take it
  /// (another one is live, or this handle is from before the account signed
  /// out and in again) does nothing and says why in [CancelReport.refused]; one
  /// that loses it on the way stops where it is. The teardown is renewed
  /// before every destructive step and checked again inside the transaction of
  /// each deletion of rows. A sign-out that did not finish releases it, and a
  /// second call (or, after the lease ran out, a call after a crash) takes it
  /// over and finishes.
  Future<CancelReport> signOut() async {
    if (!_bound) return _refused(TeardownRefusal.stale);
    queue.closeForSignOut();
    final start = await queue.beginTeardown(
      now: _now(),
      lease: lease,
      epoch: _epoch,
    );
    final teardown = start.teardown;
    if (teardown == null) return _refused(start.refusal!);
    try {
      return await _tearDown(teardown);
    } on ImportTeardownLost {
      return _refused(TeardownRefusal.lost);
    } finally {
      try {
        await queue.releaseTeardown(teardown.token);
      } on Object {
        // The lease runs out and another sign-out takes it over.
      }
    }
  }

  Future<void> _hold(Teardown teardown) async {
    if (!_bound) throw const ImportTeardownLost();
    var held = false;
    try {
      held = await queue.holdTeardown(teardown.token, now: _now());
    } on Object {
      // Not proven: nothing destructive goes on.
    }
    if (!held) throw const ImportTeardownLost();
  }

  Future<CancelReport> _tearDown(Teardown teardown) async {
    final stopped = teardown.stopped;
    final ids = stopped.keys.toList();
    for (final id in ids) {
      _fire(id);
    }
    var items = 0, aborted = 0, notAborted = 0;
    final budget = _budget();
    for (final id in ids) {
      items += stopped[id]!.items;
      await _hold(teardown);
      final result = await _abort(id, stopped[id]!.uploadPaths, budget);
      aborted += result.$1;
      notAborted += result.$2;
    }
    var cleared = 0, kept = 0;
    for (final id in ids) {
      await _hold(teardown);
      if (await _delete(id) && await _forget(id, teardown)) {
        cleared++;
      } else {
        kept++;
      }
    }
    var unadoptedCleared = 0, unadoptedKept = 0;
    await _hold(teardown);
    try {
      final swept = await deleteUnadopted();
      unadoptedCleared = swept.deleted;
      unadoptedKept = swept.failed;
    } on Object {
      unadoptedKept = 1;
    }
    var landingCleared = true;
    try {
      await queue.forgetLandingFolders(teardown.token);
    } on ImportTeardownLost {
      rethrow;
    } on Object {
      landingCleared = false;
    }
    var left = 1;
    try {
      left = (await queue.batches()).length;
    } on Object {
      // Not known: not clean.
    }
    CancelReport report({bool fenceLifted = true}) => CancelReport(
      items: items,
      uploadsAborted: aborted,
      uploadsNotAborted: notAborted,
      batchesCleared: cleared,
      batchesKept: kept,
      unadoptedCleared: unadoptedCleared,
      unadoptedKept: unadoptedKept,
      landingCleared: landingCleared,
      batchesLeft: left,
      fenceLifted: fenceLifted,
    );
    // The fence stays until nothing of the account is left; a second call
    // finishes the cleanup and lifts it.
    if (!report().clean) return report();
    try {
      await queue.endSignOut(teardown.token);
    } on ImportTeardownLost {
      rethrow;
    } on Object {
      return report(fenceLifted: false);
    }
    return report();
  }

  static CancelReport _refused(TeardownRefusal why) => CancelReport(
    items: 0,
    uploadsAborted: 0,
    uploadsNotAborted: 0,
    batchesCleared: 0,
    batchesKept: 0,
    refused: why,
  );

  static const _none = CancelReport(
    items: 0,
    uploadsAborted: 0,
    uploadsNotAborted: 0,
    batchesCleared: 0,
    batchesKept: 0,
  );

  _AbortBudget _budget() => _AbortBudget(abortBudget, _startClock());

  /// Aborts [paths], each within [abortTimeout] and all of them within what [budget] has left.
  /// Whatever is not tried or does not answer is counted as not aborted.
  Future<(int, int)> _abort(
    String batchId,
    List<String> paths,
    _AbortBudget budget,
  ) async {
    var done = 0, failed = 0;
    for (final path in paths) {
      // Spent already (by the time or by an abort that ran into the end of it): nothing more
      // goes out, in this batch or any other.
      if (budget.spent) {
        failed++;
        continue;
      }
      // Asked again before every request: the session may change meanwhile.
      if (uploads.scope != queue.scope ||
          sessionBlocks.contains(await queue.sendBlockFor(batchId))) {
        failed++;
        continue;
      }
      // What is left is read now, after that wait, so a request never gets time that passed.
      final left = budget.left;
      if (left == null) {
        failed++;
        continue;
      }
      final limit = left < abortTimeout ? left : abortTimeout;
      var cutOff = false;
      try {
        await uploads
            .abort(path)
            .timeout(
              limit,
              onTimeout: () {
                cutOff = true;
                throw TimeoutException('abort', limit);
              },
            );
        done++;
      } on Object {
        failed++;
        // The cut-off that was the end of the budget is the end of it, whatever the clock reads
        // a moment later: a timer can fire a little early.
        if (cutOff && left <= abortTimeout) budget.end();
      }
    }
    return (done, failed);
  }

  Future<bool> _delete(String batchId) async {
    try {
      await deleteStaging(batchId);
      return true;
    } on Object {
      return false;
    }
  }

  Future<bool> _forget(String batchId, Teardown teardown) async {
    try {
      await queue.forgetBatch(batchId, teardown: teardown.token);
      return true;
    } on ImportTeardownLost {
      rethrow;
    } on Object {
      return false;
    }
  }
}

/// What is left of the time all the aborts of one cancel or sign-out may take together.
final class _AbortBudget {
  _AbortBudget(this._total, this._elapsed);

  /// The shortest time a request can be given: the timer's tick.
  static const _tick = Duration(milliseconds: 1);

  final Duration _total;
  final ElapsedClock _elapsed;
  bool _ended = false;

  /// Nothing more can be sent: the budget is used up, or what is left is less than a tick.
  bool get spent => _ended || left == null;

  /// What is left, read now; null when it is less than a tick (and then it stays spent).
  Duration? get left {
    if (_ended) return null;
    final rest = _total - _elapsed();
    if (rest < _tick) {
      _ended = true;
      return null;
    }
    return rest;
  }

  /// Ends the budget.
  void end() => _ended = true;
}
