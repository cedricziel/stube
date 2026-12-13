import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:http/http.dart' as http;

import 'account_record.dart';
import 'canonical_origin.dart';
import 'jwt_claims.dart';
import 'oauth_client.dart';
import 'secret_store.dart';

/// Refreshes one account's access token under an OS file lock.
///
/// Identity rejects refresh-token reuse with no grace period, and the apps run
/// UI and background work in separate isolates that may be alive at once, so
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
    this._boundServer,
    this._boundAccountId,
  });

  /// How long a refresh request may take before it is treated as lost.
  static const _timeout = Duration(seconds: 30);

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
  final Uri? _boundServer;
  final String? _boundAccountId;

  String? _accessToken;
  DateTime? _expiresAt;
  String? _household;

  /// The household the current access token is bound to, from its `hh` claim.
  String? get household => _household;

  /// The access token this isolate holds; never persisted.
  String? get accessToken => _accessToken;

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
  /// The manager must be bound with [TokenManager.forAccount], and [server]
  /// and [account]'s verified subject must be the server and account it is
  /// bound to; otherwise nothing is taken over, so one account's session can
  /// never be stored under another's key. Under the account lock [refresh]
  /// uses, it stores only the refresh token in the [SecretStore] under this
  /// account's key and keeps the access token and its expiry in memory. The
  /// household comes from [account], or from the access token's `hh` claim. It
  /// does not refresh: the adopted access token is used as is until it nears
  /// its expiry.
  ///
  /// Throws [AdoptRefused], having created no lock and changed nothing, when
  /// the manager is not bound, [server] or [account] is not the bound one, or
  /// [tokens] carries no refresh token. It also throws, having written
  /// nothing, when another holder keeps the lock past `lockTimeout`.
  Future<void> adopt(
    TokenSet tokens,
    SignedInAccount account, {
    required Uri server,
    Duration? lockTimeout,
  }) async {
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
    final File lock;
    try {
      lock = await _lock(lockTimeout);
    } on _LockBusy {
      throw const AdoptRefused(AdoptProblem.accountLocked);
    }
    try {
      await _secrets.write(_refreshKey, refreshToken);
      _accessToken = tokens.accessToken;
      _expiresAt = tokens.expiresAt;
      _household =
          account.household ?? unverifiedClaim(tokens.accessToken, 'hh');
    } finally {
      await _release(lock);
    }
  }

  /// Rotates the stored refresh token and returns the new access token.
  ///
  /// Returns null when the account is signed out or the request failed; a
  /// failed request keeps the stored token, so the next attempt uses it again.
  Future<String?> refresh() async {
    final File lock;
    try {
      lock = await _lock();
    } on _LockBusy {
      return null;
    }
    try {
      final stored = await _secrets.read(_refreshKey);
      if (stored == null) {
        _forget();
        return null;
      }
      final http.Response response;
      try {
        response = await _http
            .post(
              _tokenEndpoint,
              headers: const {
                'accept': 'application/json',
                'content-type': 'application/x-www-form-urlencoded',
              },
              body: {
                'grant_type': 'refresh_token',
                'refresh_token': stored,
                'client_id': _clientId,
              },
            )
            .timeout(_timeout);
      } on http.ClientException {
        return null;
      } on TimeoutException {
        return null;
      }
      if (response.statusCode == 400 && _isInvalidGrant(response)) {
        // Reuse was detected or the family was revoked: the token is dead.
        await _secrets.delete(_refreshKey);
        _forget();
        _onSignedOut?.call();
        return null;
      }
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
      _accessToken = access;
      _expiresAt = _clock().add(
        Duration(seconds: expiresIn is int && expiresIn > 0 ? expiresIn : 0),
      );
      _household = unverifiedClaim(access, 'hh') ?? _household;
      return access;
    } finally {
      await _release(lock);
    }
  }

  /// Exchanges the stored refresh token for one bound to [household].
  ///
  /// Runs under the same account lock as [refresh]. A household the account is
  /// not (or no longer) a member of leaves everything as it was: the server
  /// spends no token, so the current household and tokens stay.
  Future<HouseholdSwitch> switchHousehold(String household) async {
    final File lock;
    try {
      lock = await _lock();
    } on _LockBusy {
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
        response = await _http
            .post(
              _tokenEndpoint,
              headers: const {
                'accept': 'application/json',
                'content-type': 'application/x-www-form-urlencoded',
              },
              body: {
                'grant_type': _exchangeGrant,
                'subject_token': stored,
                'subject_token_type': _refreshTokenType,
                'household': household,
                'client_id': _clientId,
              },
            )
            .timeout(_timeout);
      } on http.ClientException {
        return HouseholdSwitch.failed;
      } on TimeoutException {
        return HouseholdSwitch.failed;
      }
      final json = _json(response);
      if (response.statusCode == 400 && json?['error'] == 'invalid_target') {
        return HouseholdSwitch.notAMember;
      }
      if (response.statusCode == 400 && json?['error'] == 'invalid_grant') {
        // The family is revoked: the account signs in again.
        await _secrets.delete(_refreshKey);
        _forget();
        _onSignedOut?.call();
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
      _accessToken = access;
      final expiresIn = json?['expires_in'];
      _expiresAt = _clock().add(
        Duration(seconds: expiresIn is int && expiresIn > 0 ? expiresIn : 0),
      );
      _household = unverifiedClaim(access, 'hh') ?? _household;
      return HouseholdSwitch.switched;
    } finally {
      await _release(lock);
    }
  }

  /// Signs the account out: revokes with [revoke] (best effort) and deletes
  /// the stored refresh token under the account lock, then forgets the access
  /// token this isolate holds.
  ///
  /// Holding the lock keeps an in-flight [refresh] from writing a rotation
  /// after the secret is gone. If the lock stays busy past [lockTimeout] the
  /// secret is still deleted: leaving the device signed in is worse than the
  /// small window in which that refresh could store its rotation.
  ///
  /// Returns whether [revoke] reported success; signing out works offline
  /// either way.
  Future<bool> signOut({
    Future<bool> Function(String refreshToken)? revoke,
  }) async {
    File? lock;
    try {
      lock = await _lock();
    } on _LockBusy {
      lock = null;
    }
    try {
      final stored = await _secrets.read(_refreshKey);
      var revoked = false;
      if (stored != null && revoke != null) {
        try {
          revoked = await revoke(stored);
        } on Exception {
          revoked = false;
        }
      }
      await _secrets.delete(_refreshKey);
      _forget();
      return revoked;
    } finally {
      if (lock != null) {
        await _release(lock);
      }
    }
  }

  String get _refreshKey => refreshTokenKey(_accountKey);

  void _forget() {
    _accessToken = null;
    _expiresAt = null;
    _household = null;
  }

  /// The exclusive account lock, held until the refresh is done.
  ///
  /// The lock is a file created with `exclusive: true`: the OS makes that
  /// atomic, and unlike `RandomAccessFile.lock` it also serialises isolates of
  /// one process, which is where the UI and background engines run.
  ///
  /// A lock is never taken from its holder on a timer: a holder that was
  /// suspended past a threshold may still resume and spend the token, so
  /// stealing the lock would rotate twice and revoke the family. Waiting is
  /// bounded instead, and a lock left by a dead process is cleared with
  /// [clearLock] once at app start.
  Future<File> _lock([Duration? timeout]) async {
    await _lockDirectory.create(recursive: true);
    final file = File('${_lockDirectory.path}/$_lockName.lock');
    final owner = _randomOwner();
    final deadline = DateTime.now().add(timeout ?? _lockTimeout);
    while (true) {
      try {
        await file.create(exclusive: true);
        await file.writeAsString(owner);
        _owner = owner;
        return file;
      } on FileSystemException {
        if (DateTime.now().isAfter(deadline)) {
          // Someone else holds it; the caller gets no token this time.
          throw const _LockBusy();
        }
        await Future<void>.delayed(const Duration(milliseconds: 25));
      }
    }
  }

  /// Deletes this account's lock file.
  ///
  /// Call once at app start, before any refresh: a lock file that survived a
  /// previous process is dead, and this process has not taken one yet. Never
  /// call it while a refresh may be in flight.
  Future<void> clearLock() async {
    try {
      await File('${_lockDirectory.path}/$_lockName.lock').delete();
    } on FileSystemException {
      // No lock to clear.
    }
  }

  String get _lockName =>
      base64Url.encode(utf8.encode(_accountKey)).replaceAll('=', '');

  String? _owner;

  static String _randomOwner() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }

  /// Deletes [file] only if this manager still owns it.
  Future<void> _release(File file) async {
    try {
      if (await file.readAsString() != _owner) {
        return;
      }
      await file.delete();
    } on FileSystemException {
      // Already gone.
    }
  }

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

/// What a household switch did.
enum HouseholdSwitch {
  /// The tokens now belong to the requested household.
  switched,

  /// The account is not (or no longer) a member of that household; the current
  /// household stays active and no token was spent.
  notAMember,

  /// The switch could not be completed; the current household stays active.
  failed,
}

/// Why [TokenManager.adopt] took nothing over.
enum AdoptProblem {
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
