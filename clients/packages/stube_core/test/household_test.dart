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
        if (tokenServer.notAMember.contains(form['household'])) {
          request.response.statusCode = 400;
          request.response.headers.contentType = ContentType.json;
          request.response.write(jsonEncode({'error': 'invalid_target'}));
          await request.response.close();
          continue;
        }
        final household = form['household'] ?? 'household-a';
        request.response.headers.contentType = ContentType.json;
        request.response.write(
          jsonEncode({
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
      await manager.switchHousehold('household-b'),
      HouseholdSwitch.switched,
    );

    final form = server.forms.single;
    expect(form['grant_type'], _exchange);
    expect(form['subject_token'], 'refresh-0');
    expect(form['subject_token_type'], _refreshType);
    expect(form['household'], 'household-b');
    expect(form['client_id'], 'stube-app');
    expect(
      store.values[_key],
      'refresh-1',
      reason: 'the exchange rotates the refresh token',
    );
    expect(manager.household, 'household-b');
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
    expect(manager.household, 'household-a');
    final stored = store.values[_key];
    server.notAMember = {'household-gone'};

    expect(
      await manager.switchHousehold('household-gone'),
      HouseholdSwitch.notAMember,
    );

    expect(
      manager.household,
      'household-a',
      reason: 'the current household stays active',
    );
    expect(
      store.values[_key],
      stored,
      reason: 'a refused switch spends nothing',
    );
    expect(manager.accessToken, isNotNull);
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
