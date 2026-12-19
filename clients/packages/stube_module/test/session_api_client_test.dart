import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart';

import 'support/session_fixture.dart';

void main() {
  const flat = 'stube:identity:household:flat';
  late Directory locks;
  late List<http.Request> requests;
  late http.Response Function() answer;

  setUp(() {
    locks = Directory.systemTemp.createTempSync('stube-session-client-');
    requests = [];
    answer = () => http.Response(
      jsonEncode({
        'account_id': account,
        'household_id': flat,
        'role': 'member',
        'client_id': 'stube-app',
        'scopes': ['core:read', 'photos:read'],
        'kind': 'user',
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
  });
  tearDown(() => locks.deleteSync(recursive: true));

  Future<StubeClient> client(
    WidgetTester tester, {
    bool Function()? isCurrent,
  }) async => sessionApiClient(
    await signedInSession(tester, locks, household: flat),
    httpClient: MockClient((request) async {
      requests.add(request);
      return answer();
    }),
    isCurrent: isCurrent ?? () => true,
    onAuthenticationFailure: (_) async {},
  );

  testWidgets('the_session_is_read_with_the_households_token', (tester) async {
    final mine = await readMySession(await client(tester));

    expect(mine.accountId, account);
    expect(mine.householdId, flat);
    expect(mine.role, 'member');
    expect(mine.scopes, ['core:read', 'photos:read']);
    expect(requests.single.url.path, '/api/v1/me/session');
    expect(
      requests.single.headers['authorization'],
      'Bearer ${accessFor(flat)}',
    );
  });

  testWidgets('a_token_without_core_read_is_a_forbidden_problem', (
    tester,
  ) async {
    answer = () => http.Response(
      jsonEncode({
        'type': 'urn:stube:problem:forbidden',
        'title': 'Forbidden',
        'status': 403,
      }),
      403,
      headers: {'content-type': 'application/problem+json'},
    );

    await expectLater(
      readMySession(await client(tester)),
      throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 403)),
    );
  });

  testWidgets('a_reply_that_names_no_household_proves_nothing', (tester) async {
    answer = () => http.Response(
      jsonEncode({'account_id': account, 'household_id': null, 'role': null}),
      200,
      headers: {'content-type': 'application/json'},
    );

    await expectLater(readMySession(await client(tester)), throwsA(anything));
  });

  testWidgets('a_client_that_is_no_longer_current_sends_no_token', (
    tester,
  ) async {
    answer = () => http.Response('', 401);
    var current = true;
    final api = await client(tester, isCurrent: () => current);
    current = false;

    await expectLater(readMySession(api), throwsA(anything));
    expect(requests.where((r) => r.headers['authorization'] != null), isEmpty);
  });
}
