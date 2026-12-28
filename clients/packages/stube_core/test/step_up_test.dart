import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _home = 'https://home.example.org';
const _alex = 'stube:core:account:alex';
const _sam = 'stube:core:account:sam';
const _flat = 'stube:core:household:flat';
const _cabin = 'stube:core:household:cabin';
const _app = OAuthApp(
  redirect: 'dev.stube.general.auth:/oauth/callback',
  modules: [],
);

String _segment(Object json) =>
    base64Url.encode(utf8.encode(jsonEncode(json))).replaceAll('=', '');

String _access(String account, String household, String sid) =>
    'e30.${_segment({'sub': account, 'hh': household, 'sid': sid})}.sig';

class _Secrets implements SecretStore {
  final values = <String, String>{};
  bool failWrites = false;

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async {
    if (failWrites) throw StateError('keystore unavailable');
    values[key] = value;
  }

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// The server and its browser page, for whoever signs in there.
class _Server implements BrowserAuthenticator {
  _Server(this.key);

  final JsonWebKey key;
  String account = _alex;
  String household = _flat;
  String idTokenNonce = '';

  /// The callback's extra parameters; null closes the browser.
  Map<String, String>? answer = {'code': 'code-1'};
  void Function()? whileOpen;
  int lostExchanges = 0;

  /// Exchanges the server applied, but a proxy answered with this status or nothing.
  int unansweredExchanges = 0;
  int? proxyStatus;
  bool codeUsed = false;
  bool revocationDown = false;
  bool keysStall = false;

  final opened = <Uri>[];
  final exchanges = <Map<String, String>>[];
  final revoked = <String>[];
  int refreshes = 0;

  @override
  Future<Uri?> authenticate(Uri request) async {
    opened.add(request);
    idTokenNonce = request.queryParameters['nonce']!;
    whileOpen?.call();
    final answer = this.answer;
    if (answer == null) return null;
    return Uri.parse(request.queryParameters['redirect_uri']!).replace(
      queryParameters: {
        'state': request.queryParameters['state']!,
        'iss': _home,
        ...answer,
      },
    );
  }

  http.Client get client => MockClient((request) async {
    switch (request.url.path) {
      case '/jwks':
        if (keysStall) return Completer<http.Response>().future;
        return _json({
          'keys': [key.toJson()],
        });
      case '/revoke':
        if (revocationDown) throw http.ClientException('offline');
        revoked.add(request.bodyFields['token']!);
        return http.Response('', 200);
      case '/token':
        if (request.bodyFields['grant_type'] == 'refresh_token') {
          refreshes++;
          return _json({
            'access_token': _access(_alex, _flat, 'session-1'),
            'refresh_token': 'rotated-$refreshes',
            'expires_in': 900,
          });
        }
        exchanges.add(request.bodyFields);
        if (lostExchanges > 0) {
          lostExchanges--;
          throw http.ClientException('lost reply');
        }
        if (unansweredExchanges > 0) {
          unansweredExchanges--;
          codeUsed = true;
          final status = proxyStatus;
          return status == null
              ? Completer<http.Response>().future
              : http.Response('bad gateway', status);
        }
        if (codeUsed) {
          return http.Response('{"error":"invalid_grant"}', 400);
        }
        return _json(_tokens());
    }
    throw StateError('unexpected ${request.url.path}');
  });

  Map<String, Object?> _tokens() {
    final expiry = DateTime.now().add(const Duration(minutes: 10));
    final input =
        '${_segment({'alg': 'RS256', 'typ': 'JWT', 'kid': key.keyId})}.'
        '${_segment({'iss': _home, 'aud': appClientId, 'sub': account, 'sid': 'fresh', 'nonce': idTokenNonce, 'exp': expiry.millisecondsSinceEpoch ~/ 1000})}';
    final signature = base64Url
        .encode(key.sign(utf8.encode(input), algorithm: 'RS256'))
        .replaceAll('=', '');
    return {
      'access_token': _access(account, household, 'fresh'),
      'refresh_token': 'fresh-refresh',
      'id_token': '$input.$signature',
      'expires_in': 900,
    };
  }

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}

void main() {
  late JsonWebKey key;
  late Directory base;
  late _Secrets secrets;
  late _Server server;
  late AccountSessions sessions;
  late AccountSession session;
  final used = <String>[];

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  Server at({Uri? revocation}) => Server(
    origin: Uri.parse(_home),
    info: ServerInfo(name: 'Home', version: '0.1.0', modules: {}),
    metadata: OpenIdMetadata(
      issuer: Uri.parse(_home),
      authorizationEndpoint: Uri.parse('$_home/authorize'),
      tokenEndpoint: Uri.parse('$_home/token'),
      jwksUri: Uri.parse('$_home/jwks'),
      revocationEndpoint: revocation,
    ),
  );

  Future<AccountSession> signIn(Server at) async {
    final adopted = await sessions.adopt(
      at,
      SignInSucceeded(
        tokens: TokenSet(
          accessToken: _access(_alex, _flat, 'session-1'),
          refreshToken: 'current-refresh',
          expiresAt: DateTime.now().add(const Duration(minutes: 15)),
          scopes: const ['core:write'],
        ),
        account: const SignedInAccount(
          subject: _alex,
          sessionId: 'session-1',
          household: _flat,
        ),
      ),
    );
    return (adopted as SessionAdopted).session;
  }

  setUp(() async {
    base = await Directory.systemTemp.createTemp('stube-step-up');
    secrets = _Secrets();
    server = _Server(key);
    used.clear();
    sessions = AccountSessions(
      base: base,
      secrets: secrets,
      hooks: const AccountSignOutHooks.none(),
      httpClient: server.client,
    );
    session = await signIn(at(revocation: Uri.parse('$_home/revoke')));
  });

  tearDown(() => base.delete(recursive: true));

  StepUp stepUp() => sessions.stepUp(session, app: _app, browser: server);

  Future<String> run({bool Function()? isCurrent}) => stepUp().run(
    household: _flat,
    isCurrent: isCurrent ?? () => true,
    action: (token) async {
      used.add(token);
      return 'done';
    },
  );

  Matcher stopped(StepUpProblem problem) =>
      throwsA(isA<StepUpStopped>().having((e) => e.problem, 'why', problem));

  /// The session the app had before is exactly as it was, and nothing else is kept.
  void expectOnlyCurrentSession() {
    expect(secrets.values.values, ['current-refresh']);
    expect(server.revoked, isNot(contains('current-refresh')));
    expect(session.tokens.accessToken, _access(_alex, _flat, 'session-1'));
  }

  test('asks_for_a_fresh_sign_in_uses_it_once_and_revokes_it', () async {
    expect(await run(), 'done');

    final query = server.opened.single.queryParameters;
    expect(query['max_age'], '0');
    expect(query['household'], _flat);
    expect(query['code_challenge_method'], 'S256');
    expect(server.exchanges.single['code_verifier'], isNotEmpty);
    expect(used, [_access(_alex, _flat, 'fresh')]);
    expect(server.revoked, ['fresh-refresh']);
    expectOnlyCurrentSession();
  });

  test('cancelled_sign_in_requests_no_token', () async {
    server.answer = null;
    await expectLater(run(), stopped(StepUpProblem.cancelled));
    expect(server.exchanges, isEmpty);
    expect(used, isEmpty);
    expectOnlyCurrentSession();
  });

  test('denied_sign_in_requests_no_token', () async {
    server.answer = {'error': 'access_denied'};
    await expectLater(run(), stopped(StepUpProblem.denied));
    expect(server.exchanges, isEmpty);
    expect(used, isEmpty);
  });

  test('forged_state_requests_no_token', () async {
    server.answer = {'code': 'code-1', 'state': 'forged'};
    await expectLater(run(), stopped(StepUpProblem.failed));
    expect(server.exchanges, isEmpty);
    expect(used, isEmpty);
  });

  test('another_account_is_revoked_and_never_used', () async {
    server.account = _sam;
    await expectLater(run(), stopped(StepUpProblem.otherAccount));
    expect(used, isEmpty);
    expect(server.revoked, ['fresh-refresh']);
    expectOnlyCurrentSession();
  });

  test('another_household_is_revoked_and_never_used', () async {
    server.household = _cabin;
    await expectLater(run(), stopped(StepUpProblem.otherHousehold));
    expect(used, isEmpty);
    expect(server.revoked, ['fresh-refresh']);
    expectOnlyCurrentSession();
  });

  test('a_change_while_the_browser_is_open_redeems_nothing', () async {
    var current = true;
    server.whileOpen = () => current = false;
    await expectLater(
      run(isCurrent: () => current),
      stopped(StepUpProblem.abandoned),
    );
    expect(server.exchanges, isEmpty);
    expect(used, isEmpty);
  });

  test('an_invalid_id_token_is_revoked_too', () async {
    server.whileOpen = () => server.idTokenNonce = 'other';
    await expectLater(run(), stopped(StepUpProblem.failed));
    expect(used, isEmpty);
    expect(server.revoked, ['fresh-refresh']);
    expectOnlyCurrentSession();
  });

  test('a_failing_action_still_ends_the_fresh_sign_in', () async {
    await expectLater(
      stepUp().run<void>(
        household: _flat,
        isCurrent: () => true,
        action: (_) => throw http.ClientException('lost reply'),
      ),
      throwsA(isA<http.ClientException>()),
    );
    expect(server.revoked, ['fresh-refresh']);
    expectOnlyCurrentSession();
  });

  test('a_lost_exchange_reply_replays_the_code_once', () async {
    server.lostExchanges = 1;
    expect(await run(), 'done');
    expect(server.exchanges, hasLength(2));
    expect(server.exchanges.first, server.exchanges.last);

    server.lostExchanges = 2;
    await expectLater(run(), stopped(StepUpProblem.failed));
    expect(server.exchanges, hasLength(4));
    expect(used, hasLength(1));
  });

  test('a_leftover_is_revoked_after_a_restart_and_is_no_session', () async {
    server.revocationDown = true;
    expect(await run(), 'done');
    expect(secrets.values.values, contains('fresh-refresh'));

    // The next start: new objects over the same storage.
    final next = AccountSessions(
      base: base,
      secrets: secrets,
      hooks: const AccountSignOutHooks.none(),
      httpClient: server.client,
    );
    final restored = await next.restore([session.server]);
    expect(restored.sessions, hasLength(1));
    final again = next.stepUp(
      restored.sessions.single,
      app: _app,
      browser: server,
    );
    expect(await again.endLeftover(), isFalse);
    server.revocationDown = false;
    expect(await again.endLeftover(), isTrue);
    expect(server.revoked, ['fresh-refresh']);
    expectOnlyCurrentSession();
  });

  test('a_leftover_that_cannot_be_revoked_opens_no_browser', () async {
    server.revocationDown = true;
    await run();
    await expectLater(run(), stopped(StepUpProblem.failed));
    expect(server.opened, hasLength(1));
    expect(used, hasLength(1));
  });

  test('a_keystore_that_cannot_store_stops_and_revokes', () async {
    secrets.failWrites = true;
    await expectLater(run(), stopped(StepUpProblem.failed));
    expect(used, isEmpty);
    expect(server.revoked, ['fresh-refresh']);
  });

  test('without_a_trusted_revocation_endpoint_nothing_starts', () async {
    for (final endpoint in [null, Uri.parse('https://other.example/revoke')]) {
      session = await signIn(at(revocation: endpoint));
      await expectLater(run(), stopped(StepUpProblem.failed));
    }
    expect(server.opened, isEmpty);
  });

  test('a_proxy_error_on_the_exchange_replays_the_code_once', () async {
    for (final status in [500, 502, 504]) {
      server
        ..proxyStatus = status
        ..codeUsed = false
        ..unansweredExchanges = 1
        ..exchanges.clear();
      await expectLater(run(), stopped(StepUpProblem.failed));
      expect(server.exchanges, hasLength(2), reason: '$status');
      expect(server.exchanges.first, server.exchanges.last);
      server
        ..unansweredExchanges = 2
        ..exchanges.clear();
      await expectLater(run(), stopped(StepUpProblem.failed));
      expect(server.exchanges, hasLength(2), reason: 'never a third');
    }
    expect(used, isEmpty);
    expectOnlyCurrentSession();
  });

  test('an_ordinary_sign_in_sends_the_code_once', () async {
    server
      ..proxyStatus = 502
      ..unansweredExchanges = 1;
    final result = await OAuthClient(
      server: session.server,
      app: _app,
      browser: server,
      httpClient: server.client,
    ).signIn();
    expect(result, isA<SignInFailed>());
    expect(server.exchanges, hasLength(1));
  });

  test('a_stalled_exchange_ends_and_replays_the_code_once', () async {
    server.unansweredExchanges = 1;
    final result = await OAuthClient(
      server: session.server,
      app: _app,
      browser: server,
      httpClient: server.client,
      freshReplyTimeout: const Duration(milliseconds: 20),
    ).signIn(freshFor: _flat).timeout(const Duration(seconds: 5));
    expect(result, isA<SignInFailed>());
    expect(server.exchanges, hasLength(2));
  });

  test('stalled_signing_keys_end_and_the_sign_in_is_still_reported', () async {
    server.keysStall = true;
    final issued = <String>[];
    final result =
        await OAuthClient(
              server: session.server,
              app: _app,
              browser: server,
              httpClient: server.client,
              freshReplyTimeout: const Duration(milliseconds: 20),
            )
            .signIn(
              freshFor: _flat,
              onIssued: (token) async => issued.add(token),
            )
            .timeout(const Duration(seconds: 5));
    expect(result, isA<SignInFailed>());
    expect(issued, ['fresh-refresh'], reason: 'so the caller can revoke it');
  });

  test('signing_out_ends_the_leftover_of_that_server', () async {
    server.revocationDown = true;
    await run();
    secrets.values['stube.step-up.https://other.example'] = 'other-leftover';
    server.revocationDown = false;

    expect(await sessions.signOut(session), isA<AccountSignedOut>());
    expect(
      server.revoked,
      unorderedEquals(['fresh-refresh', 'current-refresh']),
    );
    expect(secrets.values.values, ['other-leftover']);
  });

  test('a_leftover_survives_an_offline_sign_out_until_a_later_start', () async {
    server.revocationDown = true;
    await run();
    expect(await sessions.signOut(session), isA<AccountSignedOut>());
    expect(secrets.values.values, ['fresh-refresh']);

    final next = AccountSessions(
      base: base,
      secrets: secrets,
      hooks: const AccountSignOutHooks.none(),
      httpClient: server.client,
    );
    await next.endStepUpLeftovers([session.server]);
    expect(secrets.values.values, ['fresh-refresh'], reason: 'still offline');
    server.revocationDown = false;
    // The account is gone and another server was added since.
    final other = Server(
      origin: Uri.parse('https://other.example'),
      info: session.server.info,
    );
    await next.endStepUpLeftovers([other, session.server]);
    expect(server.revoked, ['fresh-refresh']);
    expect(secrets.values, isEmpty);
  });

  test('running_work_refreshes_its_own_session_meanwhile', () async {
    Future<String?>? refreshed;
    server.whileOpen = () => refreshed = session.tokens.refresh();
    expect(await run(), 'done');
    expect(await refreshed, isNotNull);
    expect(await session.tokens.refresh(), isNotNull);
    expect(secrets.values.values, ['rotated-2']);
    expect(server.revoked, ['fresh-refresh']);
  });
}
