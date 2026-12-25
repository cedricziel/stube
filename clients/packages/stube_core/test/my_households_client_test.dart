import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _first = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';
const _second = 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60009';

Map<String, Object?> _household(
  String id,
  String name, {
  bool current = false,
}) => {'id': id, 'name': name, 'role': 'member', 'current': current};

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/json'},
);

void main() {
  late Directory temp;
  late AccountSession session;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('my-households');
    final server = Server(
      origin: Uri.parse('https://home.example.test'),
      info: ServerInfo(name: 'Home', version: '1', modules: const {}),
    );
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: server.origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:alex',
        sessionId: 'session-1',
      ),
      server: server.origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: server.origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: server,
      tokens: tokens,
    );
  });

  tearDown(() => temp.delete(recursive: true));

  MyHouseholdsClient client(http.Client transport) => MyHouseholdsClient(
    session: session,
    httpClient: transport,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
  );

  Future<List<ServerRestore>?> restoresOf(Map<String, Object?> extra) => client(
    MockClient(
      (_) async => _json({
        'items': [
          {..._household(_first, 'Home', current: true), ...extra},
        ],
        'next_cursor': null,
      }),
    ),
  ).listRestores();

  test('restores_are_read_from_the_households', () async {
    final found = await restoresOf({
      'restores': [
        {'id': 'r1', 'backup_taken_at': '2026-06-10T12:00:00Z'},
      ],
    });

    expect(found, [(id: 'r1', backupTakenAt: DateTime.utc(2026, 6, 10, 12))]);
    expect(await restoresOf({'restores': null}), isEmpty);
  });

  test('a_restore_that_cannot_be_read_is_not_taken_for_none', () async {
    for (final restores in <Object>[
      'soon',
      [
        {'id': 'r1'},
      ],
      [
        {'id': 'r1', 'backup_taken_at': 'yesterday'},
      ],
    ]) {
      await expectLater(
        restoresOf({'restores': restores}),
        throwsA(isA<FormatException>()),
      );
    }
  });

  test('an_older_server_lists_no_restores', () async {
    expect(await restoresOf({}), isNull);
  });

  test(
    'households_are_read_for_the_active_account_with_the_current_one',
    () async {
      final requests = <http.Request>[];
      final found = await client(
        MockClient((request) async {
          requests.add(request);
          return _json({
            'items': [
              _household(_first, 'Home', current: true),
              _household(_second, 'Cabin'),
            ],
            'next_cursor': null,
          });
        }),
      ).listHouseholds();

      expect(found.map((h) => h.name), ['Home', 'Cabin']);
      expect(found.map((h) => h.current), [true, false]);
      expect(found.first.id, _first);
      expect(requests.single.url.path, '/api/v1/me/households');
      expect(requests.single.headers['authorization'], 'Bearer active-token');
    },
  );

  test('households_follow_the_cursor_to_the_last_page', () async {
    final cursors = <String?>[];
    final found = await client(
      MockClient((request) async {
        final cursor = request.url.queryParameters['cursor'];
        cursors.add(cursor);
        return cursor == null
            ? _json({
                'items': [_household(_first, 'Home', current: true)],
                'next_cursor': 'page-2',
              })
            : _json({
                'items': [_household(_second, 'Cabin')],
                'next_cursor': null,
              });
      }),
    ).listHouseholds();

    expect(found.map((h) => h.name), ['Home', 'Cabin']);
    expect(cursors, [null, 'page-2']);
  });

  test(
    'a_token_without_core_read_is_a_forbidden_problem_with_no_households',
    () async {
      final read = client(
        MockClient(
          (_) async => _json({
            'type': 'urn:stube:problem:forbidden',
            'title': 'Forbidden',
            'status': 403,
          }, 403),
        ),
      ).listHouseholds();

      await expectLater(
        read,
        throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 403)),
      );
    },
  );
}

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}
