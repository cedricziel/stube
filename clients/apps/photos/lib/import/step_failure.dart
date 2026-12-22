import 'dart:math';

import 'package:stube_core/upload.dart';

import '../backup/backup_problem.dart';

/// What a failed step of an item does next (design D13).
sealed class StepAction {
  const StepAction();
}

/// Try the same step again after [after]; the item keeps its state.
final class StepRetry extends StepAction {
  /// Wait [after], naming [reason].
  const StepRetry(this.reason, this.after);

  /// The named cause the person sees.
  final String reason;

  /// How long to wait.
  final Duration after;
}

/// Wait until the account signs in again; no timer wakes it.
final class StepWaitForSignIn extends StepAction {
  /// The account has to sign in.
  const StepWaitForSignIn();
}

/// Needs the person's decision.
final class StepHold extends StepAction {
  /// Hold naming [reason].
  const StepHold(this.reason);

  /// The named cause.
  final String reason;
}

/// The server will never take this item; leave it out.
final class StepSkip extends StepAction {
  /// Skip naming [reason], with the server's [maxSize] when it said one.
  const StepSkip(this.reason, {this.maxSize});

  /// The named cause.
  final String reason;

  /// The largest upload the server advertised, in bytes.
  final int? maxSize;
}

/// The wait after the [attempts]th failure: the backup's backoff (1 s, doubling,
/// at most 15 minutes) with half of it random, so a crowd of phones does not
/// come back at once. [jitter] returns a number in `[0, 1]`.
Duration backoff(int attempts, {required double Function() jitter}) =>
    const BackupBackoff(cap: longestWait)
        .delay(attempts < 0 ? 0 : attempts, jitter: jitter);

/// The longest an item waits for what the import's own backoff decides (a lost connection, an
/// unreachable server): the person is looking at this, and the other items of the share go on
/// meanwhile. A wait the server asked for, and one for storage, are not cut.
const longestWait = Duration(minutes: 2);

/// What a failed request of the import does, from the upload SDK's failure
/// shapes: one table for the link and the upload, so both treat a 429, a 507 or
/// a refused token the same way.
///
/// The pace and size answers are the backup's (`classifyUploadFailure`, mobile-apps
/// D17): a server's own wait is honoured in full, a full store pauses for
/// [storageRecheckAfter] naming the scope, a too large file is left out. What the
/// import adds is what it does with the rest: a refused token waits for a
/// sign-in, a refusal holds the item, anything unknown holds it as unconfirmed.
StepAction actionFor(
  UploadFailure failure, {
  required int attempts,
  double Function()? jitter,
}) {
  final random = jitter ?? Random().nextDouble;
  final outcome = classifyUploadFailure(
    failure,
    attempt: attempts,
    backoff: const BackupBackoff(),
    jitter: random,
  );
  switch (outcome) {
    case PauseForStorage(:final scope, :final recheckAfter):
      return StepRetry(
        scope == StorageScope.unknown
            ? 'insufficient_storage'
            : 'insufficient_storage:${scope.name}',
        recheckAfter,
      );
    case SkipTooLarge(:final limit):
      return StepSkip('too_large', maxSize: limit);
    case WaitFor(:final wait, :final askedByServer):
      return StepRetry(
        _waitReason(failure),
        askedByServer || wait <= longestWait ? wait : longestWait,
      );
    case null:
      return _other(failure, backoff(attempts, jitter: random));
  }
}

String _waitReason(UploadFailure failure) {
  switch (failure) {
    case UploadServerFailure(:final status):
      return status == 429 ? 'rate_limited' : 'server_busy';
    case UploadFailed(:final kind):
      return switch (kind) {
        UploadFailureKind.network => 'network',
        UploadFailureKind.timedOut => 'timed_out',
        _ => 'busy',
      };
  }
}

// What the backup's pace and size answers leave: the answers about who is
// asking and the faults only the import acts on.
StepAction _other(UploadFailure failure, Duration wait) {
  switch (failure) {
    case UploadServerFailure(:final status):
      if (status == 401) return const StepWaitForSignIn();
      if (status == 403) return const StepHold('access');
      if (status == 408) return StepRetry('timed_out', wait);
      return const StepHold('unconfirmed');
    case UploadFailed(:final kind):
      return switch (kind) {
        UploadFailureKind.signInRequired => const StepWaitForSignIn(),
        UploadFailureKind.authRetry => StepRetry(
          'auth_retry',
          const Duration(seconds: 5),
        ),
        UploadFailureKind.sessionUnavailable ||
        UploadFailureKind.stateUnavailable => StepRetry('unavailable', wait),
        UploadFailureKind.offsetMismatch ||
        UploadFailureKind.uploadGone => StepRetry('resuming', wait),
        UploadFailureKind.forbidden => const StepHold('access'),
        UploadFailureKind.transportSecurity => const StepHold(
          'transport_security',
        ),
        UploadFailureKind.cancelled => StepRetry('cancelled', Duration.zero),
        _ => const StepHold('unconfirmed'),
      };
  }
}
