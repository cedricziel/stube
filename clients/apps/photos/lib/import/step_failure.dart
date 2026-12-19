import 'package:stube_core/upload.dart';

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

/// The longest a retry waits without the server naming a time.
const maxBackoff = Duration(minutes: 15);

/// How long a full quota pauses an item.
const quotaPause = Duration(minutes: 15);

/// The wait after the [attempts]th failure: 5 s, doubling, capped at
/// [maxBackoff].
Duration backoff(int attempts) {
  final seconds = 5 * (1 << attempts.clamp(0, 10));
  final wait = Duration(seconds: seconds);
  return wait > maxBackoff ? maxBackoff : wait;
}

/// What a failed request of the import does, from the upload SDK's failure
/// shapes: one table for the link and the upload, so both treat a 429, a 507 or
/// a refused token the same way.
StepAction actionFor(UploadFailure failure, {required int attempts}) {
  final wait = backoff(attempts);
  switch (failure) {
    case UploadServerFailure(:final status, :final retryAfter, :final scope):
      if (status == 429) return StepRetry('rate_limited', retryAfter ?? wait);
      if (status == 507) {
        return StepRetry(
          scope == null
              ? 'insufficient_storage'
              : 'insufficient_storage:$scope',
          quotaPause,
        );
      }
      if (status == 401) return const StepWaitForSignIn();
      if (status == 403) return const StepHold('access');
      if (status == 413) return const StepSkip('too_large');
      if (status == 408) return StepRetry('timed_out', wait);
      if (status >= 500) return StepRetry('server_busy', retryAfter ?? wait);
      return const StepHold('unconfirmed');
    case UploadFailed(:final kind, :final maxSize):
      return switch (kind) {
        UploadFailureKind.signInRequired => const StepWaitForSignIn(),
        UploadFailureKind.authRetry => StepRetry(
          'auth_retry',
          const Duration(seconds: 5),
        ),
        UploadFailureKind.network => StepRetry('network', wait),
        UploadFailureKind.timedOut => StepRetry('timed_out', wait),
        UploadFailureKind.busy => StepRetry('busy', const Duration(seconds: 5)),
        UploadFailureKind.sessionUnavailable ||
        UploadFailureKind.stateUnavailable => StepRetry('unavailable', wait),
        UploadFailureKind.offsetMismatch ||
        UploadFailureKind.uploadGone => StepRetry('resuming', wait),
        UploadFailureKind.forbidden => const StepHold('access'),
        UploadFailureKind.payloadTooLarge => StepSkip(
          'too_large',
          maxSize: maxSize,
        ),
        UploadFailureKind.transportSecurity => const StepHold(
          'transport_security',
        ),
        UploadFailureKind.cancelled => StepRetry('cancelled', Duration.zero),
        _ => const StepHold('unconfirmed'),
      };
  }
}
