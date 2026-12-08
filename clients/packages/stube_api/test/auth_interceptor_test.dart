import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

/// A handler that records what the runtime asked it to do.
class _Auth implements AuthHandler {
  String? token = 'expired';
  String? refreshed = 'fresh';
  int refreshCalls = 0;
  int signOutCalls = 0;
  int stepUpCalls = 0;

  @override
  String? get accessToken => token;

  @override
  Future<String?> refresh() async {
    refreshCalls++;
    token = refreshed;
    return refreshed;
  }

  @override
  Future<void> startStepUp() async => stepUpCalls++;

  @override
  Future<void> signOut() async => signOutCalls++;
}

http.Response _problem(int status, String type) => http.Response(
  jsonEncode({'type': type, 'title': 'no', 'status': status}),
  status,
  headers: {'content-type': 'application/problem+json'},
);

void main() {
  test('expired_token_mutation_retries_with_same_idempotency_key', () async {
    final requests = <http.BaseRequest>[];
    var calls = 0;
    final auth = _Auth();
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      auth: auth,
      httpClient: MockClient((request) async {
        requests.add(request);
        calls++;
        if (calls == 1) {
          return _problem(401, 'urn:stube:problem:unauthenticated');
        }
        return http.Response(jsonEncode({'id': 'created'}), 201);
      }),
    );

    final created = await client.post<Map<String, dynamic>>(
      '/api/photos/v1/albums',
      body: {'name': 'Trip'},
      decode: (json) => json! as Map<String, dynamic>,
    );

    expect(created['id'], 'created');
    expect(auth.refreshCalls, 1);
    expect(requests, hasLength(2));
    expect(
      requests[0].headers['idempotency-key'],
      requests[1].headers['idempotency-key'],
      reason: 'the retry is the same request, so the server creates one album',
    );
    expect(requests[0].headers['authorization'], 'Bearer expired');
    expect(
      requests[1].headers['authorization'],
      'Bearer fresh',
      reason: 'the repeat carries the refreshed token',
    );
    expect(auth.signOutCalls, 0);
  });

  test('second_401_signs_out', () async {
    final auth = _Auth();
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      auth: auth,
      httpClient: MockClient(
        (request) async => _problem(401, 'urn:stube:problem:unauthenticated'),
      ),
    );

    await expectLater(
      client.get<Object?>('/api/photos/v1/albums'),
      throwsA(isA<StubeProblem>()),
    );

    expect(auth.refreshCalls, 1);
    expect(auth.signOutCalls, 1, reason: 'the account has to sign in again');
  });

  test('step_up_required_starts_max_age_zero_flow', () async {
    final auth = _Auth();
    var requests = 0;
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      auth: auth,
      httpClient: MockClient((request) async {
        requests++;
        return _problem(401, 'urn:stube:problem:step-up-required');
      }),
    );

    await expectLater(
      client.post<Object?>('/api/photos/v1/albums', body: {'name': 'Trip'}),
      throwsA(
        isA<StubeProblem>().having(
          (problem) => problem.type,
          'type',
          'urn:stube:problem:step-up-required',
        ),
      ),
    );

    expect(auth.stepUpCalls, 1);
    expect(
      auth.refreshCalls,
      0,
      reason: 'step-up is not a refresh: the browser flow runs instead',
    );
    expect(requests, 1, reason: 'the request is not repeated blindly');
  });
}
