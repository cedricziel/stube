import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;

import 'account_directory.dart';
import 'account_record.dart';
import 'atomic_file.dart';
import 'canonical_origin.dart';
import 'oauth_client.dart';
import 'openid_metadata.dart';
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

  /// The keystore, the account lock or the account files could not be used
  /// before anything was stored. Nothing changed.
  storageUnavailable,

  /// The tokens could not be saved with the account record; the prior state
  /// was put back.
  accountNotSaved,

  /// Something failed and the prior state could not be put back, or the
  /// session did not match its own account or server. Nothing was cleaned up;
  /// the account reads as having a pending sign-in until a later sign-in
  /// succeeds.
  inconsistent,
}

/// The signed-in accounts of one app: adopting a sign-in.
///
/// Secrets live in the [SecretStore] only; this class keeps everything else in
/// `base`, which the caller passes in and which must be app-private and
/// excluded from device backups: `accounts.json` (the [AccountRecord]s),
/// `locks/` and `accounts/<key>/` (one owner-only folder per account).
///
/// Lock order, everywhere: the account lock first, then the accounts-file
/// lock.
class AccountSessions {
  /// Creates the sessions under [base].
  ///
  /// `adoptLockTimeout` is how long a sign-in waits for another holder of the
  /// account lock before it reports [AdoptFailure.accountLocked]. [hooks] are
  /// what an explicit sign-out clears; a failed sign-in never runs them.
  AccountSessions({
    required Directory base,
    required this._secrets,
    required this.hooks,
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

  /// What an explicit sign-out clears besides the account's own data.
  final SignOutHooks hooks;

  final http.Client _http;
  final Duration _adoptLockTimeout;
  final Directory _locks;
  final AccountDirectories _directories;
  final FileAccountStorage _accounts;
  final _retiring = <Future<void>>[];

  /// Completes when the best-effort revocations of replaced refresh tokens
  /// that are in flight have finished.
  Future<void> settled() => Future.wait(List.of(_retiring));

  /// The file in an account's folder that says a sign-in was started and not
  /// finished, for as long as it is not known to have committed or rolled back.
  static const pendingMarker = 'adopt.pending';

  /// Stores a finished sign-in against [server].
  ///
  /// Refused, with nothing written, when [server] has no validated
  /// configuration or its issuer is not its origin, or when the token set
  /// cannot be adopted. Otherwise the whole sign-in is one critical section
  /// under the account lock: a journal marker, the new refresh token, the
  /// account's folder and its record (which takes the accounts-file lock), and
  /// the lock is held throughout. When any of it fails the prior refresh token
  /// is written back and the prior record, folder and session are left alone;
  /// no hook runs and nothing is signed out. When even that fails the result is
  /// [AdoptFailure.inconsistent] and the journal marker stays.
  ///
  /// After the new state is durable, the previous refresh token is revoked at
  /// the server's advertised `revocation_endpoint`, but only when that endpoint
  /// is on the server's own origin and the previous session id is known and
  /// differs from the new one (revoking a token also ends its session, which
  /// a re-sign-in in the same browser session shares). A failed revocation
  /// changes nothing locally.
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
    final record = AccountRecord.fromSignedIn(origin, account);
    final directory = _directories.directoryFor(origin, account.subject);
    var createdDirectory = false;
    var earlierMarker = false;
    AccountRecord? previous;
    final TokenManager tokens;
    final String? priorToken;
    try {
      tokens = _manager(origin, account.subject, metadata.tokenEndpoint);
      priorToken = await tokens.adoptWith(
        result.tokens,
        account,
        server: origin,
        lockTimeout: _adoptLockTimeout,
        steps: AdoptSteps(
          begin: () async {
            createdDirectory = !await directory.exists();
            await _directories.create(origin, account.subject);
            earlierMarker = await File('${directory.path}/$pendingMarker')
                .exists();
            await writeFileAtomically(
              File('${directory.path}/$pendingMarker'),
              jsonEncode({
                'account_key': record.accountKey,
                'started_at': DateTime.now().toUtc().toIso8601String(),
              }),
            );
          },
          commit: () async => previous = await _accounts.upsert(record),
          end: (committed) async {
            if (committed || !earlierMarker) {
              // A marker an earlier sign-in left says the stored token and
              // record may disagree; rolling back to that state does not
              // settle it, only a commit does.
              await File('${directory.path}/$pendingMarker').delete();
            }
            if (!committed && createdDirectory) {
              await directory.delete();
            }
          },
        ),
      );
    } on AdoptRefused catch (refused) {
      return AdoptFailed(switch (refused.problem) {
        AdoptProblem.noRefreshToken => AdoptFailure.noRefreshToken,
        AdoptProblem.invalidAccount => AdoptFailure.invalidAccount,
        AdoptProblem.accountLocked => AdoptFailure.accountLocked,
        AdoptProblem.lockUnavailable ||
        AdoptProblem.secretStoreUnavailable => AdoptFailure.storageUnavailable,
        _ => AdoptFailure.inconsistent,
      });
    } on Object {
      return const AdoptFailed(AdoptFailure.accountNotSaved);
    }
    final session = AccountSession(
      record: record,
      server: server,
      tokens: tokens,
    );
    final retiring = _retire(priorToken, previous, record, metadata, origin);
    _retiring.add(retiring);
    unawaited(retiring.whenComplete(() => _retiring.remove(retiring)));
    return SessionAdopted(session);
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

  /// Revokes the refresh token a sign-in replaced, best effort.
  Future<void> _retire(
    String? prior,
    AccountRecord? previous,
    AccountRecord current,
    OpenIdMetadata metadata,
    Uri origin,
  ) async {
    final endpoint = metadata.revocationEndpoint;
    final oldSession = previous?.sessionId;
    final newSession = current.sessionId;
    if (prior == null ||
        endpoint == null ||
        canonicalOrigin(endpoint) != origin ||
        oldSession == null ||
        newSession == null ||
        oldSession == newSession) {
      return;
    }
    try {
      await _http
          .post(
            endpoint,
            headers: const {
              'accept': 'application/json',
              'content-type': 'application/x-www-form-urlencoded',
            },
            body: {
              'token': prior,
              'token_type_hint': 'refresh_token',
              'client_id': appClientId,
            },
          )
          .timeout(const Duration(seconds: 10));
    } on Exception {
      // The old token expires on the server; nothing changes locally.
    }
  }
}
