import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';

/// Which quota level a 507 says is exhausted.
enum StorageScope {
  /// The person's own quota.
  account,

  /// The household's quota.
  household,

  /// The whole server's storage.
  instance,

  /// The server did not say, or said something this app does not know.
  unknown,
}

/// What a backup does about a server answer (mobile-apps D17). Only the answers that are
/// about the pace or the size of the backup have an outcome here; the rest (401, 403, 404, the
/// upload offset conflicts, digest mismatches) are handled where they arise.
sealed class ProblemOutcome {
  const ProblemOutcome();
}

/// 507: pause the whole backup and say which storage is full. It is looked at again after
/// [recheckAfter], or when the person asks.
final class PauseForStorage extends ProblemOutcome {
  /// A pause for the full storage of [scope].
  const PauseForStorage(this.scope, {this.recheckAfter = storageRecheckAfter});

  /// The exhausted quota level.
  final StorageScope scope;

  /// When to look again without being asked.
  final Duration recheckAfter;
}

/// 413: leave this item out and carry on with the rest.
final class SkipTooLarge extends ProblemOutcome {
  /// A skip; [limit] is the server's size limit in bytes when the caller knows it.
  const SkipTooLarge({this.limit});

  /// The largest upload the server takes, if known.
  final int? limit;
}

/// Wait [wait], then send the same request again. Nothing counts against the item. A wait the
/// server asked for is never shortened; only the backoff is capped.
final class WaitFor extends ProblemOutcome {
  /// A wait of [wait]; [askedByServer] is true when it is the server's `Retry-After`.
  const WaitFor(this.wait, {required this.askedByServer});

  /// How long to wait.
  final Duration wait;

  /// Whether the server asked for exactly this (`Retry-After`) or it is the backoff.
  final bool askedByServer;
}

/// How long a paused backup waits before it asks the server again about a full store.
const storageRecheckAfter = Duration(hours: 6);

/// Exponential backoff with jitter: [base] doubled per attempt ([factor]), at most [cap].
/// Half of the delay is fixed and half is random, so a crowd of phones does not come back at
/// once and a delay is never shorter than half its ceiling.
final class BackupBackoff {
  /// A schedule; the defaults are the spec's (1 s, factor 2, 15 min).
  const BackupBackoff({
    this.base = const Duration(seconds: 1),
    this.factor = 2,
    this.cap = const Duration(minutes: 15),
  });

  /// The ceiling of the first delay.
  final Duration base;

  /// What the ceiling is multiplied by after each attempt.
  final int factor;

  /// The longest ceiling.
  final Duration cap;

  /// The delay before retry number [attempt] (0 is the first retry). [jitter] returns a number
  /// in `[0, 1]`: the share of the random half that is added.
  Duration delay(int attempt, {required double Function() jitter}) {
    var ceiling = base.inMicroseconds;
    for (var i = 0; i < attempt && ceiling < cap.inMicroseconds; i++) {
      ceiling *= factor;
    }
    if (ceiling > cap.inMicroseconds) {
      ceiling = cap.inMicroseconds;
    }
    final fixed = ceiling ~/ 2;
    final random = ((ceiling - fixed) * jitter().clamp(0.0, 1.0)).round();
    return Duration(microseconds: fixed + random);
  }
}

/// What to do about [problem], or `null` when it is not a pace or size matter.
///
/// [attempt] counts the retries of this request so far, [jitter] is the random source of the
/// [backoff] (inject a fixed one in tests), and [uploadLimit] is the server's size limit in
/// bytes when the caller read it (the `Upload-Limit` of the upload creation).
ProblemOutcome? classifyBackupProblem(
  StubeProblem problem, {
  required int attempt,
  required BackupBackoff backoff,
  required double Function() jitter,
  int? uploadLimit,
}) => _classify(
  status: problem.status,
  type: problem.type,
  retryAfter: problem.retryAfter,
  scope: _scopeOf(problem.extensions['scope']),
  uploadLimit: uploadLimit,
  attempt: attempt,
  backoff: backoff,
  jitter: jitter,
);

/// Whether an error answer comes from something in front of the server that could not reach
/// it, such as a reverse proxy while the server restarts: a `502`, a `504`, or a `503` that
/// names no problem of the server's and no time to come back.
bool isServerAway({
  required int status,
  required String problemType,
  required Duration? retryAfter,
}) =>
    status == 502 ||
    status == 504 ||
    (status == 503 && retryAfter == null && problemType == 'about:blank');

/// What to do about an upload that [failure] ended, or `null` when it is not a pace or size
/// matter (a forbidden, a digest mismatch, a signed-out account and the like are handled where
/// the uploader's caller sees them). The failure carries only what is needed: the server's
/// `Retry-After`, the exhausted scope of a 507 and the size limit of a 413.
ProblemOutcome? classifyUploadFailure(
  UploadFailure failure, {
  required int attempt,
  required BackupBackoff backoff,
  required double Function() jitter,
}) {
  switch (failure) {
    case UploadServerFailure():
      return _classify(
        status: failure.status,
        type: failure.problemType,
        retryAfter: failure.retryAfter,
        scope: _scopeOf(failure.scope),
        attempt: attempt,
        backoff: backoff,
        jitter: jitter,
      );
    case UploadFailed(kind: UploadFailureKind.payloadTooLarge):
      return SkipTooLarge(limit: failure.maxSize);
    case UploadFailed(
      kind: UploadFailureKind.busy ||
          UploadFailureKind.network ||
          UploadFailureKind.timedOut,
    ):
      return WaitFor(
        backoff.delay(attempt, jitter: jitter),
        askedByServer: false,
      );
    case _:
      return null;
  }
}

ProblemOutcome? _classify({
  required int status,
  required String type,
  required Duration? retryAfter,
  required StorageScope scope,
  required int attempt,
  required BackupBackoff backoff,
  required double Function() jitter,
  int? uploadLimit,
}) {
  WaitFor backOff() =>
      WaitFor(backoff.delay(attempt, jitter: jitter), askedByServer: false);

  switch (status) {
    case 507:
      return PauseForStorage(scope);
    case 413:
      return SkipTooLarge(limit: uploadLimit);
    case 429 || 503:
      // The server's own wait is honoured whatever its length: only a missing, zero or
      // negative one (a header that did not parse) falls back to the backoff.
      return retryAfter == null || retryAfter <= Duration.zero
          ? backOff()
          : WaitFor(retryAfter, askedByServer: true);
    case 409 when type == 'urn:stube:problem:conflict':
      return backOff();
    case >= 500:
      return backOff();
    default:
      return null;
  }
}

StorageScope _scopeOf(Object? value) {
  for (final scope in StorageScope.values) {
    if (scope != StorageScope.unknown && scope.name == value) {
      return scope;
    }
  }
  return StorageScope.unknown;
}
