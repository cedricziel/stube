import 'dart:io';

import 'package:http/http.dart' as http;

import 'oauth_client.dart';
import 'token_manager.dart';

/// The app pieces a sign-out clears, registered by the app.
///
/// The webview cookie store and the scheduled backup work live in the apps, not
/// in this package, so they are handed in as hooks.
///
/// These hooks take no account, so they act on the app as a whole. Signing one
/// account out of an app with several uses [AccountSignOutHooks] instead.
abstract interface class SignOutHooks {
  /// Clears the webview's cookie store (design D9).
  Future<void> clearWebviewCookies();

  /// Cancels scheduled background work (design D3, sign-out).
  Future<void> cancelScheduledWork();
}

/// What a sign-out did.
class SignOutResult {
  /// Creates the result of a sign-out.
  const SignOutResult({
    required this.revoked,
    required this.cachesDeleted,
    this.blocked,
  });

  /// Whether the server confirmed the revocation; signing out works offline
  /// either way.
  final bool revoked;

  /// Whether the caller-confirmed cache directory was deleted.
  final bool cachesDeleted;

  /// Why nothing was done, when the account lock could not be taken: the
  /// secret, the caches and the app's hooks are all untouched, and the person
  /// can try again. Null when the sign-out ran.
  final SignOutBlock? blocked;
}

/// Signs one account out: revoke best effort, forget the secret and the access
/// token, clear the app's traces with global [SignOutHooks], and delete
/// [deleteCaches] only when the caller passes it, after the person confirmed.
///
/// [AccountSessions.signOut] is how an app signs an account out: it runs
/// account-scoped hooks and deletes the account's session caches under the
/// account lock, and uses this class only to revoke.
///
/// The backup ledger is never touched: signing in again must not re-upload the
/// household's photos (design D3).
class SignOut {
  /// Creates the sign-out of [tokens]' account.
  factory SignOut({
    required TokenManager tokens,
    Uri? revocationEndpoint,
    required SignOutHooks hooks,
    String clientId = appClientId,
    http.Client? httpClient,
    Duration timeout = const Duration(seconds: 10),
  }) => SignOut._(
    tokens,
    revocationEndpoint,
    hooks,
    clientId,
    httpClient ?? http.Client(),
    timeout,
  );

  SignOut._(
    this.tokens,
    this.revocationEndpoint,
    this.hooks,
    this.clientId,
    this._http,
    this._timeout,
  );

  /// The account's session: its secret, its lock and its in-memory token.
  final TokenManager tokens;

  /// The server's `POST /oauth/revoke`; null when there is none to trust, and
  /// then nothing is revoked.
  final Uri? revocationEndpoint;

  /// What the app has to clear besides the token.
  final SignOutHooks hooks;

  /// The public client the apps sign in as.
  final String clientId;

  final http.Client _http;
  final Duration _timeout;

  /// Revokes, forgets the token, runs [hooks], and deletes [deleteCaches] when
  /// the caller passes it (only after the person confirmed).
  ///
  /// When the account lock cannot be taken nothing is done and the result's
  /// [SignOutResult.blocked] says why.
  ///
  /// [whileLocked] and [lockTimeout] go to [TokenManager.signOut]: the former
  /// runs inside the account lock after the secret is gone.
  Future<SignOutResult> signOut({
    Directory? deleteCaches,
    Future<void> Function()? whileLocked,
    Duration? lockTimeout,
  }) async {
    final bool revoked;
    try {
      revoked = await tokens.signOut(
        revoke: revocationEndpoint == null ? null : _revoke,
        whileLocked: whileLocked,
        lockTimeout: lockTimeout,
      );
    } on SignOutBlocked catch (blocked) {
      return SignOutResult(
        revoked: false,
        cachesDeleted: false,
        blocked: blocked.reason,
      );
    }
    for (final hook in [hooks.clearWebviewCookies, hooks.cancelScheduledWork]) {
      try {
        await hook();
      } on Exception {
        // One failing hook must not leave the others unrun.
      }
    }
    var cachesDeleted = false;
    if (deleteCaches != null) {
      // A caller that passes the wrong directory must not make sign-out throw
      // after the token is already gone.
      try {
        if (await deleteCaches.exists()) {
          await deleteCaches.delete(recursive: true);
          cachesDeleted = true;
        }
      } on FileSystemException {
        cachesDeleted = false;
      }
    }
    return SignOutResult(revoked: revoked, cachesDeleted: cachesDeleted);
  }

  /// Ends the session on the server; false when it could not be reached.
  Future<bool> _revoke(String refreshToken) async {
    try {
      final response = await _http
          .post(
            revocationEndpoint!,
            headers: const {
              'accept': 'application/json',
              'content-type': 'application/x-www-form-urlencoded',
            },
            body: {
              'token': refreshToken,
              'token_type_hint': 'refresh_token',
              'client_id': clientId,
            },
          )
          .timeout(_timeout);
      return response.statusCode == 200;
    } on Exception {
      return false;
    }
  }

  /// Releases the HTTP client.
  void close() => _http.close();
}
