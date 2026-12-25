import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _key = 'stube.refresh.account-1';
const _exchange = 'urn:ietf:params:oauth:grant-type:token-exchange';
const _refreshType = 'urn:ietf:params:oauth:token-type:refresh_token';

class _RecordingStore implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// The token endpoint: answers a refresh with [household] in the access token
/// and the exchange with the requested one, unless the household is refused.
class _TokenServer {
  _TokenServer._(this._server);

  final HttpServer _server;
  final forms = <Map<String, String>>[];

  /// Households the account is not a member of.
  Set<String> notAMember = const {};

  /// The error every request gets: `invalid_grant` is a revoked family's.
  String? refusal;

  /// Leave `access_token` out of a successful answer.
  bool omitAccessToken = false;

  static Future<_TokenServer> start() async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final tokenServer = _TokenServer._(server);
    var issued = 0;
    unawaited(() async {
      await for (final request in server) {
        final form = Uri.splitQueryString(
          await utf8.decoder.bind(request).join(),
        );
        tokenServer.forms.add(form);
        issued++;
        if (tokenServer.refusal case final error?) {
          request.response.statusCode = 400;
          request.response.headers.contentType = ContentType.json;
          request.response.write(jsonEncode({'error': error}));
          await request.response.close();
          continue;
        }
        if (tokenServer.notAMember.contains(form['household'])) {
          request.response.statusCode = 400;
          request.response.headers.contentType = ContentType.json;
          request.response.write(jsonEncode({'error': 'invalid_target'}));
          await request.response.close();
          continue;
        }
        final household = form['household'] ?? 'stube:core:household:0190a';
        request.response.headers.contentType = ContentType.json;
        request.response.write(
          jsonEncode({
            if (!tokenServer.omitAccessToken)
              'access_token': _accessToken(household),
            'refresh_token': 'refresh-$issued',
            'expires_in': 3600,
            'token_type': 'Bearer',
          }),
        );
        await request.response.close();
      }
    }());
    return tokenServer;
  }

  Uri get tokenEndpoint => Uri.parse('http://127.0.0.1:${_server.port}/token');

  Future<void> close() => _server.close(force: true);
}

/// An access token whose payload carries `hh`; the client only decodes it.
String _accessToken(String household) =>
    'e30.${base64Url.encode(utf8.encode(jsonEncode({'hh': household}))).replaceAll('=', '')}.sig';

void main() {
  late Directory temp;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-switch-test');
  });

  tearDown(() async {
    await temp.delete(recursive: true);
  });

  test('switch_exchanges_refresh_token_with_household', () async {
    final server = await _TokenServer.start();
    addTearDown(server.close);
    final store = _RecordingStore()..values[_key] = 'refresh-0';
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(
      await manager.switchHousehold('stube:core:household:0190b'),
      HouseholdSwitch.switched,
    );

    final form = server.forms.single;
    expect(form['grant_type'], _exchange);
    expect(form['subject_token'], 'refresh-0');
    expect(form['subject_token_type'], _refreshType);
    expect(form['household'], 'stube:core:household:0190b');
    expect(form['client_id'], 'stube-app');
    expect(
      store.values[_key],
      'refresh-1',
      reason: 'the exchange rotates the refresh token',
    );
    expect(manager.household, 'stube:core:household:0190b');
  });

  test('switch_to_left_household_keeps_current', () async {
    final server = await _TokenServer.start();
    addTearDown(server.close);
    final store = _RecordingStore()..values[_key] = 'refresh-0';
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );
    await manager.refresh();
    expect(manager.household, 'stube:core:household:0190a');
    final stored = store.values[_key];
    server.notAMember = {'stube:core:household:0190c'};

    expect(
      await manager.switchHousehold('stube:core:household:0190c'),
      HouseholdSwitch.notAMember,
    );

    expect(
      manager.household,
      'stube:core:household:0190a',
      reason: 'the current household stays active',
    );
    expect(
      store.values[_key],
      stored,
      reason: 'a refused switch spends nothing',
    );
    expect(manager.accessToken, isNotNull);
  });

  for (final (name, error, outcome) in [
    (
      'a_switch_that_needs_a_sign_in_keeps_the_stored_token',
      'login_required',
      HouseholdSwitch.signInRequired,
    ),
    (
      'an_unknown_exchange_error_keeps_the_stored_token',
      'something_new',
      HouseholdSwitch.failed,
    ),
  ]) {
    test(name, () async {
      final server = await _TokenServer.start();
      addTearDown(server.close);
      final store = _RecordingStore()..values[_key] = 'refresh-0';
      var signedOut = 0;
      final manager = TokenManager(
        secrets: store,
        accountKey: 'account-1',
        tokenEndpoint: server.tokenEndpoint,
        clientId: 'stube-app',
        lockDirectory: temp,
        onSignedOut: () => signedOut++,
      );
      await manager.refresh();
      server.refusal = error;

      expect(
        await manager.switchHousehold('stube:core:household:0190b'),
        outcome,
      );

      expect(store.values[_key], 'refresh-1');
      expect(manager.household, 'stube:core:household:0190a');
      expect(manager.accessToken, isNotNull);
      expect(signedOut, 0);
    });
  }

  test('a_revoked_family_during_a_switch_signs_out', () async {
    final server = await _TokenServer.start();
    addTearDown(server.close);
    server.refusal = 'invalid_grant';
    final store = _RecordingStore()..values[_key] = 'refresh-0';
    var signedOut = 0;
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
      onSignedOut: () => signedOut++,
    );

    expect(
      await manager.switchHousehold('stube:core:household:0190b'),
      HouseholdSwitch.failed,
    );

    expect(store.values, isEmpty, reason: 'the dead token is deleted');
    expect(signedOut, 1);
    expect(manager.household, isNull);
  });

  test('a_switch_reply_without_an_access_token_claims_no_household', () async {
    final server = await _TokenServer.start();
    addTearDown(server.close);
    server.omitAccessToken = true;
    final store = _RecordingStore()..values[_key] = 'refresh-0';
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(
      await manager.switchHousehold('stube:core:household:0190b'),
      HouseholdSwitch.failed,
    );

    expect(
      store.values[_key],
      'refresh-1',
      reason: 'the server already spent the old token',
    );
    expect(
      manager.household,
      isNull,
      reason: 'the next refresh learns the household from the token',
    );
  });

  test('caches_are_isolated_per_household', () {
    final home = HouseholdScope(
      server: Uri.parse('https://home.example.org'),
      account: 'stube:core:account:0190',
      household: 'stube:core:household:home',
    );
    final cabin = HouseholdScope(
      server: Uri.parse('https://home.example.org'),
      account: 'stube:core:account:0190',
      household: 'stube:core:household:cabin',
    );

    expect(
      home.cacheKey,
      isNot(cabin.cacheKey),
      reason: 'switching never mixes the caches of two households',
    );
    expect(home.cacheKey, isNot(contains('/')));
    final same = HouseholdScope(
      server: home.server,
      account: home.account,
      household: home.household,
    );
    expect(home, same);
    expect(home.hashCode, same.hashCode);
    expect(home, isNot(cabin));
    expect(home.toString(), contains('stube:core:household:home'));
  });
}
