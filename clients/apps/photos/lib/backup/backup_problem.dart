import 'package:stube_core/stube_core.dart';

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
}) {
  WaitFor backOff() =>
      WaitFor(backoff.delay(attempt, jitter: jitter), askedByServer: false);

  switch (problem.status) {
    case 507:
      return PauseForStorage(_scopeOf(problem.extensions['scope']));
    case 413:
      return SkipTooLarge(limit: uploadLimit);
    case 429 || 503:
      // The server's own wait is honoured whatever its length: only a missing, zero or
      // negative one (a header that did not parse) falls back to the backoff.
      final asked = problem.retryAfter;
      return asked == null || asked <= Duration.zero
          ? backOff()
          : WaitFor(asked, askedByServer: true);
    case 409 when problem.type == 'urn:stube:problem:conflict':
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
