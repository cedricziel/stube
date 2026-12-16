import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:stube_core/stube_core.dart';

import 'app_fixture.dart';

const _callback = 'https://stube.58lab.org/oauth/app-callback/photos';

String _base64Url(List<int> bytes) =>
    base64UrlEncode(bytes).replaceAll('=', '');

String _segment(Map<String, Object?> json) =>
    _base64Url(utf8.encode(jsonEncode(json)));

/// The browser: records the authorization request and answers with a callback.
class FakeBrowser implements BrowserAuthenticator {
  /// Answers a callback built from the request, as the server's page would.
  Uri? Function(Uri request) answer = approve;

  /// A fixed failure thrown after recording the request, when set.
  Object? failure;

  /// Every authorization request the app opened.
  final opened = <Uri>[];

  /// A person who approved: the code, the app's own `state` and the server's `iss`.
  static Uri approve(Uri request) => Uri.parse(_callback).replace(
    queryParameters: {
      'code': 'code-1',
      'state': request.queryParameters['state']!,
      'iss': home,
    },
  );

  /// Like [approve], with a code that names this request's nonce, so a late answer to an earlier
  /// request still gets an ID token that checks out.
  static Uri approveOwn(Uri request) => Uri.parse(_callback).replace(
    queryParameters: {
      'code': 'for-${request.queryParameters['nonce']}',
      'state': request.queryParameters['state']!,
      'iss': home,
    },
  );

  /// Like [approve], from a server whose issuer is [issuer] instead of the default one.
  static Uri Function(Uri) approveFor(String issuer) =>
      (request) => Uri.parse(_callback).replace(
        queryParameters: {
          'code': 'code-1',
          'state': request.queryParameters['state']!,
          'iss': issuer,
        },
      );

  /// A callback that carries another attempt's `state`.
  static Uri wrongState(Uri request) => Uri.parse(
    _callback,
  ).replace(queryParameters: {'code': 'code-1', 'state': 'other', 'iss': home});

  /// A callback from another issuer than the server's.
  static Uri otherIssuer(Uri request) => Uri.parse(_callback).replace(
    queryParameters: {
      'code': 'code-1',
      'state': request.queryParameters['state']!,
      'iss': 'https://evil.example.org',
    },
  );

  /// A callback in which the server's page says the person was not allowed in, or failed.
  static Uri Function(Uri) refused(String error) =>
      (request) => Uri.parse(_callback).replace(
        queryParameters: {
          'error': error,
          'state': request.queryParameters['state']!,
          'iss': home,
        },
      );

  /// A person who closed the browser.
  static Uri? close(Uri request) => null;

  /// Holds the sheet open until it completes, as a person who is still signing in.
  Completer<void>? gate;

  /// How many sheets have handed their answer back to the app.
  var answered = 0;

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    opened.add(authorizationUrl);
    await gate?.future;
    if (failure case final failure?) {
      throw failure;
    }
    answered++;
    return answer(authorizationUrl);
  }
}

/// A Stube server that discovers, publishes its keys and mints tokens for [subject].
class FakeServer {
  FakeServer(this.key, {String? signedInSubject, String? issuer})
    : identitySubject = signedInSubject ?? subject,
      issuer = issuer ?? home;

  /// The origin that signs the ID tokens: [home] unless a test serves another server.
  final String issuer;

  /// The key the ID tokens are signed with and the JWKS publishes.
  final JsonWebKey key;

  /// The verified account minted by this fake identity server.
  final String identitySubject;

  /// The browser whose last request holds the `nonce` the ID token must echo.
  late FakeBrowser browser;

  /// Every path the app asked of the server, in order; a revocation would show here.
  final paths = <String>[];

  /// The token requests the app made.
  final tokenRequests = <Map<String, String>>[];

  /// Answers the token request with this status and no tokens, when set.
  int? tokenStatus;

  /// Puts another attempt's nonce in the ID token, so the app must refuse it.
  bool wrongNonce = false;

  /// Holds the answer to the server's own discovery until it completes, when set: an address
  /// being added is then in flight for as long as a test needs.
  Completer<void>? discoveryGate;

  http.Client get client => MockClient((request) async {
    paths.add(request.url.path);
    if (request.url.path == '/.well-known/stube') {
      await discoveryGate?.future;
    }
    final origin = request.url.origin;
    switch (request.url.path) {
      case '/.well-known/stube':
        return _json({
          'name': 'Home',
          'version': '0.1.0',
          'public_url': origin,
          'modules': [
            {'id': 'files', 'version': '0.1.0', 'api': '/api/files/v1'},
            {'id': 'photos', 'version': '0.1.0', 'api': '/api/photos/v1'},
          ],
          'links': {
            'openid-configuration': '$origin/.well-known/openid-configuration',
          },
        });
      case '/.well-known/openid-configuration':
        return _json({
          'issuer': origin,
          'authorization_endpoint': '$origin/oauth/authorize',
          'token_endpoint': '$origin/oauth/token',
          'jwks_uri': '$origin/.well-known/jwks.json',
        });
      case '/.well-known/jwks.json':
        return _json({
          'keys': [key.toJson()],
        });
      case '/oauth/token':
        tokenRequests.add(request.bodyFields);
        final status = tokenStatus;
        return status != null
            ? http.Response('SENTINEL /data/user/0/secret', status)
            : _json(_tokens(request.bodyFields['code'] ?? ''));
    }
    return http.Response('', 404);
  });

  Map<String, Object?> _tokens(String code) {
    final nonce = wrongNonce
        ? 'other'
        : code.startsWith('for-')
        ? code.substring(4)
        : browser.opened.last.queryParameters['nonce'];
    final input =
        '${_segment({'alg': 'RS256', 'typ': 'JWT', 'kid': key.keyId})}.'
        '${_segment({'iss': issuer, 'aud': appClientId, 'sub': identitySubject, 'sid': 'session-1', 'name': 'Alex', 'exp': DateTime.now().add(const Duration(minutes: 10)).millisecondsSinceEpoch ~/ 1000, 'nonce': nonce})}';
    final signature = _base64Url(
      key.sign(utf8.encode(input), algorithm: 'RS256'),
    );
    return {
      'access_token':
          'e30.${_segment({'sub': identitySubject, 'sid': 'session-1', 'hh': 'stube:identity:household:h1'})}.sig',
      'refresh_token': refreshToken,
      'id_token': '$input.$signature',
      'token_type': 'Bearer',
      'expires_in': 3600,
      'scope': 'openid profile offline_access core:read core:write',
    };
  }

  http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}
