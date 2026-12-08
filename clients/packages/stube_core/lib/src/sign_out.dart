import 'dart:io';

import 'package:http/http.dart' as http;

import 'oauth_client.dart';
import 'secret_store.dart';

/// The app pieces a sign-out clears, registered by the app.
///
/// The webview cookie store and the scheduled backup work live in the apps, not
/// in this package, so they are handed in as hooks.
abstract interface class SignOutHooks {
  /// Clears the webview's cookie store (design D9).
  Future<void> clearWebviewCookies();

  /// Cancels scheduled background work (design D3, sign-out).
  Future<void> cancelScheduledWork();
}

/// What a sign-out did.
class SignOutResult {
  /// Creates the result of a sign-out.
  const SignOutResult({required this.revoked, required this.cachesDeleted});

  /// Whether the server confirmed the revocation; signing out works offline
  /// either way.
  final bool revoked;

  /// Whether the caller-confirmed cache directory was deleted.
  final bool cachesDeleted;
}

/// Signs one account out: revoke best effort, forget the secret, clear the
/// app's traces, and delete the caches only when the person confirmed it.
///
/// The backup ledger is never touched: signing in again must not re-upload the
/// household's photos (design D3).
class SignOut {
  /// Creates the sign-out for one account.
  factory SignOut({
    required SecretStore secrets,
    required String accountKey,
    required Uri revocationEndpoint,
    required SignOutHooks hooks,
    String clientId = appClientId,
    http.Client? httpClient,
    Duration timeout = const Duration(seconds: 10),
  }) => SignOut._(
    secrets,
    accountKey,
    revocationEndpoint,
    hooks,
    clientId,
    httpClient ?? http.Client(),
    timeout,
  );

  SignOut._(
    this.secrets,
    this.accountKey,
    this.revocationEndpoint,
    this.hooks,
    this.clientId,
    this._http,
    this._timeout,
  );

  /// Where the refresh token lives.
  final SecretStore secrets;

  /// The account's key, as [refreshTokenKey] takes it.
  final String accountKey;

  /// The server's `POST /oauth/revoke`.
  final Uri revocationEndpoint;

  /// What the app has to clear besides the secret.
  final SignOutHooks hooks;

  /// The public client the apps sign in as.
  final String clientId;

  final http.Client _http;
  final Duration _timeout;

  /// Revokes, deletes the secret, runs [hooks], and deletes [deleteCaches]
  /// when the caller passes it (only after the person confirmed).
  Future<SignOutResult> signOut({Directory? deleteCaches}) async {
    final key = refreshTokenKey(accountKey);
    final refresh = await secrets.read(key);
    var revoked = false;
    if (refresh != null) {
      try {
        final response = await _http
            .post(
              revocationEndpoint,
              headers: const {
                'accept': 'application/json',
                'content-type': 'application/x-www-form-urlencoded',
              },
              body: {
                'token': refresh,
                'token_type_hint': 'refresh_token',
                'client_id': clientId,
              },
            )
            .timeout(_timeout);
        revoked = response.statusCode == 200;
      } on Exception {
        // Offline or refused: signing out still deletes the secret.
        revoked = false;
      }
    }
    await secrets.delete(key);
    for (final hook in [hooks.clearWebviewCookies, hooks.cancelScheduledWork]) {
      try {
        await hook();
      } on Exception {
        // One failing hook must not leave the others unrun.
      }
    }
    var cachesDeleted = false;
    if (deleteCaches != null && await deleteCaches.exists()) {
      await deleteCaches.delete(recursive: true);
      cachesDeleted = true;
    }
    return SignOutResult(revoked: revoked, cachesDeleted: cachesDeleted);
  }
}
