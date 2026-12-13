import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

/// A handler that records what the runtime asked it to do.
class _Auth implements AuthHandler {
  String? token = 'expired';
  int refreshCalls = 0;
  int signOutCalls = 0;
  int stepUpCalls = 0;

  @override
  String? get accessToken => token;

  @override
  Future<String?> refresh() async {
    refreshCalls++;
    token = 'fresh';
    return token;
  }

  @override
  Future<void> startStepUp() async => stepUpCalls++;

  @override
  Future<void> signOut() async => signOutCalls++;
}

/// One request as the server would have seen it.
class _Seen {
  _Seen(this.request, this.body);

  final http.BaseRequest request;
  final List<int> body;

  String? header(String name) => request.headers[name];
}

http.StreamedResponse _response(
  int status, {
  Map<String, String> headers = const {},
  String body = '',
}) => http.StreamedResponse(
  Stream.value(utf8.encode(body)),
  status,
  headers: headers,
);

http.StreamedResponse _problem(int status, String type) => _response(
  status,
  headers: {'content-type': 'application/problem+json'},
  body: jsonEncode({'type': type, 'title': 'no', 'status': status}),
);

/// A client over a handler that answers each request in turn with [answers] (the last
/// repeats), recording what it saw in [seen].
StubeClient _client(
  List<_Seen> seen, {
  required List<Object Function()> answers,
  String base = 'https://home.example.org',
  AuthHandler? auth,
  String? token,
}) => StubeClient(
  baseUrl: Uri.parse(base),
  auth: auth,
  bearerToken: token == null ? null : () => token,
  httpClient: MockClient.streaming((request, body) async {
    seen.add(_Seen(request, await body.expand((chunk) => chunk).toList()));
    final answer = answers[(seen.length - 1).clamp(0, answers.length - 1)]();
    if (answer is Exception) {
      throw answer;
    }
    return answer as http.StreamedResponse;
  }),
);

void main() {
  test(
    'send_carries_bearer_and_caller_headers_without_an_idempotency_key',
    () async {
      final seen = <_Seen>[];
      final client = _client(
        seen,
        token: 'tok',
        answers: [
          () => _response(204, headers: {'upload-offset': '6'}),
        ],
      );

      final response = await client.send(
        'PATCH',
        '/api/v1/uploads/abc',
        headers: {
          'Upload-Offset': '0',
          'Content-Type': 'application/partial-upload',
        },
      );

      expect(response.statusCode, 204);
      expect(response.headers['upload-offset'], '6');
      expect(seen, hasLength(1));
      expect(seen.single.request.method, 'PATCH');
      expect(
        seen.single.request.url.toString(),
        'https://home.example.org/api/v1/uploads/abc',
      );
      expect(seen.single.header('authorization'), 'Bearer tok');
      expect(seen.single.header('upload-offset'), '0');
      expect(seen.single.header('content-type'), 'application/partial-upload');
      expect(seen.single.header('idempotency-key'), isNull);
    },
  );

  test(
    'send_refuses_an_absolute_or_cross_origin_path_before_any_request',
    () async {
      final seen = <_Seen>[];
      final client = _client(
        seen,
        token: 'tok',
        answers: [() => _response(200)],
      );

      for (final path in [
        'https://evil/x',
        '//evil/x',
        'http://home.example.org/x',
        'api/v1/uploads',
      ]) {
        await expectLater(
          client.send('GET', path),
          throwsA(isA<ArgumentError>()),
          reason: path,
        );
      }
      expect(seen, isEmpty);
    },
  );

  test('send_refuses_authorization_cookie_and_host_headers', () async {
    final seen = <_Seen>[];
    final client = _client(seen, token: 'tok', answers: [() => _response(200)]);

    for (final name in ['Authorization', 'cookie', 'HOST']) {
      await expectLater(
        client.send('GET', '/x', headers: {name: 'value'}),
        throwsA(isA<ArgumentError>()),
        reason: name,
      );
    }
    expect(seen, isEmpty);
  });

  test('send_refuses_a_token_over_plain_http_to_a_non_loopback_host', () async {
    final seen = <_Seen>[];
    final remote = _client(
      seen,
      base: 'http://home.example.org',
      token: 'tok',
      answers: [() => _response(200)],
    );
    final loopback = _client(
      seen,
      base: 'http://127.0.0.1:8080',
      token: 'tok',
      answers: [() => _response(200)],
    );

    await expectLater(remote.send('GET', '/x'), throwsA(isA<StateError>()));
    expect(seen, isEmpty);
    expect((await loopback.send('GET', '/x')).statusCode, 200);
    expect(seen, hasLength(1));
  });

  test('send_does_not_follow_redirects', () async {
    final seen = <_Seen>[];
    final client = _client(
      seen,
      token: 'tok',
      answers: [
        () => _response(307, headers: {'location': 'https://evil.example/x'}),
      ],
    );

    final response = await client.send('PATCH', '/api/v1/uploads/abc');

    expect(response.statusCode, 307);
    expect(response.headers['location'], 'https://evil.example/x');
    expect(seen, hasLength(1));
    expect(seen.single.request.followRedirects, isFalse);
    expect(seen.single.request.maxRedirects, 0);
  });

  test('send_returns_a_409_without_retrying', () async {
    final seen = <_Seen>[];
    final client = _client(
      seen,
      token: 'tok',
      answers: [
        () => _response(
          409,
          headers: {'content-type': 'application/problem+json'},
          body: '{"type":"x","title":"offset","status":409}',
        ),
      ],
    );

    final response = await client.send('PATCH', '/api/v1/uploads/abc');

    expect(response.statusCode, 409);
    expect(response.body, contains('offset'));
    expect(seen, hasLength(1));
  });

  test('send_does_not_retry_a_network_error', () async {
    final seen = <_Seen>[];
    final client = _client(
      seen,
      token: 'tok',
      answers: [() => http.ClientException('connection reset')],
    );

    await expectLater(
      client.send('POST', '/api/v1/uploads'),
      throwsA(isA<http.ClientException>()),
    );
    expect(seen, hasLength(1));
  });

  test('send_refreshes_and_replays_once_on_a_401_without_a_body', () async {
    final seen = <_Seen>[];
    final auth = _Auth();
    final client = _client(
      seen,
      auth: auth,
      answers: [
        () => _problem(401, 'urn:stube:problem:unauthenticated'),
        () => _response(204),
      ],
    );

    final response = await client.send('HEAD', '/api/v1/uploads/abc');

    expect(response.statusCode, 204);
    expect(auth.refreshCalls, 1);
    expect(seen, hasLength(2));
    expect(seen[0].header('authorization'), 'Bearer expired');
    expect(seen[1].header('authorization'), 'Bearer fresh');
    expect(auth.signOutCalls, 0);
  });

  test('send_refreshes_but_does_not_replay_a_streamed_body_on_a_401', () async {
    final seen = <_Seen>[];
    final auth = _Auth();
    final client = _client(
      seen,
      auth: auth,
      answers: [
        () => _problem(401, 'urn:stube:problem:unauthenticated'),
        () => _response(204),
      ],
    );

    await expectLater(
      client.send(
        'PATCH',
        '/api/v1/uploads/abc',
        body: Stream.value([1, 2, 3]),
        contentLength: 3,
      ),
      throwsA(
        isA<StubeProblem>().having(
          (problem) => problem.type,
          'type',
          'urn:stube:problem:unauthenticated',
        ),
      ),
    );

    expect(auth.refreshCalls, 1);
    expect(seen, hasLength(1), reason: 'a consumed stream is never replayed');
    expect(auth.signOutCalls, 0);
  });

  test('send_starts_step_up_and_throws', () async {
    final seen = <_Seen>[];
    final auth = _Auth();
    final client = _client(
      seen,
      auth: auth,
      answers: [() => _problem(401, 'urn:stube:problem:step-up-required')],
    );

    await expectLater(
      client.send('DELETE', '/api/v1/uploads/abc'),
      throwsA(isA<StubeProblem>()),
    );

    expect(auth.stepUpCalls, 1);
    expect(auth.refreshCalls, 0);
    expect(seen, hasLength(1));
  });

  test('send_signs_out_after_a_second_401', () async {
    final seen = <_Seen>[];
    final auth = _Auth();
    final client = _client(
      seen,
      auth: auth,
      answers: [() => _problem(401, 'urn:stube:problem:unauthenticated')],
    );

    await expectLater(
      client.send('HEAD', '/api/v1/uploads/abc'),
      throwsA(isA<StubeProblem>()),
    );

    expect(auth.refreshCalls, 1);
    expect(auth.signOutCalls, 1);
    expect(seen, hasLength(2));
  });

  test('send_streams_the_body_with_its_content_length', () async {
    final seen = <_Seen>[];
    final client = _client(seen, token: 'tok', answers: [() => _response(204)]);

    await client.send(
      'PATCH',
      '/api/v1/uploads/abc',
      headers: {'Upload-Offset': '0'},
      body: Stream.fromIterable([
        [1, 2],
        [3],
      ]),
      contentLength: 3,
    );

    expect(seen.single.request, isA<http.StreamedRequest>());
    expect(seen.single.request.contentLength, 3);
    expect(seen.single.body, [1, 2, 3]);
  });
}
