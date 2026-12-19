import 'dart:async';

import 'import_queue.dart';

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

  /// Whether nothing of the account is left: no row, no staging, no record.
  /// Only a clean sign-out lifts its fence.
  bool get clean =>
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
  /// A cancellation over [queue]; [deleteStaging] removes the staging of one
  /// batch (the account's `StagingArea.deleteBatch`) and [deleteUnadopted] all
  /// the staging of the account (`StagingArea.deleteAll`).
  ImportCancellation({
    required this.queue,
    required this.uploads,
    required this.deleteStaging,
    required this.deleteUnadopted,
    this.abortTimeout = const Duration(seconds: 10),
    this.abortBudget = const Duration(seconds: 30),
  });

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
    _fire(batchId);
    final stopped = await queue.cancelBatch(batchId);
    if (stopped == null) return _none;
    final aborted = await _abort(batchId, stopped.uploadPaths, _clock());
    final kept = await _delete(batchId) ? 0 : 1;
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
  /// 1. the handle is closed (nothing is adopted or recorded from now on) and
  ///    every batch is stopped in one transaction;
  /// 2. the server uploads are aborted, within the bounds;
  /// 3. each batch's staging is deleted and then the batch is forgotten; one
  ///    whose staging cannot be deleted keeps its (stopped) rows;
  /// 4. the account's staging that has no row is deleted;
  /// 5. the landing folder records are deleted.
  ///
  /// A second call finishes whatever a failure left.
  Future<CancelReport> signOut() async {
    queue.closeForSignOut();
    final stopped = await queue.cancelAll();
    final ids = stopped.keys.toList();
    for (final id in ids) {
      _fire(id);
    }
    var items = 0, aborted = 0, notAborted = 0;
    final clock = _clock();
    for (final id in ids) {
      items += stopped[id]!.items;
      final result = await _abort(id, stopped[id]!.uploadPaths, clock);
      aborted += result.$1;
      notAborted += result.$2;
    }
    var cleared = 0, kept = 0;
    for (final id in ids) {
      if (await _delete(id) && await _forget(id)) {
        cleared++;
      } else {
        kept++;
      }
    }
    var unadoptedCleared = 0, unadoptedKept = 0;
    try {
      final swept = await deleteUnadopted();
      unadoptedCleared = swept.deleted;
      unadoptedKept = swept.failed;
    } on Object {
      unadoptedKept = 1;
    }
    var landingCleared = true;
    try {
      await queue.forgetLandingFolders();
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
      await queue.endSignOut();
    } on Object {
      return report(fenceLifted: false);
    }
    return report();
  }

  static const _none = CancelReport(
    items: 0,
    uploadsAborted: 0,
    uploadsNotAborted: 0,
    batchesCleared: 0,
    batchesKept: 0,
  );

  Stopwatch _clock() => Stopwatch()..start();

  Future<(int, int)> _abort(
    String batchId,
    List<String> paths,
    Stopwatch spent,
  ) async {
    var done = 0, failed = 0;
    for (final path in paths) {
      final left = abortBudget - spent.elapsed;
      if (left <= Duration.zero) {
        failed++;
        continue;
      }
      // Asked again before every request: the session may change meanwhile.
      if (uploads.scope != queue.scope ||
          sessionBlocks.contains(await queue.sendBlockFor(batchId))) {
        failed++;
        continue;
      }
      try {
        await uploads
            .abort(path)
            .timeout(left < abortTimeout ? left : abortTimeout);
        done++;
      } on Object {
        failed++;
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

  Future<bool> _forget(String batchId) async {
    try {
      await queue.forgetBatch(batchId);
      return true;
    } on Object {
      return false;
    }
  }
}
