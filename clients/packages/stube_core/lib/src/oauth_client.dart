import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';

import 'jwt_claims.dart';
import 'openid_metadata.dart';
import 'server.dart';
import 'server_info.dart';

/// The app-link host the store apps claim their sign-in redirect on.
///
/// A build-time setting of the first-party apps: self-built apps point it at
/// the instance's own domain once its association files name them.
const defaultAppLinkDomain = 'stube.58lab.org';

/// The public client the Flutter apps sign in as.
const appClientId = 'stube-app';

/// The scopes every sign-in asks for besides the module scopes.
const oauthBaseScopes = [
  'openid',
  'profile',
  'offline_access',
  'core:read',
  'core:write',
];

/// The scope the apps never request, whatever a caller passes.
const _instanceAdmin = 'instance:admin';

/// How long sign-in waits for the server's current module list.
const _discoveryTimeout = Duration(seconds: 5);

int _effectivePort(Uri uri) {
  if (uri.hasPort) {
    return uri.port;
  }
  return switch (uri.scheme) {
    'https' => 443,
    'http' => 80,
    _ => -1,
  };
}

/// One of the first-party apps, as the authorization request sees it.
class OAuthApp {
  /// Creates an app with its own claimed callback [callbackPath] and the
  /// [modules] whose scopes it needs.
  const OAuthApp({
    required this.callbackPath,
    required this.modules,
    this.appLinkDomain = defaultAppLinkDomain,
    this.clientId = appClientId,
    this.refreshesModules = false,
  });

  /// The path the app claims on the app-link host, such as
  /// `/oauth/app-callback/photos`.
  final String callbackPath;

  /// The module ids whose `:read` and `:write` scopes it asks for.
  final List<String> modules;

  /// The app-link host whose association file names this app for
  /// [callbackPath].
  final String appLinkDomain;

  /// The public client the apps sign in as; never confidential, never
  /// `instance:admin`.
  final String clientId;

  /// Whether sign-in reads which modules the server has now, for an app that
  /// shows whatever the server serves. Otherwise the saved document answers.
  final bool refreshesModules;

  /// The claimed `https` redirect the browser returns to.
  ///
  /// Private-use schemes are not used: any app can register one, and
  /// `stube-app` is a public client, so a code delivered to a scheme could be
  /// redeemed by another app.
  Uri get redirectUri => Uri.parse('https://$appLinkDomain$callbackPath');
}

/// Runs the authorization request in the platform's authentication browser.
///
/// The platform pieces live behind this interface so `stube_core` stays pure
/// Dart; the Flutter implementation is in `package:stube_core/flutter.dart`.
abstract interface class BrowserAuthenticator {
  /// Opens [authorizationUrl] outside the app and returns the callback URL the
  /// browser came back to, or null when the session did not complete.
  Future<Uri?> authenticate(Uri authorizationUrl);
}

/// A fixed, safe failure reported while starting or completing the system
/// authentication session.
enum BrowserAuthenticationFailure {
  /// iOS had no window to present the authentication session from.
  presentationAnchorMissing(
    'AUTH_PRESENTATION_ANCHOR_MISSING',
    "Stube couldn't show system sign-in. Return to Stube and try again.",
    launchFailure: true,
  ),

  /// The operating system refused to start the authentication session.
  sessionStartRejected(
    'AUTH_SESSION_START_REJECTED',
    "The system couldn't start sign-in. Return to Stube and try again.",
    launchFailure: true,
  ),

  /// iOS accepted the session and later reported canceledLogin.
  sessionCancelled(
    'AUTH_SESSION_CANCELLED',
    "Sign-in didn't complete. Try again if you still want to sign in.",
    cancellation: true,
  ),

  /// iOS returned a terminal callback that did not match the active attempt.
  invalidCallback(
    'AUTH_CALLBACK_INVALID',
    'The system returned an invalid sign-in response. Try again.',
  ),

  /// The accepted authentication session failed before returning a callback.
  sessionFailed('AUTH_SESSION_FAILED', "Sign-in couldn't complete. Try again.");

  const BrowserAuthenticationFailure(
    this.diagnosticCode,
    this.message, {
    this.launchFailure = false,
    this.cancellation = false,
  });

  /// The stable code safe to show in a support report.
  final String diagnosticCode;

  /// A fixed message that carries no native or server supplied text.
  final String message;

  /// Whether this failure means the system session could not be launched.
  final bool launchFailure;

  /// Whether the native session ended with its cancellation result.
  final bool cancellation;
}

/// A native authentication failure whose code and message are fixed by Stube.
final class BrowserAuthenticationException implements Exception {
  /// Creates the fixed failure reported by the system authentication bridge.
  const BrowserAuthenticationException(this.failure);

  /// The safe native failure.
  final BrowserAuthenticationFailure failure;
}

/// Why a sign-in did not finish.
enum SignInProblem {
  /// The callback's `state` is not the one the app sent.
  stateMismatch,

  /// The callback's `iss` is not the issuer that was discovered (RFC 9207).
  issuerMismatch,

  /// The server's authorization page answered `error=access_denied`.
  accessDenied,

  /// The server's authorization page answered another OAuth error.
  authorizationFailed,

  /// The token endpoint refused the code exchange.
  tokenRequestFailed,

  /// The ID token failed signature or claim validation.
  invalidIdToken,

  /// The system authentication session could not be launched.
  browserLaunchFailed,

  /// The accepted system authentication session failed before completion.
  authenticationSessionFailed,

  /// The accepted system authentication session completed with canceledLogin.
  authenticationSessionCancelled,
}

/// The outcome of a sign-in.
sealed class SignInResult {
  const SignInResult();
}

/// The person signed in; the tokens live in memory only.
final class SignInSucceeded extends SignInResult {
  /// Creates a signed-in result.
  const SignInSucceeded({required this.tokens, required this.account});

  /// The tokens the token endpoint issued.
  final TokenSet tokens;

  /// Who signed in, from the ID token and the access token.
  final SignedInAccount account;
}

/// The person closed the browser sheet; nothing happened and nothing is stored.
final class SignInCancelled extends SignInResult {
  /// Creates a result for a session that did not complete.
  const SignInCancelled();
}

/// The sign-in failed and nothing is stored.
final class SignInFailed extends SignInResult {
  /// Creates a failure with its [problem] and a message the app can show.
  const SignInFailed(this.problem, this.message);

  /// What went wrong.
  final SignInProblem problem;

  /// A message for the person.
  final String message;
}

/// The tokens of one sign-in, held in memory until the token manager stores
/// the refresh token.
class TokenSet {
  /// Creates a token set.
  const TokenSet({
    required this.accessToken,
    required this.refreshToken,
    required this.expiresAt,
    required this.scopes,
  });

  /// The bearer token for API calls.
  final String accessToken;

  /// The refresh token; only the platform keystore may persist it.
  final String? refreshToken;

  /// When [accessToken] expires.
  final DateTime expiresAt;

  /// The scopes the server granted.
  final List<String> scopes;
}

/// Who signed in.
class SignedInAccount {
  /// Creates an account from its claims.
  const SignedInAccount({
    required this.subject,
    required this.sessionId,
    this.name,
    this.email,
    this.household,
  });

  /// The account's global ID (`sub`), which the server verified.
  final String subject;

  /// The session (`sid`) the tokens belong to.
  final String sessionId;

  /// The display name, when the `profile` scope was granted.
  final String? name;

  /// The email address, when the `email` scope was granted.
  final String? email;

  /// The household the access token is bound to, from its `hh` claim.
  ///
  /// Decoded, not verified: the server verifies it.
  final String? household;
}

/// The authorization code flow with PKCE (RFC 8252), against one [server].
///
/// [signIn] builds the request for [app], runs it in [browser], checks the
/// callback and exchanges the code. It never sends a code or `code_verifier`
/// to an origin other than the one the [OpenIdMetadata] pinned, and it stores
/// nothing: the caller owns token storage.
class OAuthClient {
  /// Creates a client for [server] signing in [app] through [browser].
  OAuthClient({
    required this.server,
    required this.app,
    required this.browser,
    http.Client? httpClient,
    Random? random,
    DateTime Function()? clock,
    this.freshReplyTimeout = const Duration(seconds: 20),
  }) : _http = httpClient ?? http.Client(),
       _random = random ?? Random.secure(),
       _clock = clock ?? DateTime.now;

  /// The server the app signs in to.
  final Server server;

  /// The app that signs in.
  final OAuthApp app;

  /// The platform browser.
  final BrowserAuthenticator browser;

  /// How long a sign-in with `freshFor` waits for each reply after the browser came back. An
  /// ordinary sign-in has no limit.
  final Duration freshReplyTimeout;

  final http.Client _http;
  final Random _random;
  final DateTime Function() _clock;

  /// Runs the whole flow and returns what happened.
  ///
  /// [freshFor] asks for a new sign-in (`max_age=0`) for that household, to
  /// confirm one action. A sign-in abandoned while the browser was open is then
  /// not redeemed, and a token request without a usable reply (none in time, or
  /// a 5xx) is sent once more: the server
  /// answers, or revokes the grant that the first request began. [onIssued] gets
  /// the refresh token before anything in the reply is checked, so the caller
  /// can end a sign-in that is refused.
  ///
  /// The browser is not opened when [isCurrent] says the person left while the server's
  /// modules were being read; the result is then [SignInCancelled].
  ///
  /// The token request is only made after `state` and `iss` are accepted, and
  /// the ID token is only used after its signature and claims are validated.
  Future<SignInResult> signIn({
    bool Function()? isCurrent,
    String? freshFor,
    Future<void> Function(String refreshToken)? onIssued,
  }) async {
    final metadata = server.metadata;
    if (metadata == null) {
      return const SignInFailed(
        SignInProblem.authorizationFailed,
        "This server's sign-in configuration is invalid",
      );
    }
    final state = _randomToken(16);
    final nonce = _randomToken(16);
    final verifier = _randomToken(32);
    final scopes = _scope(
      app.refreshesModules ? await _servedModules() : server.info,
    );
    if (isCurrent != null && !isCurrent()) return const SignInCancelled();
    final request = metadata.authorizationEndpoint.replace(
      queryParameters: {
        ...metadata.authorizationEndpoint.queryParameters,
        'response_type': 'code',
        'client_id': app.clientId,
        'redirect_uri': app.redirectUri.toString(),
        'code_challenge': _challenge(verifier),
        'code_challenge_method': 'S256',
        'scope': scopes.join(' '),
        'state': state,
        'nonce': nonce,
        'resource': '${server.origin}/api',
        if (freshFor != null) ...{'max_age': '0', 'household': freshFor},
      },
    );

    final Uri? callback;
    try {
      callback = await browser.authenticate(request);
    } on BrowserAuthenticationException catch (error) {
      final failure = error.failure;
      return SignInFailed(
        failure.launchFailure
            ? SignInProblem.browserLaunchFailed
            : failure.cancellation
            ? SignInProblem.authenticationSessionCancelled
            : SignInProblem.authenticationSessionFailed,
        '${failure.message} [${failure.diagnosticCode}]',
      );
    } on Exception {
      return const SignInFailed(
        SignInProblem.authorizationFailed,
        'Sign-in failed, try again',
      );
    }
    if (callback == null) {
      return const SignInCancelled();
    }
    // The code is only usable when it came back to this app's own claimed
    // path; another origin got the redirect.
    if (callback.scheme != app.redirectUri.scheme ||
        callback.host != app.redirectUri.host ||
        callback.path != app.redirectUri.path ||
        _effectivePort(callback) != _effectivePort(app.redirectUri)) {
      return const SignInFailed(
        SignInProblem.authorizationFailed,
        'Sign-in failed, try again',
      );
    }

    // `state` and `iss` are checked before the error branch: a callback that
    // names another attempt or another issuer is a mix-up, whatever it says.
    final params = callback.queryParameters;
    final callbackStates = callback.queryParametersAll['state'] ?? const [];
    if (callbackStates.length != 1 || callbackStates.single != state) {
      return const SignInFailed(
        SignInProblem.stateMismatch,
        'Sign-in failed, try again',
      );
    }
    // RFC 9207: the server advertises and sends `iss`; a callback without it,
    // or with another issuer, is refused.
    if (params['iss'] != metadata.issuer.toString()) {
      return const SignInFailed(
        SignInProblem.issuerMismatch,
        'Sign-in failed, try again',
      );
    }
    final error = params['error'];
    if (error != null) {
      return error == 'access_denied'
          ? const SignInFailed(
              SignInProblem.accessDenied,
              'Sign-in was not allowed',
            )
          : const SignInFailed(
              SignInProblem.authorizationFailed,
              'Sign-in failed, try again',
            );
    }
    final code = params['code'];
    if (code == null) {
      return const SignInFailed(
        SignInProblem.authorizationFailed,
        'Sign-in failed, try again',
      );
    }

    if (freshFor != null && isCurrent != null && !isCurrent()) {
      return const SignInCancelled();
    }
    return _exchange(
      metadata,
      fresh: freshFor != null,
      onIssued: onIssued,
      code: code,
      verifier: verifier,
      nonce: nonce,
      requested: scopes,
    );
  }

  /// The modules the server serves now, so a sign-in after an upgrade asks for the new
  /// ones. The saved document answers when the current one cannot be read.
  Future<ServerInfo> _servedModules() async {
    final abort = Completer<void>();
    try {
      return await _currentInfo(abort.future).timeout(_discoveryTimeout) ??
          server.info;
    } on Object {
      // Sign-in still works with the modules already known.
      return server.info;
    } finally {
      // Stops a transfer that timed out or grew too large.
      abort.complete();
    }
  }

  /// The server's discovery document as it is now, or null when it does not answer with one.
  Future<ServerInfo?> _currentInfo(Future<void> abort) async {
    final request =
        http.AbortableRequest(
            'GET',
            server.origin.resolve('/.well-known/stube'),
            abortTrigger: abort,
          )
          ..followRedirects = false
          ..headers['accept'] = 'application/json';
    final response = await _http.send(request);
    if (response.statusCode != 200) return null;
    final bytes = BytesBuilder(copy: false);
    await for (final chunk in response.stream) {
      bytes.add(chunk);
      if (bytes.length > maxDiscoveryBytes) return null;
    }
    return ServerInfo.fromJson(
      jsonDecode(utf8.decode(bytes.takeBytes())) as Map<String, dynamic>,
    );
  }

  /// The scopes this app asks for: the base set plus the module scopes the
  /// server enables.
  List<String> _scope(ServerInfo served) => [
    ...oauthBaseScopes,
    for (final module in app.modules)
      if (served.hasModule(module)) ...['$module:read', '$module:write'],
  ].where((scope) => scope != _instanceAdmin).toList();

  Future<SignInResult> _exchange(
    OpenIdMetadata metadata, {
    required String code,
    required String verifier,
    required String nonce,
    required List<String> requested,
    required bool fresh,
    required Future<void> Function(String refreshToken)? onIssued,
  }) async {
    Future<http.Response> redeem() => _http.post(
      metadata.tokenEndpoint,
      headers: const {
        'accept': 'application/json',
        'content-type': 'application/x-www-form-urlencoded',
      },
      body: {
        'grant_type': 'authorization_code',
        'code': code,
        'redirect_uri': app.redirectUri.toString(),
        'client_id': app.clientId,
        'code_verifier': verifier,
      },
    );
    final http.Response response;
    try {
      response = fresh ? await _redeemFresh(redeem) : await redeem();
    } on http.ClientException {
      return const SignInFailed(
        SignInProblem.tokenRequestFailed,
        'Could not reach this server',
      );
    }
    if (response.statusCode != 200) {
      return const SignInFailed(
        SignInProblem.tokenRequestFailed,
        'Sign-in failed, try again',
      );
    }
    final Object? decoded;
    try {
      decoded = jsonDecode(utf8.decode(response.bodyBytes));
    } on FormatException {
      return const SignInFailed(
        SignInProblem.tokenRequestFailed,
        'Sign-in failed, try again',
      );
    }
    if (decoded is! Map<String, dynamic>) {
      return const SignInFailed(
        SignInProblem.tokenRequestFailed,
        'Sign-in failed, try again',
      );
    }

    final refreshToken = decoded['refresh_token'];
    if (refreshToken is String) await onIssued?.call(refreshToken);
    final accessToken = decoded['access_token'];
    final idToken = decoded['id_token'];
    if (accessToken is! String || idToken is! String) {
      return const SignInFailed(
        SignInProblem.tokenRequestFailed,
        'Sign-in failed, try again',
      );
    }

    final verifying = _verifyIdToken(metadata, idToken, nonce: nonce);
    final claims = fresh
        ? await verifying.timeout(freshReplyTimeout, onTimeout: () => null)
        : await verifying;
    if (claims == null) {
      return const SignInFailed(
        SignInProblem.invalidIdToken,
        'Sign-in failed, try again',
      );
    }

    final expiresIn = decoded['expires_in'];
    if (expiresIn is! int || expiresIn <= 0) {
      return const SignInFailed(
        SignInProblem.tokenRequestFailed,
        'Sign-in failed, try again',
      );
    }
    final scope = decoded['scope'];
    final name = claims['name'];
    final email = claims['email'];
    return SignInSucceeded(
      tokens: TokenSet(
        accessToken: accessToken,
        refreshToken: refreshToken is String ? refreshToken : null,
        expiresAt: _clock().add(Duration(seconds: expiresIn)),
        scopes: scope is String ? scope.split(' ') : requested,
      ),
      account: SignedInAccount(
        subject: claims.subject ?? '',
        sessionId: claims.sid ?? '',
        name: name is String ? name : null,
        email: email is String ? email : null,
        household: unverifiedClaim(accessToken, 'hh'),
      ),
    );
  }

  /// Sends the code again when the first reply was lost: the grant it may have begun is unknown
  /// here, and the server revokes it when it sees the code twice.
  Future<http.Response> _redeemFresh(
    Future<http.Response> Function() redeem,
  ) async {
    Future<http.Response> once() => redeem().timeout(
      freshReplyTimeout,
      onTimeout: () => throw http.ClientException('No reply in time'),
    );
    try {
      final response = await once();
      if (response.statusCode < 500) return response;
    } on http.ClientException {
      // Sent again below.
    }
    return once();
  }

  /// Validates the ID token's signature and claims, or null when it fails.
  Future<JsonWebTokenClaims?> _verifyIdToken(
    OpenIdMetadata metadata,
    String idToken, {
    required String nonce,
  }) async {
    final JsonWebToken token;
    try {
      token = JsonWebToken.unverified(idToken);
    } on Object {
      return null;
    }
    const allowed = ['RS256', 'EdDSA'];
    var verified = await _verifySignature(token, metadata, allowed);
    if (!verified) {
      // The server publishes the next signing key before it signs with it, so
      // a cached set can miss the `kid` of a fresh token. Fetch once more.
      verified = await _verifySignature(
        token,
        metadata,
        allowed,
        refresh: true,
      );
    }
    if (!verified) {
      return null;
    }
    final claims = token.claims;
    final expiry = claims.expiry;
    if (expiry == null || !expiry.isAfter(_clock())) {
      return null;
    }
    if (claims.issuer?.toString() != metadata.issuer.toString()) {
      return null;
    }
    if (!(claims.audience ?? const []).contains(app.clientId)) {
      return null;
    }
    if (claims['nonce'] != nonce) {
      return null;
    }
    return claims;
  }

  Future<bool> _verifySignature(
    JsonWebToken token,
    OpenIdMetadata metadata,
    List<String> allowed, {
    bool refresh = false,
  }) async {
    final keys = await _jwks(metadata.jwksUri, refresh: refresh);
    if (keys == null) {
      return false;
    }
    final store = JsonWebKeyStore()..addKeySet(keys);
    return token.verify(store, allowedArguments: allowed);
  }

  /// The published keys, reused for an hour and on request.
  Future<JsonWebKeySet?> _jwks(Uri url, {bool refresh = false}) async {
    final cached = _keySet;
    final fetchedAt = _keySetFetchedAt;
    if (!refresh &&
        cached != null &&
        fetchedAt != null &&
        _clock().isBefore(fetchedAt.add(_jwksLifetime))) {
      return cached;
    }
    try {
      final response = await _http.get(
        url,
        headers: const {'accept': 'application/json'},
      );
      if (response.statusCode != 200) {
        return null;
      }
      final decoded = jsonDecode(utf8.decode(response.bodyBytes));
      if (decoded is! Map<String, dynamic>) {
        return null;
      }
      _keySetFetchedAt = _clock();
      return _keySet = JsonWebKeySet.fromJson(decoded);
    } on Object {
      return null;
    }
  }

  /// How long a fetched key set is reused; the server rotates keys monthly and
  /// serves the set with an hour's `Cache-Control`.
  static const _jwksLifetime = Duration(hours: 1);

  JsonWebKeySet? _keySet;
  DateTime? _keySetFetchedAt;

  /// Random bytes, base64url without padding.
  String _randomToken(int bytes) {
    final random = List<int>.generate(bytes, (_) => _random.nextInt(256));
    return base64Url.encode(random).replaceAll('=', '');
  }

  static String _challenge(String verifier) => base64Url
      .encode(sha256.convert(ascii.encode(verifier)).bytes)
      .replaceAll('=', '');
}
