import 'package:stube_api/stube_api.dart';

import 'wire.dart';

/// How an upload ended: [UploadCompleted], [UploadAlreadyPresent] or an [UploadFailure].
///
/// The uploader returns every expected outcome instead of throwing. A failure carries a
/// kind and numbers, never the text of an exception, a header value or a byte of the
/// content, so it is safe to log, show and send to telemetry.
sealed class UploadResult {
  const UploadResult();
}

/// The server stored the content; [completion] is its answer.
final class UploadCompleted extends UploadResult {
  /// A completed upload with the server's [completion].
  const UploadCompleted(this.completion);

  /// What the server reported for the finished upload.
  final BlobUploadCompletion completion;

  @override
  String toString() => 'UploadCompleted(size: ${completion.size})';
}

/// The server already holds the content, so no bytes were sent.
final class UploadAlreadyPresent extends UploadResult {
  /// Content that the server holds until [claimExpiresAt].
  const UploadAlreadyPresent(this.claimExpiresAt);

  /// When the account's claim on the content lapses.
  final DateTime claimExpiresAt;

  @override
  String toString() => 'UploadAlreadyPresent()';
}

/// Why an upload failed.
enum UploadFailureKind {
  /// The connection failed or was cut.
  network,

  /// The server's offset was not the one the client sent; resume through `HEAD`.
  offsetMismatch,

  /// The server no longer has the upload.
  uploadGone,

  /// The server stored content whose BLAKE3 is not the one the caller gave.
  digestMismatch,

  /// The server answered outside the protocol.
  contractViolation,

  /// The server's limit is below the content's size.
  payloadTooLarge,

  /// The account is signed out.
  signInRequired,

  /// The session could not be determined right now.
  sessionUnavailable,

  /// The server refused the token but the session is alive; try again.
  authRetry,

  /// The source no longer matches the declared size.
  sourceChanged,

  /// The source could not be read.
  sourceUnreadable,

  /// The server answered with an error status; see [UploadServerFailure].
  server,

  /// A request ran past its deadline.
  timedOut,

  /// The caller cancelled the upload.
  cancelled,

  /// The hash is not 64 lowercase hex digits or the size is out of range; nothing was sent.
  invalidInput,
}

/// A failed upload. Its [kind] says what to do next.
sealed class UploadFailure extends UploadResult {
  const UploadFailure();

  /// What went wrong.
  UploadFailureKind get kind;

  /// Whether calling again later, with the saved state, can succeed.
  bool get retryable;
}

/// An [UploadFailure] that is fully described by its [kind].
final class UploadFailed extends UploadFailure {
  /// A failure of [kind]; [UploadFailureKind.server] needs a status and a type, so it is
  /// reported as a [UploadFailureKind.contractViolation] here (use [UploadServerFailure]).
  const UploadFailed(UploadFailureKind kind)
    : kind = kind == UploadFailureKind.server
          ? UploadFailureKind.contractViolation
          : kind;

  @override
  final UploadFailureKind kind;

  @override
  bool get retryable => switch (kind) {
    UploadFailureKind.network ||
    UploadFailureKind.offsetMismatch ||
    UploadFailureKind.uploadGone ||
    UploadFailureKind.sessionUnavailable ||
    UploadFailureKind.authRetry ||
    UploadFailureKind.timedOut => true,
    _ => false,
  };

  @override
  String toString() => 'UploadFailure(${kind.name})';
}

/// The server answered with an error status.
final class UploadServerFailure extends UploadFailure {
  /// A failure with [status]; [problemType] is kept only when it is a plain URI.
  UploadServerFailure({required this.status, required String problemType})
    : problemType = safeProblemType(problemType);

  /// The HTTP status.
  final int status;

  /// The RFC 9457 `type` of the problem document, or `about:blank`.
  final String problemType;

  @override
  UploadFailureKind get kind => UploadFailureKind.server;

  @override
  bool get retryable => status >= 500 || status == 408 || status == 429;

  @override
  String toString() =>
      'UploadFailure(server, status: $status, problem: $problemType)';
}
