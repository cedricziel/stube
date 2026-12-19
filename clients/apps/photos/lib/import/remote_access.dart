/// The server answered 403 `urn:stube:problem:forbidden`.
final class RemoteAccessDenied implements Exception {
  /// A refusal carries no detail: a code is all a caller needs.
  const RemoteAccessDenied();

  @override
  String toString() => 'RemoteAccessDenied';
}

/// A request failed in a way the caller cannot tell from "unknown": a network
/// error, a 5xx, an answer it could not read.
///
/// Adapters over the transport map their errors to this, so the import code
/// never sees (or logs) a URL, a token or a response body.
final class RemoteFailure implements Exception {
  /// A failure carries no detail: a code is all a caller needs.
  const RemoteFailure();

  @override
  String toString() => 'RemoteFailure';
}
