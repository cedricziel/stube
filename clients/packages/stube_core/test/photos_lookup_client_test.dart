// The asset lookup of one signed-in account session: one POST to the account's own server with
// its token while the session is current, and nothing else.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

const _path = '/api/photos/v1/assets/lookup';
final _body = utf8.encode('{"blake3":["aa"]}');

http.Response _unauthenticated() => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:unauthenticated',
    'title': 'Title',
    'status': 401,
  }),
  401,
  headers: {'content-type': 'application/problem+json'},
);

void main() {
  late Directory temp;
  late List<http.BaseRequest> seen;
  late int refreshes;
  late http.Response Function(http.Request) answer;
  var current = true;
  var failures = 0;

  Future<AccountSession> openSession({String token = 'active-token'}) async {
    final origin = Uri.parse('https://home.example.test');
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async {
        refreshes++;
        return http.Response(
          jsonEncode({
            'access_token': 'fresh-token',
            'refresh_token': 'rotated',
            'expires_in': 3600,
          }),
          200,
        );
      }),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: token,
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:alex',
        sessionId: 'session-1',
      ),
      server: origin,
    );
    return AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: Server(
        origin: origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  PhotosLookupClient clientFor(AccountSession session) =>
      PhotosLookupClient.forSession(
        session,
        httpClient: MockClient.streaming((request, body) async {
          await body.drain<void>();
          seen.add(request);
          final r = answer(http.Request(request.method, request.url));
          return http.StreamedResponse(
            Stream.value(r.bodyBytes),
            r.statusCode,
            headers: r.headers,
          );
        }),
        isCurrent: () => current,
        onAuthenticationFailure: (_) async => failures++,
      );

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('photos-lookup');
    seen = [];
    refreshes = 0;
    failures = 0;
    current = true;
    answer = (_) => http.Response('{"found":{}}', 200);
  });
  tearDown(() => temp.delete(recursive: true));

  test('sends_one_post_to_the_accounts_own_server_with_its_token', () async {
    final response = await clientFor(await openSession()).lookup(_body);

    expect(response.statusCode, 200);
    expect(seen, hasLength(1));
    expect(seen.single.method, 'POST');
    expect(seen.single.url.toString(), 'https://home.example.test$_path');
    expect(seen.single.headers['authorization'], 'Bearer active-token');
    expect(seen.single.headers['content-type'], 'application/json');
  });

  test('a_status_other_than_401_is_the_answer_not_an_error', () async {
    answer = (_) => http.Response('{}', 403);

    expect(
      (await clientFor(await openSession()).lookup(_body)).statusCode,
      403,
    );
  });

  test('a_session_that_is_not_current_sends_nothing', () async {
    final client = clientFor(await openSession());
    current = false;

    await expectLater(client.lookup(_body), throwsA(isA<Object>()));
    expect(seen, isEmpty);
    expect(refreshes, 0);
  });

  for (final token in ['', ' ', ' padded ', 'tab\there', 'line\nbreak', 'é']) {
    test(
      'a_token_that_is_not_a_bearer_credential_sends_nothing_${token.codeUnits}',
      () async {
        final client = clientFor(await openSession(token: token));

        await expectLater(client.lookup(_body), throwsA(isA<Object>()));
        expect(seen, isEmpty, reason: 'token ${token.codeUnits}');
      },
    );
  }

  test('a_401_refreshes_once_and_the_body_is_not_sent_again', () async {
    answer = (_) => _unauthenticated();

    await expectLater(
      clientFor(await openSession()).lookup(_body),
      throwsA(isA<StubeProblem>()),
    );

    expect(seen, hasLength(1));
    expect(refreshes, 1);
  });

  test('the_abort_trigger_reaches_the_request', () async {
    final abort = Completer<void>();

    await clientFor(await openSession())
        .lookup(_body, abortTrigger: abort.future);

    final request = seen.single;
    expect(request, isA<http.Abortable>());
    expect((request as http.Abortable).abortTrigger, isNotNull);
  });

  test('a_session_that_ended_during_a_401_does_not_end_the_account', () async {
    answer = (_) {
      current = false;
      return _unauthenticated();
    };

    await expectLater(
      clientFor(await openSession()).lookup(_body),
      throwsA(isA<Object>()),
    );

    expect(failures, 0);
  });
}
