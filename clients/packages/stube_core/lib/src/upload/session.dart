import '../token_manager.dart';

/// What the app knows about the account's session when the server refuses a token.
enum UploadSession {
  /// A refresh token is stored: the session is alive, so the refusal can be retried.
  alive,

  /// The account has to sign in again.
  signedOut,

  /// The session cannot be told apart right now (locked, unreadable, or mid sign-in).
  indeterminate,
}

/// The session a [TokenPresence] describes.
///
/// [revoked] is a revocation the app already knows of (`onSignedOut`). It wins over the
/// presence: a dead token whose deletion failed stays stored, and is still signed out.
/// The app must reset it when a sign-in for the account stores a new token; otherwise a
/// re-signed-in account keeps mapping to [UploadSession.signedOut].
UploadSession uploadSessionFrom(
  TokenPresence presence, {
  required bool revoked,
}) {
  if (revoked) return UploadSession.signedOut;
  return switch (presence) {
    TokenPresence.stored => UploadSession.alive,
    TokenPresence.absent => UploadSession.signedOut,
    TokenPresence.pendingAdopt ||
    TokenPresence.locked ||
    TokenPresence.lockUnavailable ||
    TokenPresence.keystoreUnavailable => UploadSession.indeterminate,
  };
}
