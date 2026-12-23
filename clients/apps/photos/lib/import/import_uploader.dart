import 'dart:async';
import 'dart:math';

import 'package:stube_core/upload.dart';

import 'import_queue.dart';
import 'step_failure.dart';

/// What the import needs from the resumable uploader: the SDK's
/// [ResumableUploader] satisfies it through [ResumableBlobUploads].
abstract interface class BlobUploads {
  /// Uploads [size] bytes from [source] whose BLAKE3 is [blake3] under
  /// [itemKey] (the item's create key, see `ImportUploadStateStore`), continuing the upload saved for that key. Expected outcomes are
  /// returned, never thrown.
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    void Function(int bytes)? onProgress,
  });
}

/// [BlobUploads] over the SDK's uploader. Its state store is the queue's own
/// `ImportUploadStateStore`, so the upload key and path live in the item row.
final class ResumableBlobUploads implements BlobUploads {
  /// Uploads through [uploader].
  const ResumableBlobUploads(this.uploader);

  /// The SDK's uploader.
  final ResumableUploader uploader;

  @override
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    void Function(int bytes)? onProgress,
  }) => uploader.upload(
    itemKey: itemKey,
    blake3: blake3,
    size: size,
    source: source,
    cancel: cancel,
    onProgress: onProgress,
  );
}

/// Where the bytes of an item's staged copy are read from.
abstract interface class StagedUploadSources {
  /// A source over [item]'s staged copy.
  UploadSource of(ImportItemRow item);
}

/// What one run of the upload step did for an item.
enum UploadStep {
  /// The server stored the bytes; the item is `linking`.
  uploaded,

  /// The server already held the bytes; the item is `linking`.
  alreadyPresent,

  /// The step waits ([UploadOutcome.reason], [UploadOutcome.retryAt]).
  waiting,

  /// The step needs the person ([UploadOutcome.reason]).
  held,

  /// The server will never take the item ([UploadOutcome.reason]).
  skipped,

  /// The caller cancelled; nothing was written.
  cancelled,

  /// The item changed while the step ran (restaged, other keys or folder, or
  /// decided another way); nothing was written.
  stale,

  /// The item is not in `uploading`, or has no hash yet.
  notDue,

  /// The batch may not import now ([UploadOutcome.reason]: its hold); no
  /// request was made.
  blocked,
}

/// The result of [ImportUploader.upload].
final class UploadOutcome {
  /// An outcome of [step].
  const UploadOutcome(this.step, {this.reason, this.retryAt, this.maxSize});

  /// What happened.
  final UploadStep step;

  /// The named cause, when waiting, held or skipped.
  final String? reason;

  /// When a waiting step is due again; null for a wait with no time.
  final DateTime? retryAt;

  /// For a skip because the file is too large: the server's limit in bytes,
  /// when it advertised a usable one.
  final int? maxSize;
}

/// Uploads the bytes of an item the server does not hold (design D1 step 5) and
/// hands it on to the link step.
///
/// The uploader's progress (upload key and path) lives in the item row, so a
/// restart or a killed process resumes the same upload; a retryable failure
/// keeps it. The upload is claimed first ([ImportQueue.claimStep]): the batch
/// is not held and nothing the item waits for is due. Every write names the
/// item as the step found it ([StepIdentity]).
final class ImportUploader {
  /// An uploader over [queue]'s items.
  ImportUploader({
    required this.queue,
    required this.uploads,
    required this.sources,
    DateTime Function()? now,
    double Function()? jitter,
  }) : _now = now ?? DateTime.now,
       _jitter = jitter ?? Random().nextDouble;

  /// The queue the outcome is written to.
  final ImportQueue queue;

  /// The resumable upload.
  final BlobUploads uploads;

  /// Where staged bytes are read from.
  final StagedUploadSources sources;

  final DateTime Function() _now;
  final double Function() _jitter;

  /// Uploads [itemId], which must be in `uploading` and hashed. Completing
  /// [cancel] stops the request in flight and writes nothing.
  ///
  /// The signal is watched from the first moment, before any await, so one that
  /// is already complete, or arrives while the queue is read, is seen before a
  /// source is opened or the adapter is called. A [cancel] that fails counts as
  /// completed: the caller's signal is broken, and stopping is the side that
  /// writes nothing. No error of it escapes.
  ///
  /// [onProgress] hears the bytes the server has confirmed of this item as the upload moves.
  Future<UploadOutcome> upload(
    String itemId, {
    Future<void>? cancel,
    void Function(int bytes)? onProgress,
  }) async {
    var cancelled = false;
    final signal = cancel?.then<void>(
      (_) {
        cancelled = true;
      },
      onError: (Object _, StackTrace _) {
        cancelled = true;
      },
    );
    try {
      final item =
          await queue.item(itemId) ?? (throw const ImportUnknownItem());
      final blake3 = item.blake3;
      if (item.state != 'uploading' || blake3 == null) {
        return const UploadOutcome(UploadStep.notDue);
      }
      final owner = await queue.batch(item.batchId);
      final identity = StepIdentity.of(item, owner);
      final claim = await queue.claimStep(
        item.id,
        identity: identity,
        from: 'uploading',
        now: _now(),
      );
      switch (claim.kind) {
        case SendClaimKind.stale:
          return const UploadOutcome(UploadStep.stale);
        case SendClaimKind.blocked:
          return UploadOutcome(UploadStep.blocked, reason: claim.reason);
        case SendClaimKind.waiting:
          return UploadOutcome(
            UploadStep.waiting,
            reason: claim.reason,
            retryAt: claim.retryAt,
          );
        case SendClaimKind.go:
          break;
        case SendClaimKind.notDue || SendClaimKind.reconcile:
          return const UploadOutcome(UploadStep.notDue);
      }
      // The claim came first: a held batch or a parked item never opens its
      // staged source. The uploader's state is addressed by the create key the
      // step began with, so nothing it saves or clears late can reach a
      // replacement of the item.
      // A cancel that came during the reads above stops here: no source is
      // opened and the adapter is not called. The claim of an upload writes
      // nothing, so the item stays as it was and no attempt is counted.
      if (cancelled) return const UploadOutcome(UploadStep.cancelled);
      final result = await uploads.upload(
        itemKey: item.createKey,
        blake3: blake3,
        size: item.size,
        source: sources.of(item),
        cancel: signal,
        onProgress: onProgress,
      );
      // A reply that reaches a call the caller cancelled is discarded, whatever it
      // says: nothing is written, and a stored blob is found again by the next run.
      if (cancelled) return const UploadOutcome(UploadStep.cancelled);
      switch (result) {
        case UploadCompleted():
          return await _done(item, identity, UploadStep.uploaded);
        case UploadAlreadyPresent():
          return await _done(item, identity, UploadStep.alreadyPresent);
        case UploadFailure():
          return await _failed(item, identity, result);
      }
    } on ImportStaleGeneration {
      // The account signed out and in again while this step was in flight: the
      // handle is from the old generation and every write is refused, so the
      // late answer is dropped like one for a cancelled batch.
      return UploadOutcome(cancelled ? UploadStep.cancelled : UploadStep.stale);
    }
  }

  Future<UploadOutcome> _done(
    ImportItemRow item,
    StepIdentity identity,
    UploadStep step,
  ) async {
    final write = await queue.recordUploaded(item.id, identity: identity);
    return _written(write, UploadOutcome(step));
  }

  Future<UploadOutcome> _failed(
    ImportItemRow item,
    StepIdentity identity,
    UploadFailure f,
  ) async {
    if (f case UploadFailed(kind: UploadFailureKind.cancelled)) {
      return const UploadOutcome(UploadStep.cancelled);
    }
    final action = switch (f) {
      UploadFailed(kind: UploadFailureKind.sourceChanged) => const StepHold(
        'content_changed',
      ),
      UploadFailed(kind: UploadFailureKind.sourceUnreadable) => const StepHold(
        'unreadable',
      ),
      _ => actionFor(f, attempts: item.attempts, jitter: _jitter),
    };
    switch (action) {
      case StepHold(:final reason):
        final write = await queue.holdStep(
          item.id,
          identity: identity,
          step: 'uploading',
          reason: reason,
        );
        return _written(write, UploadOutcome(UploadStep.held, reason: reason));
      case StepSkip(:final reason, :final maxSize):
        final write = await queue.skipStep(
          item.id,
          identity: identity,
          step: 'uploading',
          reason: reason,
        );
        return _written(
          write,
          UploadOutcome(UploadStep.skipped, reason: reason, maxSize: maxSize),
        );
      case StepWaitForSignIn():
        return _park(item, identity, ImportQueue.signInWait, null);
      case StepRetry(:final reason, :final after):
        return _park(item, identity, reason, _now().add(after));
    }
  }

  Future<UploadOutcome> _park(
    ImportItemRow item,
    StepIdentity identity,
    String reason,
    DateTime? retryAt,
  ) async {
    final write = await queue.parkStep(
      item.id,
      identity: identity,
      step: 'uploading',
      reason: reason,
      retryAt: retryAt,
    );
    return _written(
      write,
      UploadOutcome(UploadStep.waiting, reason: reason, retryAt: retryAt),
    );
  }

  // Only a write that was applied reports what the step did. The item
  // changed under the step (restaged, re-keyed, re-homed): stale. It is no
  // longer uploading (held, linked, decided another way): not due. Either way
  // nothing was written over it.
  UploadOutcome _written(PlanWrite write, UploadOutcome outcome) =>
      switch (write) {
        PlanWrite.applied => outcome,
        PlanWrite.stale => const UploadOutcome(UploadStep.stale),
        PlanWrite.alreadyDecided => const UploadOutcome(UploadStep.notDue),
      };
}
