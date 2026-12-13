import 'dart:async';
import 'dart:io';

import 'package:http/http.dart' as http;

import 'account_directory.dart';
import 'account_record.dart';
import 'canonical_origin.dart';
import 'file_lock.dart';
import 'oauth_client.dart';
import 'secret_store.dart';
import 'server.dart';
import 'sign_out.dart';
import 'token_manager.dart';

/// One signed-in account on one server, restored or just adopted.
class AccountSession {
  /// Creates a session.
  const AccountSession({
    required this.record,
    required this.server,
    required this.tokens,
  });

  /// What the app remembers about the account; holds no token.
  final AccountRecord record;

  /// The registry's server the account signed in to.
  final Server server;

  /// The account's refresh token, lock and in-memory access token.
  final TokenManager tokens;
}

/// The outcome of [AccountSessions.adopt].
sealed class AdoptResult {
  const AdoptResult();
}

/// The sign-in was stored and the account is signed in.
final class SessionAdopted extends AdoptResult {
  /// Creates the result for [session].
  const SessionAdopted(this.session);

  /// The new session.
  final AccountSession session;
}

/// The sign-in was refused or could not be stored; nothing was kept.
final class AdoptFailed extends AdoptResult {
  /// Creates the result with its [failure].
  const AdoptFailed(this.failure);

  /// Why nothing was stored.
  final AdoptFailure failure;
}

/// Why [AccountSessions.adopt] kept nothing.
enum AdoptFailure {
  /// The server has no validated OpenID configuration.
  serverNotReady,

  /// The server's issuer is not the origin the account signed in to.
  issuerMismatch,

  /// The server issued no refresh token, so the account could not stay signed
  /// in.
  noRefreshToken,

  /// The ID token's subject is empty.
  invalidAccount,

  /// Another sign-in of this account is in progress.
  accountLocked,

  /// The tokens could not be saved with the account record; they were rolled
  /// back and revoked.
  accountNotSaved,

  /// The session did not match its own account or server; a bug, not a
  /// condition the person can fix.
  inconsistent,
}

/// The signed-in accounts of one app: adopting a sign-in, restoring at start.
///
/// Secrets live in the [SecretStore] only; this class keeps everything else in
/// `base`, which the caller passes in and which must be app-private:
/// `accounts.json` (the [AccountRecord]s), `locks/` and `accounts/<key>/` (one
/// owner-only folder per account). A sign-in is stored as a secret plus a
/// record, and one without the other is never left behind: [restore] removes a
/// record without a secret and deletes a secret without a record.
class AccountSessions {
  /// Creates the sessions under [base].
  ///
  /// `adoptLockTimeout` is how long a sign-in waits for another holder of the
  /// account lock before it reports [AdoptFailure.accountLocked].
  AccountSessions({
    required Directory base,
    required this._secrets,
    required this._hooks,
    http.Client? httpClient,
    this._adoptLockTimeout = const Duration(seconds: 5),
    Duration storageLockTimeout = const Duration(seconds: 5),
  }) : _http = httpClient ?? http.Client(),
       _locks = Directory('${base.path}/locks'),
       _directories = AccountDirectories(base),
       _accounts = FileAccountStorage(
         File('${base.path}/accounts.json'),
         lockTimeout: storageLockTimeout,
       );

  final SecretStore _secrets;
  final SignOutHooks _hooks;
  final http.Client _http;
  final Duration _adoptLockTimeout;
  final Directory _locks;
  final AccountDirectories _directories;
  final FileAccountStorage _accounts;

  /// Stores a finished sign-in against [server].
  ///
  /// Refused, with nothing written, when [server] has no validated
  /// configuration or its issuer is not its origin, or when the token set
  /// cannot be adopted. The refresh token and the account record are stored
  /// together: when the record cannot be saved the secret is rolled back, the
  /// new refresh token is revoked, and the result is
  /// [AdoptFailure.accountNotSaved].
  Future<AdoptResult> adopt(Server server, SignInSucceeded result) async {
    final metadata = server.metadata;
    if (metadata == null) {
      return const AdoptFailed(AdoptFailure.serverNotReady);
    }
    final origin = canonicalOrigin(server.origin);
    if (canonicalOrigin(metadata.issuer) != origin) {
      return const AdoptFailed(AdoptFailure.issuerMismatch);
    }
    final account = result.account;
    final TokenManager tokens;
    try {
      tokens = _manager(origin, account.subject, metadata.tokenEndpoint);
      await tokens.adopt(
        result.tokens,
        account,
        server: origin,
        lockTimeout: _adoptLockTimeout,
      );
    } on AdoptRefused catch (refused) {
      return AdoptFailed(switch (refused.problem) {
        AdoptProblem.noRefreshToken => AdoptFailure.noRefreshToken,
        AdoptProblem.invalidAccount => AdoptFailure.invalidAccount,
        AdoptProblem.accountLocked => AdoptFailure.accountLocked,
        _ => AdoptFailure.inconsistent,
      });
    }
    final record = AccountRecord.fromSignedIn(origin, account);
    final session = AccountSession(
      record: record,
      server: server,
      tokens: tokens,
    );
    try {
      await _directories.create(origin, account.subject);
      await _accounts.upsert(record);
    } on Exception {
      await _end(session);
      return const AdoptFailed(AdoptFailure.accountNotSaved);
    }
    return SessionAdopted(session);
  }

  /// The accounts still signed in, for the app start.
  ///
  /// Call it once, before any account is in use: it clears locks a previous
  /// process left behind. A record without a refresh token is removed (the
  /// account is signed out), and a refresh token without a record is deleted
  /// when the store can list its keys. A record whose server is not in
  /// [servers] (or has no configuration) is kept for when the person adds the
  /// server again, but is not returned. Throws [AccountStorageBusy] when
  /// another process holds the account file.
  Future<List<AccountSession>> restore(List<Server> servers) async {
    await _clearLocks();
    final records = await _accounts.load();
    await _deleteOrphans({for (final r in records) r.accountKey});
    final sessions = <AccountSession>[];
    for (final record in records) {
      final secret = await _secrets.read(refreshTokenKey(record.accountKey));
      if (secret == null) {
        await _directories.delete(record.server, record.accountId);
        await _accounts.remove(record.accountKey);
        continue;
      }
      final server = _serverOf(record, servers);
      final metadata = server?.metadata;
      if (server == null || metadata == null) {
        continue;
      }
      sessions.add(
        AccountSession(
          record: record,
          server: server,
          tokens: _manager(
            canonicalOrigin(server.origin),
            record.accountId,
            metadata.tokenEndpoint,
          ),
        ),
      );
    }
    return sessions;
  }

  TokenManager _manager(Uri origin, String accountId, Uri tokenEndpoint) =>
      TokenManager.forAccount(
        server: origin,
        accountId: accountId,
        secrets: _secrets,
        tokenEndpoint: tokenEndpoint,
        clientId: appClientId,
        lockDirectory: _locks,
        httpClient: _http,
      );

  static Server? _serverOf(AccountRecord record, List<Server> servers) {
    final origin = canonicalOrigin(record.server);
    for (final server in servers) {
      if (canonicalOrigin(server.origin) == origin) {
        return server;
      }
    }
    return null;
  }

  /// Ends [session]: revokes best effort, deletes the secret, runs the hooks,
  /// and removes the record and the private folder.
  Future<SignOutResult> _end(AccountSession session) async {
    final origin = canonicalOrigin(session.server.origin);
    final result =
        await SignOut(
          tokens: session.tokens,
          revocationEndpoint: origin.replace(path: '/oauth/revoke'),
          hooks: _hooks,
          httpClient: _http,
        ).signOut(
          deleteCaches: _directories.directoryFor(
            origin,
            session.record.accountId,
          ),
        );
    try {
      await _accounts.remove(session.record.accountKey);
    } on Exception {
      // The secret is gone, so the next restore removes the record.
    }
    return result;
  }

  Future<void> _deleteOrphans(Set<String> knownKeys) async {
    final secrets = _secrets;
    if (secrets is! ListableSecretStore) {
      return;
    }
    for (final key in await secrets.keys()) {
      if (key.startsWith(refreshTokenKeyPrefix) &&
          !knownKeys.contains(key.substring(refreshTokenKeyPrefix.length))) {
        await secrets.delete(key);
      }
    }
  }

  Future<void> _clearLocks() async {
    await _accounts.clearLock();
    if (!await _locks.exists()) {
      return;
    }
    await for (final entry in _locks.list()) {
      if (entry is File && entry.path.endsWith('.lock')) {
        await FileLock.clear(entry);
      }
    }
  }
}
