import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart' show Digest, sha256;
import 'package:http/http.dart' as http;

import 'account_record.dart';
import 'canonical_origin.dart';
import 'jwt_claims.dart';
import 'lock_file.dart';
import 'oauth_client.dart';
import 'secret_store.dart';

/// Refreshes one account's access token under an OS file lock.
///
/// Identity accepts a spent refresh token again only for a minute after an answer
/// that was lost, and never once the new token was used, and the apps run UI and
/// background work in separate isolates that may be alive at once, so
/// every refresh re-reads the stored token while holding
/// `<lockDirectory>/<account>.lock` and stores the rotated token before the
/// new access token is used. Access tokens live in memory only.
class TokenManager {
  /// Creates a manager for one account on one server.
  factory TokenManager({
    required SecretStore secrets,
    required String accountKey,
    required Uri tokenEndpoint,
    required String clientId,
    required Directory lockDirectory,
    http.Client? httpClient,
    DateTime Function()? clock,
    void Function()? onSignedOut,
    Duration leeway = const Duration(seconds: 60),
    Duration lockTimeout = const Duration(seconds: 40),
    Duration requestTimeout = _defaultRequestTimeout,
  }) => TokenManager._(
    secrets,
    accountKey,
    tokenEndpoint,
    clientId,
    lockDirectory,
    httpClient ?? http.Client(),
    clock ?? DateTime.now,
    onSignedOut,
    leeway,
    lockTimeout,
    requestTimeout: requestTimeout,
  );

  /// Creates a manager bound to [accountId] on [server].
  ///
  /// The account key comes from `accountKeyFor(canonicalOrigin(server),
  /// accountId)`, so the secret and the lock this manager uses belong to that
  /// one account on that one server, however the origin was spelled. Only a
  /// bound manager can [adopt] tokens.
  factory TokenManager.forAccount({
    required Uri server,
    required String accountId,
    required SecretStore secrets,
    required Uri tokenEndpoint,
    required String clientId,
    required Directory lockDirectory,
    http.Client? httpClient,
    DateTime Function()? clock,
    void Function()? onSignedOut,
    Duration leeway = const Duration(seconds: 60),
    Duration lockTimeout = const Duration(seconds: 40),
  }) {
    if (accountId.trim().isEmpty) {
      throw const AdoptRefused(AdoptProblem.invalidAccount);
    }
    final origin = canonicalOrigin(server);
    if (origin.host.isEmpty) {
      throw ArgumentError.value(server, 'server', 'has no host');
    }
    return TokenManager._(
      secrets,
      accountKeyFor(origin, accountId),
      tokenEndpoint,
      clientId,
      lockDirectory,
      httpClient ?? http.Client(),
      clock ?? DateTime.now,
      onSignedOut,
      leeway,
      lockTimeout,
      boundServer: origin,
      boundAccountId: accountId,
    );
  }

  TokenManager._(
    this._secrets,
    this._accountKey,
    this._tokenEndpoint,
    this._clientId,
    this._lockDirectory,
    this._http,
    this._clock,
    this._onSignedOut,
    this._leeway,
    this._lockTimeout, {
    this._requestTimeout = _defaultRequestTimeout,
    this._boundServer,
    this._boundAccountId,
  });

  static const _defaultRequestTimeout = Duration(seconds: 30);

  static const _exchangeGrant =
      'urn:ietf:params:oauth:grant-type:token-exchange';
  static const _refreshTokenType =
      'urn:ietf:params:oauth:token-type:refresh_token';

  final SecretStore _secrets;
  final String _accountKey;
  final Uri _tokenEndpoint;
  final String _clientId;
  final Directory _lockDirectory;
  final http.Client _http;
  final DateTime Function() _clock;
  final void Function()? _onSignedOut;
  final Duration _leeway;
  final Duration _lockTimeout;

  /// How long a token request may take before it is cancelled and treated as lost.
  final Duration _requestTimeout;
  final Uri? _boundServer;
  final String? _boundAccountId;

  String? _accessToken;
  Set<String> _scopes = const {};
  Digest? _rotation;

  /// A local prerequisite only. The server still authorizes each operation.
  bool hasScope(String scope) =>
      _accessToken != null && _scopes.contains(scope);

  void _grant(Iterable<String> scopes, String refresh) {
    _scopes = Set.unmodifiable(scopes);
    _rotation = sha256.convert(utf8.encode(refresh));
  }

  DateTime? _expiresAt;
  String? _household;
  bool _serverConfirmedRevocation = false;
  bool _serverUnreachable = false;
  RefreshFailure? _lastFailure;

  /// The household the current access token is bound to, from its `hh` claim.
  String? get household => _household;

  /// The access token this isolate holds; never persisted.
  String? get accessToken => _accessToken;

  /// Whether this manager has observed the server reject its refresh token
  /// with `invalid_grant`; temporary refresh failures never set this.
  bool get serverConfirmedRevocation => _serverConfirmedRevocation;

  /// Whether the last token request of a [refresh] got no answer from the server at all, as
  /// opposed to a refusal or an error answer. A refresh that only starts leaves it as it is.
  bool get serverUnreachable => _serverUnreachable;

  /// Why the last [refresh] that made a token request gave no token; null after one that did. A
  /// refresh that cannot start (the lock is busy) says [RefreshFailure.busy], and the last answer
  /// stays until the next request finishes.
  RefreshFailure? get lastRefreshFailure => _lastFailure;

  /// When [accessToken] expires, when one is held.
  DateTime? get accessTokenExpiresAt => _expiresAt;

  /// A usable access token, refreshed first when it is missing or within
  /// [leeway] of expiring; null when the account has to sign in again.
  Future<String?> accessTokenFor() async {
    final token = _accessToken;
    final expiresAt = _expiresAt;
    if (token != null &&
        expiresAt != null &&
        _clock().add(_leeway).isBefore(expiresAt)) {
      return token;
    }
    return refresh();
  }

  /// Takes over the tokens of a sign-in that just finished against [server].
  ///
  /// Shorthand for [adoptWith] with nothing else to commit.
  Future<void> adopt(
    TokenSet tokens,
    SignedInAccount account, {
    required Uri server,
    Duration? lockTimeout,
  }) async {
    await adoptWith(
      tokens,
      account,
      server: server,
      steps: const AdoptSteps(),
      lockTimeout: lockTimeout,
    );
  }

  /// Takes over the tokens of a sign-in that just finished against [server],
  /// together with whatever [steps] stores beside them, as one critical
  /// section under the account lock [refresh] uses.
  ///
  /// The manager must be bound with [TokenManager.forAccount], and [server]
  /// and [account]'s verified subject must be the server and account it is
  /// bound to; otherwise nothing is taken over, so one account's session can
  /// never be stored under another's key. Inside the lock it reads the account's
  /// prior refresh token, runs [AdoptSteps.begin], stores only the new refresh
  /// token in the [SecretStore], and runs [AdoptSteps.commit]; the lock is not
  /// released in between, so no refresh, restore or second sign-in sees the new
  /// token without its commit. If anything after the new token was written
  /// fails, the prior token is written back (or, when there was none, the new
  /// one is deleted, but only if it is still the stored one) and the failure is
  /// rethrown; the prior record, folder and session are never touched. The
  /// access token, expiry and household are kept in memory only after the
  /// commit, so a manager that fails to adopt keeps what it held. It does not
  /// refresh: the adopted access token is used until it nears its expiry.
  ///
  /// Returns the prior refresh token, if any, so the caller can retire it after
  /// the new one is durable. Throws [AdoptRefused], having changed nothing,
  /// when the manager is not bound, [server] or [account] is not the bound
  /// one, [tokens] carries no refresh token, the lock is held past
  /// `lockTimeout`, or the keystore cannot be read; [AdoptProblem.rollbackFailed]
  /// when the rollback itself failed, which leaves the state as it is. When
  /// [isCurrent] is supplied, it is checked through commit; an abandoned
  /// attempt restores the prior token and account state. [onCommitAccepted]
  /// runs after that final current check and durable account commit, before
  /// journal cleanup and lock release. Once called, adoption is irrevocable.
  ///
  /// Throws [ArgumentError], before taking the lock or writing anything, when
  /// [isCurrent] is supplied with a `steps.commit` but no `steps.rollback`: an
  /// attempt abandoned after that commit could not be undone.
  Future<String?> adoptWith(
    TokenSet tokens,
    SignedInAccount account, {
    required Uri server,
    required AdoptSteps steps,
    Duration? lockTimeout,
    bool Function()? isCurrent,
    FutureOr<void> Function()? onCommitAccepted,
  }) async {
    if (isCurrent != null && steps.commit != null && steps.rollback == null) {
      throw ArgumentError.value(
        steps,
        'steps',
        'a guarded adopt with a commit step needs a rollback step',
      );
    }
    bool current() => isCurrent?.call() ?? true;

    if (!current()) throw const AdoptRefused(AdoptProblem.abandoned);
    final boundServer = _boundServer;
    final boundAccountId = _boundAccountId;
    if (boundServer == null || boundAccountId == null) {
      throw const AdoptRefused(AdoptProblem.notBound);
    }
    if (account.subject.trim().isEmpty) {
      throw const AdoptRefused(AdoptProblem.invalidAccount);
    }
    if (canonicalOrigin(server) != boundServer) {
      throw const AdoptRefused(AdoptProblem.serverMismatch);
    }
    if (account.subject != boundAccountId) {
      throw const AdoptRefused(AdoptProblem.accountMismatch);
    }
    final refreshToken = tokens.refreshToken;
    if (refreshToken == null || refreshToken.isEmpty) {
      throw const AdoptRefused(AdoptProblem.noRefreshToken);
    }
    final LockFile lock;
    try {
      lock = await _lock(lockTimeout);
    } on _LockBusy {
      throw const AdoptRefused(AdoptProblem.accountLocked);
    } on LockFileIOError {
      throw const AdoptRefused(AdoptProblem.lockUnavailable);
    }
    try {
      var alreadyRolledBack = false;
      final String? prior;
      try {
        prior = await _secrets.read(_refreshKey);
      } on Object {
        throw const AdoptRefused(AdoptProblem.secretStoreUnavailable);
      }
      if (!current()) throw const AdoptRefused(AdoptProblem.abandoned);
      await steps.begin?.call();
      if (!current()) {
        await _end(steps, committed: false);
        throw const AdoptRefused(AdoptProblem.abandoned);
      }
      try {
        try {
          await _secrets.write(_refreshKey, refreshToken);
        } on Object {
          throw const AdoptRefused(AdoptProblem.secretStoreUnavailable);
        }
        if (!current()) {
          if (!await _rollBack(prior, refreshToken)) {
            throw const AdoptRefused(AdoptProblem.rollbackFailed);
          }
          await _end(steps, committed: false);
          alreadyRolledBack = true;
          throw const AdoptRefused(AdoptProblem.abandoned);
        }
        await steps.commit?.call();
        if (!current()) {
          try {
            await steps.rollback?.call();
          } on Object {
            throw const AdoptRefused(AdoptProblem.rollbackFailed);
          }
          if (!await _rollBack(prior, refreshToken)) {
            throw const AdoptRefused(AdoptProblem.rollbackFailed);
          }
          await _end(steps, committed: false);
          alreadyRolledBack = true;
          throw const AdoptRefused(AdoptProblem.abandoned);
        }
      } on Object catch (error) {
        if (alreadyRolledBack) rethrow;
        if (!await _rollBack(prior, refreshToken)) {
          // The journal stays: the state is not known to be consistent.
          throw const AdoptRefused(AdoptProblem.rollbackFailed);
        }
        if (error is AdoptRefused &&
            error.problem == AdoptProblem.rollbackFailed) {
          rethrow;
        }
        await _end(steps, committed: false);
        rethrow;
      }
      // From this point the account record and refresh token are committed.
      // Tell the owning flow before journal cleanup or lock release can await,
      // so dismissal cannot leave durable credentials without an active app
      // session.
      try {
        await onCommitAccepted?.call();
      } on Object {
        // The durable commit cannot be rolled back after acceptance. The
        // caller's notification is best-effort; adoption must still complete.
      }
      _grant(tokens.scopes, refreshToken);
      _accessToken = tokens.accessToken;
      _serverConfirmedRevocation = false;
      _expiresAt = tokens.expiresAt;
      _household =
          account.household ?? unverifiedClaim(tokens.accessToken, 'hh');
      await _end(steps, committed: true);
      return prior;
    } finally {
      await lock.release();
    }
  }

  /// Puts the stored refresh token back as it was before an adopt wrote
  /// [written]; false when that could not be done.
  Future<bool> _rollBack(String? prior, String written) async {
    try {
      if (prior != null) {
        await _secrets.write(_refreshKey, prior);
      } else if (await _secrets.read(_refreshKey) == written) {
        await _secrets.delete(_refreshKey);
      }
      return true;
    } on Object {
      return false;
    }
  }

  Future<void> _end(AdoptSteps steps, {required bool committed}) async {
    try {
      await steps.end?.call(committed);
    } on Object {
      // The journal stays, which restore reports as a pending adopt.
    }
  }

  /// Whether this account has a refresh token, checked under the account lock.
  ///
  /// The lock is what keeps a sign-in's token and record together: while one
  /// is in progress this waits, and afterwards sees either all of it or none.
  /// [pending] runs first, inside the lock; when it says a sign-in was left
  /// unfinished the keystore is not read at all and the result is
  /// [TokenPresence.pendingAdopt]. [whileLocked] runs next, still inside the
  /// lock, for the caller to read whatever must agree with the token. The token
  /// itself is never returned, kept or sent anywhere. Nothing is ever deleted
  /// or written, whatever the outcome.
  Future<TokenPresence> presence({
    Future<bool> Function()? pending,
    Future<void> Function()? whileLocked,
    Duration? lockTimeout,
  }) async {
    final LockFile lock;
    try {
      lock = await _lock(lockTimeout);
    } on _LockBusy {
      return TokenPresence.locked;
    } on LockFileIOError {
      return TokenPresence.lockUnavailable;
    }
    try {
      if (await pending?.call() ?? false) {
        return TokenPresence.pendingAdopt;
      }
      final String? stored;
      try {
        stored = await _secrets.read(_refreshKey);
      } on Object {
        return TokenPresence.keystoreUnavailable;
      }
      await whileLocked?.call();
      return stored == null ? TokenPresence.absent : TokenPresence.stored;
    } finally {
      await lock.release();
    }
  }

  /// Rotates the stored refresh token and returns the new access token.
  ///
  /// Returns null when the account is signed out or the request failed; a
  /// failed request keeps the stored token, so the next attempt uses it again.
  Future<String?> refresh() async {
    final LockFile lock;
    try {
      lock = await _lock();
    } on _LockBusy {
      _lastFailure = RefreshFailure.busy;
      return null;
    } on LockFileIOError {
      _lastFailure = RefreshFailure.busy;
      return null;
    }
    try {
      final stored = await _secrets.read(_refreshKey);
      if (stored == null) {
        _forget();
        _lastFailure = RefreshFailure.noToken;
        return null;
      }
      final http.Response response;
      try {
        response = await _post({
          'grant_type': 'refresh_token',
          'refresh_token': stored,
          'client_id': _clientId,
        });
      } on http.ClientException {
        _serverUnreachable = true;
        _lastFailure = RefreshFailure.unreachable;
        return null;
      } on TimeoutException {
        _serverUnreachable = true;
        _lastFailure = RefreshFailure.timedOut;
        return null;
      }
      _serverUnreachable = false;
      if (response.statusCode == 400 && _isInvalidGrant(response)) {
        // Reuse was detected or the family was revoked: the token is dead.
        await _revoked();
        _lastFailure = RefreshFailure.revoked;
        return null;
      }
      _lastFailure = RefreshFailure.refused;
      if (response.statusCode != 200) {
        return null;
      }
      final json = _json(response);
      final rotated = json?['refresh_token'];
      if (rotated is! String) {
        return null;
      }
      // Durable before anything else: the server has already spent the old
      // token, so losing the rotation would end the session.
      await _secrets.write(_refreshKey, rotated);
      final access = json?['access_token'];
      if (access is! String) {
        return null;
      }
      final expiresIn = json?['expires_in'];
      _lastFailure = null;
      // Omission can preserve a known grant only along this rotation.
      // Another isolate or a new sign-in may have replaced the stored token.
      final scope = json?['scope'];
      final scopes = switch (scope) {
        String value => value.split(' '),
        null
            when json?.containsKey('scope') == false &&
                _rotation == sha256.convert(utf8.encode(stored)) =>
          _scopes,
        _ => const <String>[],
      };
      _grant(scopes, rotated);
      _accessToken = access;
      _serverConfirmedRevocation = false;
      _expiresAt = _clock().add(
        Duration(seconds: expiresIn is int && expiresIn > 0 ? expiresIn : 0),
      );
      _household = unverifiedClaim(access, 'hh') ?? _household;
      return access;
    } finally {
      await lock.release();
    }
  }

  /// Posts [body] to the token endpoint, and cancels the request when it takes
  /// longer than [_requestTimeout]: left running, it could reach the server
  /// after the next attempt and spend the token that one stored.
  ///
  /// Throws a [TimeoutException] then, and an [http.ClientException] without an
  /// answer.
  Future<http.Response> _post(Map<String, String> body) {
    final cancel = Completer<void>();
    final request =
        http.AbortableRequest(
            'POST',
            _tokenEndpoint,
            abortTrigger: cancel.future,
          )
          ..headers['accept'] = 'application/json'
          ..bodyFields = body;
    return _http
        .send(request)
        .then(http.Response.fromStream)
        .timeout(
          _requestTimeout,
          onTimeout: () {
            cancel.complete();
            throw TimeoutException('no answer', _requestTimeout);
          },
        );
  }

  /// Exchanges the stored refresh token for one bound to [household].
  ///
  /// Runs under the same account lock as [refresh]. A household the account is
  /// not (or no longer) a member of leaves everything as it was: the server
  /// spends no token, so the current household and tokens stay.
  Future<HouseholdSwitch> switchHousehold(String household) async {
    final LockFile lock;
    try {
      lock = await _lock();
    } on _LockBusy {
      return HouseholdSwitch.failed;
    } on LockFileIOError {
      return HouseholdSwitch.failed;
    }
    try {
      final stored = await _secrets.read(_refreshKey);
      if (stored == null) {
        _forget();
        return HouseholdSwitch.failed;
      }
      final http.Response response;
      try {
        response = await _post({
          'grant_type': _exchangeGrant,
          'subject_token': stored,
          'subject_token_type': _refreshTokenType,
          'household': household,
          'client_id': _clientId,
        });
      } on http.ClientException {
        return HouseholdSwitch.failed;
      } on TimeoutException {
        return HouseholdSwitch.failed;
      }
      final json = _json(response);
      if (response.statusCode == 400 && json?['error'] == 'invalid_target') {
        return HouseholdSwitch.notAMember;
      }
      if (response.statusCode == 400 && json?['error'] == 'login_required') {
        return HouseholdSwitch.signInRequired;
      }
      if (response.statusCode == 400 && json?['error'] == 'invalid_grant') {
        // The family is revoked: the account signs in again.
        await _revoked();
        return HouseholdSwitch.failed;
      }
      if (response.statusCode != 200) {
        return HouseholdSwitch.failed;
      }
      final rotated = json?['refresh_token'];
      final access = json?['access_token'];
      if (rotated is String) {
        // The exchange spent the old token, so keep the rotation whatever else
        // the reply carries.
        await _secrets.write(_refreshKey, rotated);
      }
      if (access is! String) {
        // Without an access token the household cannot be claimed; the next
        // refresh reads it from the token it now holds.
        _forget();
        return HouseholdSwitch.failed;
      }
      final scope = json?['scope'];
      _grant(
        scope is String ? scope.split(' ') : const <String>[],
        rotated is String ? rotated : stored,
      );
      _accessToken = access;
      final expiresIn = json?['expires_in'];
      _expiresAt = _clock().add(
        Duration(seconds: expiresIn is int && expiresIn > 0 ? expiresIn : 0),
      );
      _household = unverifiedClaim(access, 'hh') ?? _household;
      return HouseholdSwitch.switched;
    } finally {
      await lock.release();
    }
  }

  /// Signs the account out: revokes with [revoke] (best effort) and deletes
  /// the stored refresh token under the account lock, then forgets the access
  /// token this isolate holds.
  ///
  /// Holding the lock keeps an in-flight [refresh] or sign-in from writing a
  /// token after the secret is gone, and keeps this from deleting a token a
  /// sign-in is in the middle of storing. Without the lock nothing is touched:
  /// it throws [SignOutBlocked] when another holder keeps the lock past
  /// [lockTimeout] or the lock cannot be taken, and the caller reports that
  /// the person can try again.
  ///
  /// Returns whether [revoke] reported success; signing out works offline
  /// either way. Throws [SignOutSecretFailure] when the secret cannot be read
  /// (nothing was revoked) or deleted (see [SignOutSecretFailure.revoked]).
  ///
  /// [whileLocked] runs after the secret is gone and before the lock is
  /// released, so a sign-in cannot start between the secret's deletion and the
  /// rest of the account's cleanup; an error it throws leaves the secret
  /// deleted and reaches the caller. [lockTimeout] replaces the manager's own
  /// wait for the lock.
  Future<bool> signOut({
    Future<bool> Function(String refreshToken)? revoke,
    Future<void> Function()? whileLocked,
    Duration? lockTimeout,
  }) async {
    final LockFile lock;
    try {
      lock = await _lock(lockTimeout);
    } on _LockBusy {
      throw const SignOutBlocked(SignOutBlock.accountLocked);
    } on LockFileIOError {
      throw const SignOutBlocked(SignOutBlock.lockUnavailable);
    }
    try {
      final String? stored;
      try {
        stored = await _secrets.read(_refreshKey);
      } on Object {
        throw const SignOutSecretFailure(revoked: false);
      }
      var revoked = false;
      if (stored != null && revoke != null) {
        try {
          revoked = await revoke(stored);
        } on Exception {
          revoked = false;
        }
      }
      try {
        await _secrets.delete(_refreshKey);
      } on Object {
        if (revoked) {
          // Dead at the server: keeping its access token only makes requests
          // fail. A token that was not revoked may still be live, so the
          // session stays as it was and the person can try again.
          _forget();
        }
        throw SignOutSecretFailure(revoked: revoked);
      }
      _forget();
      await whileLocked?.call();
      return revoked;
    } finally {
      await lock.release();
    }
  }

  String get _refreshKey => refreshTokenKey(_accountKey);

  /// The server ended the session (`invalid_grant`): the access token and
  /// expiry in memory are forgotten whatever the keystore does, the stored
  /// refresh token is deleted, and the app is told once.
  ///
  /// A keystore that cannot delete is not an error to the caller: the refresh
  /// or exchange still fails as a revoked session does, and the token stays
  /// stored. The next refresh, exchange or restore sends it again, gets
  /// `invalid_grant` again and retries the delete. Nothing about the token is
  /// kept in the failure or logged.
  Future<void> _revoked() async {
    _serverConfirmedRevocation = true;
    try {
      try {
        await _secrets.delete(_refreshKey);
      } finally {
        _forget();
      }
    } on Object {
      // Stays stored and dead; see above.
    }
    _notifySignedOut();
  }

  /// Tells the app the server ended the session. The secret is already gone;
  /// an app callback that throws must not turn the documented refresh result
  /// into an exception.
  void _notifySignedOut() {
    try {
      _onSignedOut?.call();
    } on Object {
      // The sign-out is done either way.
    }
  }

  void _forget() {
    _accessToken = null;
    _scopes = const {};
    _rotation = null;
    _expiresAt = null;
    _household = null;
  }

  /// The exclusive account lock, held until the refresh is done.
  ///
  /// A [LockFile]: an exclusive-create file, which also serialises isolates of
  /// one process (where the UI and background engines run). A lock is never
  /// taken from its holder on a timer: a holder that was suspended past a
  /// threshold may still resume and spend the token, so stealing the lock would
  /// rotate twice and revoke the family. Waiting is bounded instead, and a lock
  /// left by a dead process is removed by [recoverLock], only once its owner is
  /// proven gone.
  Future<LockFile> _lock([Duration? timeout]) async {
    try {
      return await LockFile.acquire(
        File('${_lockDirectory.path}/$_lockName.lock'),
        timeout: timeout ?? _lockTimeout,
      );
    } on LockFileTimeout {
      // Someone else holds it; the caller gets no token this time.
      throw const _LockBusy();
    }
  }

  /// Removes this account's lock file when its owner process is proven dead.
  ///
  /// Call it at app start, before any refresh. A lock that may still be held,
  /// by another process or by an isolate of this one, is left alone: see
  /// [LockFile.recover].
  Future<LockRecovery> recoverLock() =>
      LockFile.recover(File('${_lockDirectory.path}/$_lockName.lock'));

  String get _lockName =>
      base64Url.encode(utf8.encode(_accountKey)).replaceAll('=', '');

  static Map<String, dynamic>? _json(http.Response response) {
    try {
      final decoded = jsonDecode(utf8.decode(response.bodyBytes));
      return decoded is Map<String, dynamic> ? decoded : null;
    } on FormatException {
      return null;
    }
  }

  static bool _isInvalidGrant(http.Response response) =>
      _json(response)?['error'] == 'invalid_grant';
}

/// What an adopt stores beside the refresh token, inside the account lock.
class AdoptSteps {
  /// Creates steps; each is optional.
  const AdoptSteps({this.begin, this.commit, this.rollback, this.end});

  /// Runs before the new token is written, for example to write a journal. A
  /// failure aborts the adopt with nothing written to the keystore.
  final Future<void> Function()? begin;

  /// Runs after the new token is written, for example to save the record. A
  /// failure rolls the token back.
  final Future<void> Function()? commit;

  /// Restores state written by [commit] when the owning attempt is abandoned
  /// before the account lock is released.
  final Future<void> Function()? rollback;

  /// Runs last, with whether the commit succeeded, to remove the journal.
  /// Never runs after a failed rollback.
  final Future<void> Function(bool committed)? end;
}

/// Why a sign-out did nothing.
enum SignOutBlock {
  /// Another holder has the account lock.
  accountLocked,

  /// The account lock could not be taken because of an I/O failure.
  lockUnavailable,
}

/// The refresh token could not be read or deleted during a sign-out.
///
/// Nothing else was touched; the account's secret is still stored.
final class SignOutSecretFailure implements Exception {
  /// Creates the error.
  const SignOutSecretFailure({required this.revoked});

  /// Whether the server had already confirmed the token's revocation. If so
  /// the token is dead at the server but still stored here: the next refresh
  /// gets `invalid_grant`, which deletes it and ends the session. If not (the
  /// read failed, the revocation failed or was skipped) it may still be live.
  final bool revoked;

  @override
  String toString() => 'SignOutSecretFailure(revoked: $revoked)';
}

/// A sign-out that could not take the account lock and so changed nothing:
/// the secret, the record, the folder and the hooks are all as they were.
final class SignOutBlocked implements Exception {
  /// Creates the error.
  const SignOutBlocked(this.reason);

  /// Why the lock was not taken.
  final SignOutBlock reason;

  @override
  String toString() => 'SignOutBlocked(${reason.name})';
}

/// What [TokenManager.presence] found.
enum TokenPresence {
  /// A refresh token is stored.
  stored,

  /// No refresh token is stored: the account is signed out.
  absent,

  /// A sign-in was started and not known to have finished; the keystore was
  /// not read.
  pendingAdopt,

  /// Another holder has the account lock.
  locked,

  /// The account lock could not be taken because of an I/O failure.
  lockUnavailable,

  /// The keystore could not be read.
  keystoreUnavailable,
}

/// What a household switch did.
enum HouseholdSwitch {
  /// The tokens now belong to the requested household.
  switched,

  /// The account is not (or no longer) a member of that household; the current
  /// household stays active and no token was spent.
  notAMember,

  /// The household signed the account out and opens only after a new sign-in;
  /// the current household stays active and no token was spent.
  signInRequired,

  /// The switch could not be completed; the current household stays active.
  failed,
}

/// Why [TokenManager.adopt] took nothing over.
enum AdoptProblem {
  /// The keystore could not be read or written; nothing was changed.
  secretStoreUnavailable,

  /// The adopt failed after the new token was written and the prior state
  /// could not be put back; nothing was cleaned up.
  rollbackFailed,

  /// The account lock could not be taken because of an I/O failure.
  lockUnavailable,

  /// The account id (the verified `sub`) is empty or only whitespace, so no
  /// account can be told from another by it.
  invalidAccount,

  /// The manager is not bound to an account and server, so it cannot tell
  /// whose tokens these are; create it with [TokenManager.forAccount].
  notBound,

  /// The sign-in ran against another server than the one the manager is bound
  /// to.
  serverMismatch,

  /// The signed-in account is not the one the manager is bound to.
  accountMismatch,

  /// The token set has no refresh token, so the account could not stay signed
  /// in; the server did not grant `offline_access`.
  noRefreshToken,

  /// Another holder kept the account lock past the lock timeout.
  accountLocked,

  /// The owning sign-in attempt ended before adoption committed.
  abandoned,
}

/// [TokenManager.adopt] refused the token set and stored nothing.
final class AdoptRefused implements Exception {
  /// Creates the refusal for [problem].
  const AdoptRefused(this.problem);

  /// Why nothing was adopted.
  final AdoptProblem problem;

  @override
  String toString() => 'AdoptRefused(${problem.name})';
}

/// Another holder did not release the account lock in time.
final class _LockBusy implements Exception {
  const _LockBusy();
}

/// Why a [TokenManager.refresh] gave no token.
enum RefreshFailure {
  /// The request got no answer (no network, a refused connection): asking again is cheap.
  unreachable,

  /// The request timed out: the server may have answered and rotated the token, and the answer was
  /// lost. The server accepts the old token again for 60 s after it rotated it; a later request reads
  /// as a reuse and revokes the sign-in, so ask again soon.
  timedOut,

  /// The server answered with something other than a token (an error, 401, 403 or 5xx).
  refused,

  /// The server said the refresh token is dead (`invalid_grant`): the account has to sign in again.
  revoked,

  /// No refresh token is stored: nobody is signed in under this account.
  noToken,

  /// Another isolate holds the account lock, or the lock could not be taken.
  busy,
}
