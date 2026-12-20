/// The server answered 403 `urn:stube:problem:forbidden`.
final class RemoteAccessDenied implements Exception {
  /// A refusal carries no detail: a code is all a caller needs.
  const RemoteAccessDenied();

  @override
  String toString() => 'RemoteAccessDenied';
}

/// Why a request gave no answer the caller can use. Every one is "unknown",
/// never "absent": the kind only says what a later try may expect.
enum RemoteFailureKind {
  /// A network error, a timeout, a 4xx/5xx the caller has no word for, or an
  /// answer that is not what the contract promises.
  unavailable,

  /// 429: [RemoteFailure.retryAfter] may say when to ask again.
  rateLimited,

  /// 401: the token was refused; a refreshed token may work on the next try.
  unauthenticated,

  /// The caller's cancellation was seen; nothing more was asked.
  cancelled,

  /// The session, household or token the request was made for is no longer
  /// current; the answer (if any) was discarded.
  stale,

  /// The caller's own input was not well formed; nothing was sent.
  invalidInput,
}

/// A request failed in a way the caller cannot tell from "unknown": a network
/// error, a 5xx, an answer it could not read.
///
/// Adapters over the transport map their errors to this, so the import code
/// never sees (or logs) a URL, a token or a response body.
final class RemoteFailure implements Exception {
  /// A failure carries a fixed [kind] and at most a wait, never a detail.
  const RemoteFailure({
    this.kind = RemoteFailureKind.unavailable,
    this.retryAfter,
  });

  /// What a later try may expect.
  final RemoteFailureKind kind;

  /// How long the server asked to wait (`Retry-After`), when it did.
  final Duration? retryAfter;

  @override
  String toString() => 'RemoteFailure(${kind.name})';
}
