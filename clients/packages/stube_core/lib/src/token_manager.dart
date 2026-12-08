import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;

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
  );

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
  );

  /// How long a refresh request may take before it is treated as lost.
  static const _timeout = Duration(seconds: 30);

  final SecretStore _secrets;
  final String _accountKey;
  final Uri _tokenEndpoint;
  final String _clientId;
  final Directory _lockDirectory;
  final http.Client _http;
  final DateTime Function() _clock;
  final void Function()? _onSignedOut;
  final Duration _leeway;

  String? _accessToken;
  DateTime? _expiresAt;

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

  /// Rotates the stored refresh token and returns the new access token.
  ///
  /// Returns null when the account is signed out or the request failed; a
  /// failed request keeps the stored token, so the next attempt uses it again.
  Future<String?> refresh() async {
    final lock = await _lock();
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
      final access = json?['access_token'];
      final rotated = json?['refresh_token'];
      final expiresIn = json?['expires_in'];
      if (access is! String || rotated is! String || expiresIn is! int) {
        return null;
      }
      // Durable before use: the next request may already need the rotation.
      await _secrets.write(_refreshKey, rotated);
      _accessToken = access;
      _expiresAt = _clock().add(Duration(seconds: expiresIn));
      return access;
    } finally {
      await _release(lock);
    }
  }

  /// Drops the in-memory access token and deletes the stored refresh token.
  Future<void> signOut() async {
    await _secrets.delete(_refreshKey);
    _forget();
  }

  String get _refreshKey => refreshTokenKey(_accountKey);

  void _forget() {
    _accessToken = null;
    _expiresAt = null;
  }

  /// The exclusive account lock, held until the refresh is done.
  ///
  /// The lock is a file created with `exclusive: true`: the OS makes that
  /// atomic, and unlike `RandomAccessFile.lock` it also serialises isolates of
  /// one process, which is where the UI and background engines run.
  Future<File> _lock() async {
    final name = base64Url.encode(utf8.encode(_accountKey)).replaceAll('=', '');
    final file = File('${_lockDirectory.path}/$name.lock');
    while (true) {
      try {
        await file.create(exclusive: true);
        return file;
      } on FileSystemException {
        if (await _isStale(file)) {
          // A holder that died left it behind; a refresh never takes minutes.
          await file.delete();
          continue;
        }
        await Future<void>.delayed(const Duration(milliseconds: 25));
      }
    }
  }

  /// A lock older than this was left by a process that died.
  static const _staleAfter = Duration(minutes: 2);

  static Future<bool> _isStale(File file) async {
    try {
      final stat = await file.stat();
      return stat.type == FileSystemEntityType.file &&
          DateTime.now().difference(stat.modified) > _staleAfter;
    } on FileSystemException {
      return false;
    }
  }

  static Future<void> _release(File file) async {
    try {
      await file.delete();
    } on FileSystemException {
      // Already gone: a stale-lock sweep took it, which is harmless.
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
