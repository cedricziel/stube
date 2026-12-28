import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _alex = 'stube:core:account:alex';
const _home = 'stube:core:household:home';
const _cabin = 'stube:core:household:cabin';

String _token(String household) =>
    'e30.${base64Url.encode(utf8.encode(jsonEncode({'sub': _alex, 'hh': household}))).replaceAll('=', '')}.sig';

Map<String, Object?> _row(
  String id,
  String app, {
  String household = _home,
  String? used,
}) => {
  'id': id,
  'name': 'Phone $id',
  'household_id': household,
  'scopes': ['$app:read', '$app:write'],
  'created_at': '2026-11-02T08:00:00Z',
  'last_used_at': used,
};

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/json'},
);

http.Response _problem(int status, String type) => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:$type',
    'title': type,
    'status': status,
  }),
  status,
  headers: {'content-type': 'application/problem+json'},
);

void main() {
  late Directory temp;
  late AccountSession session;
  late List<http.Request> requests;
  var current = true;
  var ended = 0;

  setUp(() async {
    current = true;
    ended = 0;
    requests = [];
    temp = await Directory.systemTemp.createTemp('app-passwords');
    final origin = Uri.parse('https://home.example.test');
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: _alex,
      server: origin,
      tokenEndpoint: origin.resolve('/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: _token(_home),
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: _alex,
        sessionId: 'session-1',
        household: _home,
      ),
      server: origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: _alex,
        sessionId: 'session-1',
      ),
      server: Server(
        origin: origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  });

  tearDown(() => temp.delete(recursive: true));

  AppPasswordsClient client(
    String app, {
    String household = _home,
    http.Response Function(http.Request request)? answer,
  }) => AppPasswordsClient(
    session: session,
    household: household,
    app: app,
    httpClient: MockClient((request) async {
      requests.add(request);
      return switch ((request.method, request.url.path)) {
        ('GET', '/.well-known/stube') => _json({
          'name': 'stube',
          'version': '1',
          'public_url': 'https://home.example/',
          'modules': [
            for (final (id, protocol) in [
              ('calendar', 'caldav'),
              ('contacts', 'carddav'),
              ('music', 'subsonic'),
            ])
              {
                'id': id,
                'version': '1',
                'api': '/api/$id/v1',
                'protocols': [protocol],
              },
          ],
        }),
        ('GET', '/api/v1/me') => _json({'username': 'ada'}),
        ('GET', '/api/v1/me/app-passwords') => _json({
          'items': [
            _row('1', 'contacts', used: '2026-12-20T09:30:00Z')
              ..['scopes'] = ['contacts:read', 'music:read', 'music:write'],
            _row('2', 'music'),
            _row('3', 'contacts', household: _cabin),
          ],
          'next_cursor': null,
        }),
        _ => answer!(request),
      };
    }),
    isCurrent: () => current,
    onAuthenticationFailure: (_) async => ended++,
  );

  test('reads the values a phone asks for and only its own phones', () async {
    final setup = await client('contacts').read();
    expect(setup.account, 'CardDAV');
    expect(setup.address, 'https://home.example/dav/contacts/');
    expect(setup.username, 'ada');
    expect(setup.phones.map((p) => p.id), ['1']);
    expect(setup.phones.single.lastUsedAt, DateTime.utc(2026, 12, 20, 9, 30));

    final calendar = await client('calendar').read();
    expect(calendar.account, 'CalDAV');
    expect(calendar.address, 'https://home.example/dav/calendar/');
    expect(calendar.phones, isEmpty);
    await expectLater(client('music').read(), throwsFormatException);
  });

  test('names the other apps a password opens', () async {
    final phones = await client('contacts').list();
    expect(phones.single.otherApps, ['music']);
  });

  test('creates for one app, with the key and token it is given', () async {
    final asked = client(
      'calendar',
      answer: (_) => _json({'password': 'stube_app_secret'}, 201),
    );
    expect(await asked.create('Kitchen', key: 'k1'), 'stube_app_secret');
    expect(
      await asked.steppedUp('fresh').create('Kitchen', key: 'k2'),
      'stube_app_secret',
    );
    expect(jsonDecode(requests.first.body), {
      'name': 'Kitchen',
      'scopes': ['calendar:read', 'calendar:write'],
    });
    expect(requests.map((r) => r.headers['idempotency-key']), ['"k1"', '"k2"']);
    expect(requests.last.headers['authorization'], 'Bearer fresh');
  });

  test('finds what a device can sync and what a setup replaces', () async {
    final setup = await client(
      'calendar',
      answer: (_) => _json({
        'items': [
          for (final (id, on, protocol) in [
            ('calendar', true, 'caldav'),
            ('contacts', true, 'carddav'),
            ('music', true, 'subsonic'),
            ('old', false, 'caldav'),
          ])
            {
              'id': id,
              'enabled': on,
              'protocols': [protocol],
            },
        ],
      }),
    ).readDeviceSetup();
    expect(setup.apps, ['calendar', 'contacts']);
    expect(setup.connections.map((c) => c.id), ['1', '2']);

    const both = {'calendar', 'contacts'};
    // Another household's device is not listed at all.
    expect(setup.connected('Phone 3', both).ends, isEmpty);
    final wider = setup.connected(' phone 1', both);
    expect(wider.ends, isEmpty);
    expect(wider.stays, isTrue);

    const byHand = DeviceSetup(
      ['calendar', 'contacts'],
      [
        DeviceConnection('a', 'iPhone', {'calendar'}),
        DeviceConnection('b', 'iPhone', {'contacts'}),
        DeviceConnection('c', 'iPhone', {'music'}),
      ],
    );
    final all = byHand.connected('iphone', both);
    expect((all.ends.map((c) => c.id).join(), all.stays), ('ab', false));
    final one = byHand.connected('iPhone', {'contacts'});
    expect((one.ends.single.id, one.stays), ('b', true));
  });

  test('a setup link ends with the sign-in of the app', () async {
    final asked = client(
      'calendar',
      answer: (_) => _json({
        'url': 'https://home.example/device-setup#token',
        'qr_svg': '<svg/>',
        'expires_at': '2026-12-28T09:10:00Z',
      }, 201),
    );
    final url = await asked
        .steppedUp('fresh')
        .setUpDevice('iPhone', apps: ['calendar'], replaces: ['1']);
    expect(url.fragment, 'token');
    expect(requests.single.headers['authorization'], 'Bearer fresh');
    expect(jsonDecode(requests.single.body), {
      'name': 'iPhone',
      'apps': ['calendar'],
      'replaces': ['1'],
      'session': 'session-1',
    });
  });

  test('a refused fresh sign-in ends no session', () async {
    final asked = client(
      'calendar',
      answer: (_) => _problem(401, 'unauthenticated'),
    );
    await expectLater(
      asked.steppedUp('fresh').create('Kitchen', key: 'k'),
      throwsA(isA<StubeProblem>()),
    );
    expect(ended, 0);
  });

  test('sends nothing from another household or a closed page', () async {
    final elsewhere = client('calendar', household: _cabin);
    await expectLater(elsewhere.create('Kitchen', key: 'k'), throwsStateError);
    current = false;
    await expectLater(client('calendar').read(), throwsStateError);
    expect(requests, isEmpty);
  });

  test('disconnects one phone, also when it is already gone', () async {
    final phone = (await client('contacts').list()).single;
    for (final status in [204, 404]) {
      await client(
        'contacts',
        answer: (_) =>
            status == 204 ? http.Response('', 204) : _problem(404, 'not-found'),
      ).revoke(phone);
    }
    expect(requests.last.method, 'DELETE');
    expect(requests.last.url.path, '/api/v1/me/app-passwords/1');
    await expectLater(
      client(
        'contacts',
        answer: (_) => _problem(403, 'forbidden'),
      ).revoke(phone),
      throwsA(isA<StubeProblem>()),
    );
  });
}

final class _Store implements SecretStore {
  final _values = <String, String>{};
  @override
  Future<void> delete(String key) async => _values.remove(key);
  @override
  Future<String?> read(String key) async => _values[key];
  @override
  Future<void> write(String key, String value) async => _values[key] = value;
}
