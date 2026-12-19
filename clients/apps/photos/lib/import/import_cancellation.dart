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
  });

  /// Items that were stopped (no longer to be sent).
  final int items;

  /// Server uploads the abort reached.
  final int uploadsAborted;

  /// Server uploads the abort did not reach; the server drops an unfinished
  /// upload by itself.
  final int uploadsNotAborted;

  /// Batches whose staging and rows were deleted.
  final int batchesCleared;

  /// Batches whose staging could not be deleted: their rows stay, so a second
  /// call finds them and finishes.
  final int batchesKept;
}

/// Cancels a batch and signs an account out of the import (design D11, D12).
///
/// Both first stop every further send, in one transaction: the batch is
/// `cancelled` and every unfinished item with it, so no claim of any step goes
/// from then on and a late answer to a request already in flight is discarded
/// by the guard of its write. Only then does it abort the server uploads, delete
/// the staging and, for a sign-out, delete the rows. Files already linked in
/// Files stay.
///
/// An abort is made only by an aborter of the queue's own account and only while
/// the session is the batch's (account and household); otherwise it is skipped
/// and counted, never made under another account. The local cleanup does not
/// wait for it and does not depend on it.
final class ImportCancellation {
  /// A cancellation over [queue]; [deleteStaging] removes the staging of one
  /// batch (the account's `StagingArea.deleteBatch`).
  ImportCancellation({
    required this.queue,
    required this.uploads,
    required this.deleteStaging,
  });

  /// The queue of the account.
  final ImportQueue queue;

  /// Aborts server uploads.
  final UploadAborter uploads;

  /// Deletes the staging of a batch.
  final Future<void> Function(String batchId) deleteStaging;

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
    final aborted = await _abort(batchId, stopped.uploadPaths);
    final kept = await _delete(batchId) ? 0 : 1;
    return CancelReport(
      items: stopped.items,
      uploadsAborted: aborted.$1,
      uploadsNotAborted: aborted.$2,
      batchesCleared: 0,
      batchesKept: kept,
    );
  }

  /// The account signed out: every batch is stopped, its server uploads are
  /// aborted, its staging is deleted and then the batches and the landing
  /// folder records are deleted. A batch whose staging cannot be deleted keeps
  /// its (stopped) rows, so a second call finishes it.
  Future<CancelReport> signOut() async {
    var items = 0, aborted = 0, notAborted = 0, cleared = 0, kept = 0;
    final ids = [for (final b in await queue.batches()) b.id];
    for (final id in ids) {
      _fire(id);
    }
    for (final id in ids) {
      final stopped = await queue.cancelBatch(id);
      if (stopped != null) {
        items += stopped.items;
        final result = await _abort(id, stopped.uploadPaths);
        aborted += result.$1;
        notAborted += result.$2;
      }
      if (await _delete(id)) {
        await queue.forgetBatch(id);
        cleared++;
      } else {
        kept++;
      }
    }
    if (kept == 0) await queue.forgetLandingFolders();
    return CancelReport(
      items: items,
      uploadsAborted: aborted,
      uploadsNotAborted: notAborted,
      batchesCleared: cleared,
      batchesKept: kept,
    );
  }

  static const _none = CancelReport(
    items: 0,
    uploadsAborted: 0,
    uploadsNotAborted: 0,
    batchesCleared: 0,
    batchesKept: 0,
  );

  Future<(int, int)> _abort(String batchId, List<String> paths) async {
    var done = 0, failed = 0;
    for (final path in paths) {
      // Asked again before every request: the session may change meanwhile.
      if (uploads.scope != queue.scope ||
          sessionBlocks.contains(await queue.sendBlockFor(batchId))) {
        failed++;
        continue;
      }
      try {
        await uploads.abort(path);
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
}
