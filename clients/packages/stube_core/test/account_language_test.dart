import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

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

  AccountLanguage language(
    Future<http.Response> Function(http.Request) answer,
  ) => AccountLanguage(
    session,
    directories: AccountDirectories(temp),
    httpClient: MockClient(answer),
  );
  http.Response chosen(String? tag) => _json({
    'kind': 'user',
    'account_id': session.record.accountId,
    'client_id': 'stube-app',
    'household_id': 'stube:core:household:h1',
    'language': tag,
    'role': 'member',
    'scopes': ['core:read'],
  });

  test('keeps_the_choice_until_it_is_taken_back', () async {
    expect(language((_) async => chosen(null)).saved(), isNull);
    final paths = <String>[];
    expect(
      await language((request) async {
        paths.add(request.url.path);
        return chosen('de-x-formal');
      }).refresh(isCurrent: () => true),
      'de-x-formal',
    );
    expect(paths, ['/api/v1/me/session']);
    expect(language((_) async => chosen(null)).saved(), 'de-x-formal');

    await language((_) async => chosen(null)).refresh(isCurrent: () => true);
    expect(language((_) async => chosen(null)).saved(), isNull);
  });

  test('a_failure_keeps_what_was_known', () async {
    await language((_) async => chosen('de')).refresh(isCurrent: () => true);
    final offline = language((_) async => throw const SocketException('off'));
    await expectLater(
      offline.refresh(isCurrent: () => true),
      throwsA(anything),
    );
    expect(offline.saved(), 'de');
  });

  test('an_expired_sign_in_is_renewed_before_the_question', () async {
    await session.tokens.adopt(
      TokenSet(
        accessToken: 'expired-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().subtract(const Duration(minutes: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:alex',
        sessionId: 'session-1',
      ),
      server: session.server.origin,
    );
    var asked = 0;
    final unrenewed = language((_) async {
      asked++;
      return chosen('de');
    });
    try {
      await unrenewed.refresh(isCurrent: () => true);
    } on Object {
      // The server of this test renews nothing.
    }
    expect(asked, 0);
  });

  test('an_answer_after_the_account_left_is_not_kept', () async {
    var here = true;
    final late = language((_) async {
      here = false;
      return chosen('de');
    });
    try {
      await late.refresh(isCurrent: () => here);
    } on Object {
      // Refused is fine too; nothing may be written.
    }
    expect(late.saved(), isNull);
  });

  test('a_choice_changes_only_the_language_and_is_kept', () async {
    final sent = <http.Request>[];
    final chosen = language((request) async {
      sent.add(request);
      return _json({
        'id': session.record.accountId,
        'username': 'alex',
        'display_name': 'Alex',
        'email': null,
        'email_verified': false,
        'instance_admin': false,
        'language': null,
      });
    });
    await chosen.choose('de', isCurrent: () => true);
    expect(chosen.saved(), 'de');
    await chosen.choose(null, isCurrent: () => true);
    expect(chosen.saved(), isNull);

    expect(
      [
        for (final request in sent)
          '${request.method} ${request.url.path} ${request.body}',
      ],
      [
        'PATCH /api/v1/me {"language":"de"}',
        'PATCH /api/v1/me {"language":null}',
      ],
    );
    expect(sent.first.headers['if-match'], '*');
  });

  test('a_refused_choice_keeps_what_was_known', () async {
    await language((_) async => chosen('de')).refresh(isCurrent: () => true);
    final refused = language((_) async => _json({'type': 'x'}, 403));
    await expectLater(
      refused.choose('en', isCurrent: () => true),
      throwsA(isA<StubeProblem>()),
    );
    expect(refused.saved(), 'de');
  });

  test('a_sign_out_removes_it', () async {
    final kept = language((_) async => chosen('de'));
    await kept.refresh(isCurrent: () => true);
    await AccountDirectories(temp)
        .deleteSessionCache(session.record.server, session.record.accountId);
    expect(kept.saved(), isNull);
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
