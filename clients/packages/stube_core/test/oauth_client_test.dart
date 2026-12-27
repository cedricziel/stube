import 'dart:convert';
import 'dart:math';

import 'package:crypto/crypto.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _home = 'https://home.example.org';
const _issuer = 'https://home.example.org';
const _callback = 'https://stube.58lab.org/oauth/app-callback/photos';
const _tokenPath = '/oauth/token';
const _jwksPath = '/.well-known/jwks.json';
const _clientId = 'stube-app';
const _subject = 'stube:core:account:0190f000-0000-7000-8000-000000000001';

/// A browser that records the authorization URL and answers with a callback,
/// either fixed or built from the request so it can echo `state`.
class _FakeBrowser implements BrowserAuthenticator {
  _FakeBrowser();

  /// The callback to return, or null when the person closes the sheet.
  Uri? callback;

  /// Thrown instead of answering when set, as the plugin can on a failure.
  Object? failure;

  /// Builds the callback from the authorization request; wins over [callback]
  /// when set.
  Uri Function(Uri authorizationUrl)? respond;

  /// The authorization URL the client built.
  Uri? opened;

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    opened = authorizationUrl;
    final failure = this.failure;
    if (failure != null) {
      throw failure;
    }
    return respond?.call(authorizationUrl) ?? callback;
  }
}

/// A server answering the token endpoint and the JWKS.
class _FakeServer {
  _FakeServer({required this.signingKey});

  final JsonWebKey signingKey;
  final requests = <http.BaseRequest>[];

  /// The keys the JWKS answers with; tests may rotate them.
  late List<JsonWebKey> publishedKeys = [signingKey];
  Map<String, Object?> tokenResponse = const {};
  int tokenRequests = 0;

  /// The modules discovery lists now; discovery is unreachable while null.
  List<String>? servedModules;

  /// Answers discovery as it is, instead of from [servedModules].
  http.Response? discovery;

  http.Client get client => MockClient((request) async {
    requests.add(request);
    switch (request.url.path) {
      case _jwksPath:
        return _json({
          'keys': [for (final key in publishedKeys) key.toJson()],
        });
      case _tokenPath:
        tokenRequests++;
        return _json(tokenResponse);
      case '/.well-known/stube':
        if (discovery case final answer?) return answer;
        final served = servedModules;
        if (served == null) return http.Response('', 503);
        return _json({
          'name': 'Home',
          'version': '0.2.0',
          'public_url': _home,
          'modules': [
            for (final id in served) {'id': id, 'version': '0.1.0'},
          ],
        });
      default:
        throw StateError('unexpected request ${request.url}');
    }
  });

  http.Response _json(Object? body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}

Server _server() => Server(
  origin: Uri.parse(_home),
  info: ServerInfo.fromJson({
    'name': 'Home',
    'version': '0.1.0',
    'public_url': _home,
    'modules': [
      {'id': 'files', 'version': '0.1.0'},
      {'id': 'photos', 'version': '0.1.0'},
      {'id': 'music', 'version': '0.1.0'},
    ],
  }),
  metadata: OpenIdMetadata(
    issuer: Uri.parse(_issuer),
    authorizationEndpoint: Uri.parse('$_home/oauth/authorize'),
    tokenEndpoint: Uri.parse('$_home$_tokenPath'),
    jwksUri: Uri.parse('$_home$_jwksPath'),
  ),
  metadataExpiresAt: DateTime.utc(2027),
);

const _photosApp = OAuthApp(
  callbackPath: '/oauth/app-callback/photos',
  modules: ['files', 'photos'],
);

String _base64Url(List<int> bytes) =>
    base64UrlEncode(bytes).replaceAll('=', '');

Map<String, Object?> _claims({
  String issuer = _issuer,
  String audience = _clientId,
  String? nonce,
  DateTime? expiry,
}) => {
  'iss': issuer,
  'aud': audience,
  'sub': _subject,
  'sid': 'session-1',
  'exp':
      (expiry ?? DateTime.now().add(const Duration(minutes: 10)))
          .millisecondsSinceEpoch ~/
      1000,
  'nonce': ?nonce,
};

/// `header.payload`, the JWS signing input.
String _signingInput(
  Map<String, Object?> header,
  Map<String, Object?> payload,
) =>
    '${_base64Url(utf8.encode(jsonEncode(header)))}.'
    '${_base64Url(utf8.encode(jsonEncode(payload)))}';

/// A signed ID token, as the token endpoint would mint it.
String _idToken(
  JsonWebKey key, {
  String issuer = _issuer,
  String audience = _clientId,
  String? nonce,
  DateTime? expiry,
  Map<String, Object?> extraClaims = const {},
}) {
  final input = _signingInput(
    {'alg': 'RS256', 'typ': 'JWT', 'kid': key.keyId},
    {
      ..._claims(
        issuer: issuer,
        audience: audience,
        nonce: nonce,
        expiry: expiry,
      ),
      ...extraClaims,
    },
  );
  final signature = key.sign(utf8.encode(input), algorithm: 'RS256');
  return '$input.${_base64Url(signature)}';
}

/// An ID token with a header `alg` the client must refuse.
String _unsignedToken(String alg, Map<String, Object?> payload) =>
    '${_signingInput({'alg': alg}, payload)}.';

/// An HS256 token keyed with the server's public key, the classic confusion
/// attack against an RS256-only accept list.
String _hmacToken(JsonWebKey key, Map<String, Object?> payload) {
  final input = _signingInput({'alg': 'HS256'}, payload);
  final secret = utf8.encode(jsonEncode(key.toJson()));
  final mac = Hmac(sha256, secret).convert(utf8.encode(input));
  return '$input.${_base64Url(mac.bytes)}';
}

/// The access token's payload; the client only decodes it.
String _accessToken({String? household}) =>
    'e30.${_base64Url(utf8.encode(jsonEncode({'sub': _subject, 'sid': 'session-1', 'hh': ?household})))}.sig';

Map<String, Object?> _tokens(
  JsonWebKey key, {
  String? nonce,
  String? household,
}) => {
  'access_token': _accessToken(household: household ?? 'household-1'),
  'refresh_token': 'refresh-1',
  'id_token': _idToken(key, nonce: nonce),
  'token_type': 'Bearer',
  'expires_in': 3600,
  'scope': 'openid profile offline_access core:read core:write',
};

_Flow _flow({
  required JsonWebKey key,
  OAuthApp app = _photosApp,
  int seed = 7,
}) {
  final server = _FakeServer(signingKey: key);
  final browser = _FakeBrowser();
  final client = OAuthClient(
    server: _server(),
    app: app,
    browser: browser,
    httpClient: server.client,
    random: Random(seed),
  );
  return _Flow(server: server, browser: browser, client: client);
}

class _Flow {
  _Flow({required this.server, required this.browser, required this.client});

  final _FakeServer server;
  final _FakeBrowser browser;
  final OAuthClient client;

  /// Answers with a well-formed callback carrying `state` and `iss`.
  Uri callbackFor(
    Uri authorizationUrl, {
    String iss = _issuer,
    String code = 'code-1',
  }) {
    return Uri.parse(_callback).replace(
      queryParameters: {
        'code': code,
        'state': authorizationUrl.queryParameters['state']!,
        'iss': iss,
      },
    );
  }
}

void main() {
  late JsonWebKey key;

  setUpAll(() async {
    key = JsonWebKey.generate('RS256', keyBitLength: 2048);
  });

  test('authorize_url_has_s256_challenge_and_resource', () async {
    final flow = _flow(key: key);

    final result = await flow.client.signIn();

    expect(result, isA<SignInCancelled>());
    final url = flow.browser.opened!;
    expect(url.path, '/oauth/authorize');
    expect(url.queryParameters['response_type'], 'code');
    expect(url.queryParameters['client_id'], _clientId);
    expect(url.queryParameters['code_challenge_method'], 'S256');
    expect(
      url.queryParameters['code_challenge'],
      matches(RegExp(r'^[A-Za-z0-9_-]{43}$')),
      reason: 'a 32-byte S256 challenge, base64url without padding',
    );
    expect(
      url.queryParameters['state'],
      matches(RegExp(r'^[A-Za-z0-9_-]{22}$')),
      reason: '16 random bytes',
    );
    expect(
      url.queryParameters['nonce'],
      matches(RegExp(r'^[A-Za-z0-9_-]{22}$')),
      reason: '16 random bytes',
    );
    expect(
      url.queryParameters['resource'],
      '$_home/api',
      reason: 'the access token is bound to the API resource',
    );
  });

  test('scopes_include_enabled_module_scopes', () async {
    final flow = _flow(
      key: key,
      app: const OAuthApp(
        callbackPath: '/oauth/app-callback/general',
        modules: ['files', 'calendar'],
        refreshesModules: true,
      ),
    );

    await flow.client.signIn();

    final scope = flow.browser.opened!.queryParameters['scope']!.split(' ');
    expect(scope, containsAll(['openid', 'profile', 'offline_access']));
    expect(scope, containsAll(['core:read', 'core:write']));
    expect(scope, containsAll(['files:read', 'files:write']));
    expect(
      scope.where((s) => s.startsWith('calendar:')),
      isEmpty,
      reason: 'the calendar module is not enabled on this server',
    );
    expect(
      scope,
      isNot(contains('instance:admin')),
      reason: 'the apps never request instance administration',
    );
  });

  test('scopes_follow_the_modules_the_server_serves_now', () async {
    final flow = _flow(
      key: key,
      app: const OAuthApp(
        callbackPath: '/oauth/app-callback/general',
        modules: ['files', 'calendar'],
        refreshesModules: true,
      ),
    );
    flow.server.servedModules = ['files', 'calendar'];

    await flow.client.signIn();

    final scope = flow.browser.opened!.queryParameters['scope']!.split(' ');
    expect(scope, containsAll(['calendar:read', 'calendar:write']));
  });

  test('scopes_fall_back_to_the_saved_modules', () async {
    final flow = _flow(
      key: key,
      app: const OAuthApp(
        callbackPath: '/oauth/app-callback/general',
        modules: ['files', 'photos'],
        refreshesModules: true,
      ),
    );

    await flow.client.signIn();

    expect(
      flow.server.requests.map((r) => r.url.path),
      contains('/.well-known/stube'),
      reason: 'the current document was asked for',
    );
    final scope = flow.browser.opened!.queryParameters['scope']!.split(' ');
    expect(scope, containsAll(['files:read', 'photos:read']));
  });

  test('an_app_with_fixed_modules_reads_no_discovery_to_sign_in', () async {
    final flow = _flow(key: key);

    await flow.client.signIn();

    expect(
      flow.server.requests.where((r) => r.url.path == '/.well-known/stube'),
      isEmpty,
    );
  });

  final calendarDocument = jsonEncode({
    'name': 'Home',
    'version': '0.1.0',
    'modules': [
      {
        'id': 'calendar',
        'version': '0.1.0',
        'api': '/api/calendar/v1',
        'protocols': <String>[],
      },
    ],
    'links': <String, String>{},
  });

  for (final (name, answer) in [
    (
      'redirected',
      http.Response('', 302, headers: {'location': 'https://other.example'}),
    ),
    ('malformed', http.Response('[', 200)),
    ('oversized', http.Response(calendarDocument + ' ' * 300000, 200)),
  ]) {
    test('scopes_ignore_a_${name}_discovery_answer', () async {
      final flow = _flow(
        key: key,
        app: const OAuthApp(
          callbackPath: '/oauth/app-callback/general',
          modules: ['files', 'calendar'],
          refreshesModules: true,
        ),
      );
      flow.server.discovery = answer;

      await flow.client.signIn();

      final scope = flow.browser.opened!.queryParameters['scope']!.split(' ');
      expect(scope, contains('files:read'));
      expect(scope, isNot(contains('calendar:read')));
    });
  }

  test('an_abandoned_sign_in_never_opens_the_browser', () async {
    final flow = _flow(
      key: key,
      app: const OAuthApp(
        callbackPath: '/oauth/app-callback/general',
        modules: ['files'],
        refreshesModules: true,
      ),
    );

    // The person leaves while the current modules are being read.
    final result = await flow.client.signIn(
      isCurrent: () => flow.server.requests.every(
        (request) => request.url.path != '/.well-known/stube',
      ),
    );

    expect(result, isA<SignInCancelled>());
    expect(flow.browser.opened, isNull);
  });

  test('redirect_is_app_specific_claimed_path', () async {
    for (final (app, redirect) in [
      (_photosApp, _callback),
      (
        const OAuthApp(
          callbackPath: '/oauth/app-callback/general',
          modules: ['files'],
        ),
        'https://stube.58lab.org/oauth/app-callback/general',
      ),
    ]) {
      final flow = _flow(key: key, app: app);

      await flow.client.signIn();

      expect(
        flow.browser.opened!.queryParameters['redirect_uri'],
        redirect,
        reason: 'each app claims only its own callback path',
      );
    }
  });

  test('mismatched_state_makes_no_token_request', () async {
    final flow = _flow(key: key);
    flow.browser.callback = Uri.parse('$_callback?code=code-1&state=other');

    final result = await flow.client.signIn();

    expect(result, isA<SignInFailed>());
    expect((result as SignInFailed).problem, SignInProblem.stateMismatch);
    expect(result.message, 'Sign-in failed, try again');
    expect(flow.server.tokenRequests, 0);
  });

  test('missing_or_duplicate_state_makes_no_token_request', () async {
    for (final duplicate in [false, true]) {
      final flow = _flow(key: key);
      flow.browser.respond = (request) {
        final state = Uri.encodeQueryComponent(
          request.queryParameters['state']!,
        );
        final stateItems = duplicate ? 'state=$state&state=$state&' : '';
        return Uri.parse(
          '$_callback?code=code-1&${stateItems}iss=${Uri.encodeQueryComponent(_issuer)}',
        );
      };

      final result = await flow.client.signIn();

      expect((result as SignInFailed).problem, SignInProblem.stateMismatch);
      expect(flow.server.tokenRequests, 0);
    }
  });

  test('wrong_iss_makes_no_token_request', () async {
    for (final iss in ['https://other.example', '']) {
      final flow = _flow(key: key);
      flow.browser.respond = (url) => Uri.parse(_callback).replace(
        queryParameters: {
          'code': 'code-1',
          'state': url.queryParameters['state']!,
          if (iss.isNotEmpty) 'iss': iss,
        },
      );

      final result = await flow.client.signIn();

      expect(
        result,
        isA<SignInFailed>(),
        reason: 'iss ${iss.isEmpty ? 'absent' : iss}',
      );
      expect((result as SignInFailed).problem, SignInProblem.issuerMismatch);
      expect(flow.server.tokenRequests, 0);
    }
  });

  test('callback_on_another_path_is_refused', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (url) =>
        Uri.parse(_callback.replaceFirst('/photos', '/general')).replace(
          queryParameters: {
            'code': 'code-1',
            'state': url.queryParameters['state']!,
            'iss': _issuer,
          },
        );

    final result = await flow.client.signIn();

    expect(
      (result as SignInFailed).problem,
      SignInProblem.authorizationFailed,
      reason: 'the code went to the other app',
    );
    expect(flow.server.tokenRequests, 0);
  });

  test('callback_on_another_origin_is_refused', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (request) => Uri(
      scheme: 'https',
      host: 'other.example.org',
      path: '/oauth/app-callback/photos',
      queryParameters: {
        'code': 'code-1',
        'state': request.queryParameters['state']!,
        'iss': _issuer,
      },
    );

    final result = await flow.client.signIn();

    expect((result as SignInFailed).problem, SignInProblem.authorizationFailed);
    expect(flow.server.tokenRequests, 0);
  });

  test('callback_on_another_port_is_refused_before_token_exchange', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (request) =>
        flow.callbackFor(request).replace(port: 8443);

    final result = await flow.client.signIn();

    expect((result as SignInFailed).problem, SignInProblem.authorizationFailed);
    expect(flow.server.tokenRequests, 0);
  });

  test('explicit_https_default_port_matches_implicit_redirect_port', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (request) {
      flow.server.tokenResponse = _tokens(
        key,
        nonce: request.queryParameters['nonce'],
      );
      return flow.callbackFor(request).replace(port: 443);
    };

    final result = await flow.client.signIn();

    expect(result, isA<SignInSucceeded>());
    expect(flow.server.tokenRequests, 1);
  });

  test('id_token_with_wrong_nonce_is_rejected', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (url) {
      flow.server.tokenResponse = _tokens(key, nonce: 'not-the-nonce');
      return flow.callbackFor(url);
    };

    final result = await flow.client.signIn();

    expect(result, isA<SignInFailed>());
    expect((result as SignInFailed).problem, SignInProblem.invalidIdToken);
    expect(flow.server.tokenRequests, 1, reason: 'the code was exchanged');

    // The same flow with the nonce the client sent succeeds.
    final good = _flow(key: key);
    good.browser.respond = (url) {
      good.server.tokenResponse = _tokens(
        key,
        nonce: good.browser.opened!.queryParameters['nonce'],
      );
      return good.callbackFor(url);
    };
    expect(await good.client.signIn(), isA<SignInSucceeded>());
  });

  test('foreign_or_malformed_id_tokens_are_rejected', () async {
    final cases = <String, String Function(String nonce)>{
      'alg none': (nonce) => _unsignedToken('none', _claims(nonce: nonce)),
      'hmac with the public key': (nonce) =>
          _hmacToken(key, _claims(nonce: nonce)),
      'tampered signature': (nonce) {
        final token = _idToken(key, nonce: nonce);
        final parts = token.split('.');
        final first = parts[2][0];
        parts[2] = '${first == 'A' ? 'B' : 'A'}${parts[2].substring(1)}';
        return parts.join('.');
      },
      'wrong audience': (nonce) =>
          _idToken(key, nonce: nonce, audience: 'another-client'),
      'wrong issuer': (nonce) =>
          _idToken(key, nonce: nonce, issuer: 'https://other.example'),
      'expired': (nonce) => _idToken(
        key,
        nonce: nonce,
        expiry: DateTime.now().subtract(const Duration(minutes: 1)),
      ),
    };

    for (final entry in cases.entries) {
      final flow = _flow(key: key);
      flow.browser.respond = (url) {
        flow.server.tokenResponse = _tokens(
          key,
          nonce: url.queryParameters['nonce'],
        );
        flow.server.tokenResponse['id_token'] = entry.value(
          url.queryParameters['nonce']!,
        );
        return flow.callbackFor(url);
      };

      final result = await flow.client.signIn();

      expect(result, isA<SignInFailed>(), reason: entry.key);
      expect(
        (result as SignInFailed).problem,
        SignInProblem.invalidIdToken,
        reason: entry.key,
      );
    }
  });

  test('browser_failure_is_a_failed_sign_in', () async {
    final flow = _flow(key: key);
    flow.browser.failure = Exception('the sheet died');

    final result = await flow.client.signIn();

    expect(result, isA<SignInFailed>());
    expect((result as SignInFailed).problem, SignInProblem.authorizationFailed);
    expect(flow.server.tokenRequests, 0);
  });

  test('non_string_profile_claims_are_ignored', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (url) {
      flow.server.tokenResponse = _tokens(
        key,
        nonce: url.queryParameters['nonce'],
      );
      flow.server.tokenResponse['id_token'] = _idToken(
        key,
        nonce: url.queryParameters['nonce'],
        extraClaims: {'name': 42, 'email': <String>[]},
      );
      return flow.callbackFor(url);
    };

    final result = await flow.client.signIn();

    expect(result, isA<SignInSucceeded>());
    expect((result as SignInSucceeded).account.name, isNull);
    expect(result.account.email, isNull);
  });

  test('a_key_set_fetched_before_rotation_is_refreshed', () async {
    final next = JsonWebKey.generate('RS256', keyBitLength: 2048);
    final flow = _flow(key: key);
    flow.server.publishedKeys = [key];
    flow.browser.respond = (url) {
      flow.server.tokenResponse = _tokens(
        key,
        nonce: url.queryParameters['nonce'],
      );
      // First sign-in verifies against the cached set.
      return flow.callbackFor(url);
    };
    expect(await flow.client.signIn(), isA<SignInSucceeded>());

    // The server starts signing with the next key and publishes it.
    flow.server.publishedKeys = [key, next];
    flow.server.tokenResponse['id_token'] = _idToken(
      next,
      nonce: 'irrelevant-until-the-callback',
    );
    flow.browser.respond = (url) {
      flow.server.tokenResponse['id_token'] = _idToken(
        next,
        nonce: url.queryParameters['nonce'],
      );
      return flow.callbackFor(url);
    };

    expect(
      await flow.client.signIn(),
      isA<SignInSucceeded>(),
      reason: 'a `kid` the cached set does not know triggers one refetch',
    );
  });

  test('access_denied_stores_nothing', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (url) => Uri.parse(_callback).replace(
      queryParameters: {
        'error': 'access_denied',
        'state': url.queryParameters['state']!,
        'iss': _issuer,
      },
    );

    final result = await flow.client.signIn();

    expect(result, isA<SignInFailed>());
    expect((result as SignInFailed).problem, SignInProblem.accessDenied);
    expect(result.message, 'Sign-in was not allowed');
    expect(flow.server.tokenRequests, 0);
  });

  test('cancel_returns_without_error', () async {
    final flow = _flow(key: key);

    final result = await flow.client.signIn();

    expect(result, isA<SignInCancelled>());
    expect(flow.server.tokenRequests, 0);
  });

  test('sign_in_returns_tokens_and_household', () async {
    final flow = _flow(key: key);
    flow.browser.respond = (url) {
      flow.server.tokenResponse = _tokens(
        key,
        nonce: url.queryParameters['nonce'],
      );
      return flow.callbackFor(url);
    };

    final result = await flow.client.signIn();

    expect(result, isA<SignInSucceeded>());
    final signedIn = result as SignInSucceeded;
    expect(signedIn.tokens.accessToken, isNotEmpty);
    expect(signedIn.tokens.refreshToken, 'refresh-1');
    expect(signedIn.tokens.scopes, contains('core:read'));
    expect(signedIn.account.subject, _subject);
    expect(
      signedIn.account.household,
      'household-1',
      reason: 'decoded from the access token, not verified',
    );

    // The verifier sent to the token endpoint hashes to the challenge the
    // authorize request carried.
    final request = flow.server.requests.singleWhere(
      (request) => request.url.path == _tokenPath,
    ) as http.Request;
    final body = Uri.splitQueryString(request.body);
    expect(body['grant_type'], 'authorization_code');
    expect(body['code'], 'code-1');
    expect(body['redirect_uri'], _callback);
    expect(body['client_id'], _clientId);
    final verifier = body['code_verifier']!;
    expect(
      _base64Url(sha256.convert(utf8.encode(verifier)).bytes),
      flow.browser.opened!.queryParameters['code_challenge'],
    );
  });
}
