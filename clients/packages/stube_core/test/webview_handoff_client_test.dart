import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

void main() {
  const account = 'stube:identity:account:files';
  const secretCode = 'c0de_SECRET-handoff-value';
  late Directory temp;
  late _Store store;
  late AccountSession session;
  late DateTime now;
  late Future<http.Response> Function(http.Request) tokenResponse;
  late http.Client tokenClient;

  WebviewHandoffClient client(
    http.Client transport, {
    bool Function()? isCurrent,
    Future<void> Function(AccountSession)? onAuthenticationFailure,
  }) => WebviewHandoffClient(
    session: session,
    httpClient: transport,
    isCurrent: isCurrent ?? () => true,
    onAuthenticationFailure: onAuthenticationFailure ?? (_) async {},
  );

  http.Response issued({String code = secretCode}) => http.Response(
    jsonEncode({'code': code, 'expires_in': 60}),
    201,
    headers: {'content-type': 'application/json'},
  );

  http.Response problem(int status, String type) => http.Response(
    jsonEncode({'type': type, 'title': 'No', 'status': status}),
    status,
    headers: {'content-type': 'application/problem+json'},
  );

  Future<HandoffIssueFailure> failureOf(WebviewHandoffClient c) async {
    try {
      await c.issue();
    } on HandoffIssueException catch (e) {
      return e.failure;
    }
    fail('issue() returned a code');
  }

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('webview-handoff');
    now = DateTime(2026, 1, 1);
    store = _Store();
    tokenResponse = (_) async => http.Response('{}', 500);
    tokenClient = MockClient((request) => tokenResponse(request));
    final server = Server(
      origin: Uri.parse('https://home.example.test'),
      info: ServerInfo(name: 'Home', version: '1', modules: const {}),
    );
    final tokens = TokenManager.forAccount(
      secrets: store,
      accountId: account,
      server: server.origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: tokenClient,
      clock: () => now,
      leeway: Duration.zero,
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'app-access-token',
        refreshToken: 'app-refresh-token',
        expiresAt: now.add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(subject: account, sessionId: 'session-1'),
      server: server.origin,
    );
    session = AccountSession(
      record: AccountRecord(server: server.origin, accountId: account),
      server: server,
      tokens: tokens,
    );
  });

  tearDown(() async {
    tokenClient.close();
    await temp.delete(recursive: true);
  });

  test('handoff_code_is_posted_with_the_app_bearer_and_no_cookie', () async {
    http.Request? seen;
    final code = await client(
      MockClient((request) async {
        seen = request;
        return issued();
      }),
    ).issue();

    expect(seen!.method, 'POST');
    expect(seen!.url, Uri.parse('https://home.example.test/bff/handoff'));
    expect(seen!.headers['authorization'], 'Bearer app-access-token');
    expect(seen!.headers, isNot(contains('cookie')));
    expect(seen!.bodyBytes, isEmpty);
    expect(code.reveal(), secretCode);
  });

  test('handoff_code_is_redacted_in_every_printed_form', () async {
    final code = await client(MockClient((_) async => issued())).issue();

    expect('$code', isNot(contains(secretCode)));
    expect(code.toString(), isNot(contains(secretCode)));
    expect([code].toString(), isNot(contains(secretCode)));
  });

  test('handoff_code_outside_the_header_alphabet_is_refused', () async {
    for (final bad in ['', 'has space', 'a' * 129, 'new\nline', 'semi;colon']) {
      final failure = await failureOf(
        client(MockClient((_) async => issued(code: bad))),
      );
      expect(failure, HandoffIssueFailure.unavailable, reason: bad);
    }
  });

  test('handoff_rejection_after_refresh_means_sign_in_again', () async {
    tokenResponse = (_) async => http.Response(
      jsonEncode({'error': 'invalid_grant'}),
      400,
      headers: {'content-type': 'application/json'},
    );
    var requests = 0;
    var failures = 0;
    final failure = await failureOf(
      client(
        MockClient((_) async {
          requests++;
          return problem(401, 'urn:stube:problem:unauthenticated');
        }),
        onAuthenticationFailure: (_) async => failures++,
      ),
    );

    expect(failure, HandoffIssueFailure.signInAgain);
    expect(requests, 1);
    expect(failures, 1);
  });

  test('handoff_retries_once_with_a_refreshed_token_after_401', () async {
    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': 'refreshed-access',
        'refresh_token': 'rotated-refresh',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    final bearers = <String?>[];
    final code = await client(
      MockClient((request) async {
        bearers.add(request.headers['authorization']);
        return bearers.length == 1
            ? problem(401, 'urn:stube:problem:unauthenticated')
            : issued();
      }),
    ).issue();

    expect(bearers, ['Bearer app-access-token', 'Bearer refreshed-access']);
    expect(code.reveal(), secretCode);
  });

  test('handoff_second_401_after_refresh_is_not_retried_again', () async {
    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': 'refreshed-access',
        'refresh_token': 'rotated-refresh',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    var requests = 0;
    var failures = 0;
    final failure = await failureOf(
      client(
        MockClient((_) async {
          requests++;
          return problem(401, 'urn:stube:problem:unauthenticated');
        }),
        onAuthenticationFailure: (_) async => failures++,
      ),
    );

    expect(failure, HandoffIssueFailure.signInAgain);
    expect(requests, 2);
    expect(failures, 1);
  });

  test('handoff_denials_and_outages_have_their_own_failure', () async {
    final cases = <int, HandoffIssueFailure>{
      403: HandoffIssueFailure.forbidden,
      429: HandoffIssueFailure.rateLimited,
      500: HandoffIssueFailure.unavailable,
      503: HandoffIssueFailure.unavailable,
      200: HandoffIssueFailure.unavailable,
    };
    for (final entry in cases.entries) {
      var failures = 0;
      final failure = await failureOf(
        client(
          MockClient(
            (_) async => entry.key == 200
                ? http.Response('not json', 200)
                : problem(entry.key, 'urn:stube:problem:x'),
          ),
          onAuthenticationFailure: (_) async => failures++,
        ),
      );
      expect(failure, entry.value, reason: '${entry.key}');
      expect(failures, 0, reason: 'only a 401 ends the session');
    }
    expect(
      await failureOf(
        client(MockClient((_) async => throw const SocketException('down'))),
      ),
      HandoffIssueFailure.unavailable,
    );
  });

  test('handoff_failures_never_print_the_code_or_the_token', () async {
    final failure = client(
      MockClient((_) async => http.Response('{"code":"$secretCode"}', 500)),
    );

    try {
      await failure.issue();
      fail('issue() returned a code');
    } on HandoffIssueException catch (e) {
      for (final text in [e.toString(), e.message]) {
        expect(text, isNot(contains(secretCode)));
        expect(text, isNot(contains('app-access-token')));
      }
    }
  });

  test('handoff_reply_after_the_session_ended_is_dropped', () async {
    var current = true;
    final failure = await failureOf(
      client(
        MockClient((_) async {
          current = false;
          return issued();
        }),
        isCurrent: () => current,
      ),
    );

    expect(failure, HandoffIssueFailure.superseded);
  });

  test('stale_401_never_refreshes_the_new_household', () async {
    var current = true;
    var refreshes = 0;
    tokenResponse = (_) async {
      refreshes++;
      return http.Response('{}', 500);
    };
    final failure = await failureOf(
      client(
        MockClient((_) async {
          current = false;
          return problem(401, 'urn:stube:problem:unauthenticated');
        }),
        isCurrent: () => current,
      ),
    );
    expect(refreshes, 0);
    expect(failure, HandoffIssueFailure.superseded);
  });

  test('handoff_reply_after_a_household_switch_is_dropped', () async {
    String jwt(String household) {
      String part(Map<String, Object?> json) =>
          base64Url.encode(utf8.encode(jsonEncode(json))).replaceAll('=', '');
      return '${part({'alg': 'none'})}.${part({'hh': household})}.sig';
    }

    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': jwt('stube:identity:household:b'),
        'refresh_token': 'rotated-refresh',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    final failure = await failureOf(
      client(
        MockClient((_) async {
          await session.tokens.refresh();
          return issued();
        }),
      ),
    );

    expect(failure, HandoffIssueFailure.superseded);
  });

  test('handoff_not_started_for_an_ended_session', () async {
    var requests = 0;
    final failure = await failureOf(
      client(
        MockClient((_) async {
          requests++;
          return issued();
        }),
        isCurrent: () => false,
      ),
    );

    expect(failure, HandoffIssueFailure.superseded);
    expect(requests, 0);
  });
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
