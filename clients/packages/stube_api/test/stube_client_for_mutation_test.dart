import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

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

class _AbortTransport extends http.BaseClient {
  final requests = <http.BaseRequest>[];
  final arrived = Completer<void>();
  var dropped = 0;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    requests.add(request);
    if (!arrived.isCompleted) arrived.complete();
    final aborted = request is http.Abortable ? request.abortTrigger : null;
    if (aborted == null) {
      return http.StreamedResponse(const Stream.empty(), 200);
    }
    await aborted;
    dropped++;
    throw http.RequestAbortedException(request.url);
  }
}

http.Response _tableResponse({String title = 'Inventory'}) => http.Response(
  jsonEncode({
    'fields': <Object?>[],
    'id': '018f0f3e-8b2a-7c11-9a4d-6d10a2b30001',
    'revision': 1,
    'role': 'owner',
    'title': title,
  }),
  201,
  headers: {'content-type': 'application/json'},
);

http.Response _problem(int status, String type) => http.Response(
  jsonEncode({'type': type, 'title': 'no', 'status': status}),
  status,
  headers: {'content-type': 'application/problem+json'},
);

StubeClient _client(
  Future<http.Response> Function(http.Request request) handler, {
  AuthHandler? auth,
  String? token,
}) => StubeClient(
  baseUrl: Uri.parse('https://home.example.org'),
  auth: auth,
  bearerToken: token == null ? null : () => token,
  httpClient: MockClient(handler),
);

void main() {
  test('for_mutation_sends_the_quoted_key_on_a_generated_create', () async {
    final requests = <http.Request>[];
    final client = _client((request) async {
      requests.add(request);
      return _tableResponse();
    }, token: 'tok');

    final table = await TablesApi(client.forMutation('create-1'))
        .createTable(body: const TableTitle(title: 'Inventory'));

    expect(table.title, 'Inventory');
    expect(requests, hasLength(1));
    expect(
      requests.single.url.toString(),
      'https://home.example.org/api/tables/v1/tables',
    );
    expect(requests.single.headers['authorization'], 'Bearer tok');
    expect(requests.single.headers['idempotency-key'], '"create-1"');
    expect(jsonDecode(requests.single.body), {'title': 'Inventory'});
  });

  test('for_mutation_opt_out_returns_conflict_after_one_request', () async {
    final requests = <http.Request>[];
    final client = _client((request) async {
      requests.add(request);
      return _problem(409, 'urn:stube:problem:conflict');
    });

    await expectLater(
      TablesApi(client.forMutation('conflict-key', retryConflict: false))
          .createTable(body: const TableTitle(title: 'Inventory')),
      throwsA(
        isA<StubeProblem>().having((problem) => problem.status, 'status', 409),
      ),
    );
    expect(requests, hasLength(1));
    expect(requests.single.headers['idempotency-key'], '"conflict-key"');
  });

  test('for_mutation_opt_out_survives_a_scoped_abort_trigger', () async {
    final requests = <http.Request>[];
    final client = _client((request) async {
      requests.add(request);
      return _problem(409, 'urn:stube:problem:conflict');
    });
    final scoped = client
        .forMutation('scoped-conflict', retryConflict: false)
        .withAbortTrigger(Completer<void>().future);

    await expectLater(
      TablesApi(scoped).createTable(body: const TableTitle(title: 'Inventory')),
      throwsA(
        isA<StubeProblem>().having((problem) => problem.status, 'status', 409),
      ),
    );
    expect(requests, hasLength(1));
    expect(requests.single.headers['idempotency-key'], '"scoped-conflict"');
  });

  test('for_mutation_retries_conflict_by_default', () async {
    final keys = <String?>[];
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      if (keys.length == 1) {
        return _problem(409, 'urn:stube:problem:conflict');
      }
      return _tableResponse();
    });

    final table = await TablesApi(client.forMutation('default-conflict'))
        .createTable(body: const TableTitle(title: 'Inventory'));

    expect(table.title, 'Inventory');
    expect(keys, ['"default-conflict"', '"default-conflict"']);
  });

  test('for_mutation_keeps_the_same_key_on_retry', () async {
    final keys = <String?>[];
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      if (keys.length == 1) {
        throw http.ClientException('dropped', request.url);
      }
      return _tableResponse();
    });

    await TablesApi(client.forMutation('retry-key'))
        .createTable(body: const TableTitle(title: 'Inventory'));

    expect(keys, ['"retry-key"', '"retry-key"']);
  });

  test('for_mutation_isolates_interleaved_writes_on_the_base_client', () async {
    final keys = <String?>[];
    final keyedArrived = Completer<void>();
    final releaseKeyed = Completer<void>();
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      if (keys.length == 1) {
        keyedArrived.complete();
        await releaseKeyed.future;
        return _tableResponse(title: 'First');
      }
      return _tableResponse(title: 'Second');
    });

    final keyed = TablesApi(client.forMutation('in-flight'))
        .createTable(body: const TableTitle(title: 'First'));
    await keyedArrived.future;

    final second = await TablesApi(client)
        .createTable(body: const TableTitle(title: 'Second'));
    expect(second.title, 'Second');
    releaseKeyed.complete();
    expect((await keyed).title, 'First');

    await TablesApi(client).createTable(body: const TableTitle(title: 'Third'));

    expect(keys, hasLength(3));
    expect(keys[0], '"in-flight"');
    expect(keys[1], isNotNull);
    expect(keys[1], isNot('"in-flight"'));
    expect(keys[2], isNotNull);
    expect(keys[2], isNot('"in-flight"'));
    expect(keys[1], isNot(keys[2]));
  });

  test('for_mutation_rejects_reuse_across_writes', () async {
    final keys = <String?>[];
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      return _tableResponse();
    });
    final mutation = TablesApi(client.forMutation('once'));

    await mutation.createTable(body: const TableTitle(title: 'First'));
    await expectLater(
      mutation.createTable(body: const TableTitle(title: 'Second')),
      throwsA(isA<StateError>()),
    );
    expect(keys, ['"once"']);

    await TablesApi(client).createTable(body: const TableTitle(title: 'Third'));
    expect(keys, hasLength(2));
    expect(keys.last, isNotNull);
    expect(keys.last, isNot('"once"'));
  });

  test('for_mutation_allows_reads_without_a_key_or_consuming_it', () async {
    final keys = <String?>[];
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      if (request.method == 'GET') {
        return http.Response(
          jsonEncode({'items': <Object?>[]}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return _tableResponse();
    });
    final derived = client.forMutation('read-then-write');

    final page = await TablesApi(derived).listTables();
    expect(page.items, isEmpty);
    expect(keys.single, isNull);

    await TablesApi(derived)
        .createTable(body: const TableTitle(title: 'Inventory'));
    expect(keys, [null, '"read-then-write"']);
  });

  test('for_mutation_rejects_an_explicit_idempotency_key_conflict', () async {
    final requests = <http.Request>[];
    final client = _client((request) async {
      requests.add(request);
      return _tableResponse();
    });
    final derived = client.forMutation('fixed');

    await expectLater(
      derived.post<void>(
        '/api/tables/v1/tables',
        body: {'title': 'Inventory'},
        idempotencyKey: 'explicit',
      ),
      throwsA(isA<ArgumentError>()),
    );
    expect(requests, isEmpty);

    await TablesApi(derived)
        .createTable(body: const TableTitle(title: 'Inventory'));
    expect(requests, hasLength(1));
    expect(requests.single.headers['idempotency-key'], '"fixed"');
  });

  test('for_mutation_exception_does_not_leak_the_key', () async {
    final keys = <String?>[];
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      if (keys.length == 1) {
        return _problem(400, 'urn:stube:problem:validation');
      }
      return _tableResponse();
    });

    await expectLater(
      TablesApi(client.forMutation('secret-key'))
          .createTable(body: const TableTitle(title: 'Refused')),
      throwsA(isA<StubeProblem>()),
    );
    expect(keys.single, '"secret-key"');

    await TablesApi(client).createTable(body: const TableTitle(title: 'After'));
    expect(keys, hasLength(2));
    expect(keys.last, isNotNull);
    expect(keys.last, isNot(contains('secret-key')));
  });

  test('for_mutation_shares_auth_refresh_and_keeps_the_key', () async {
    final requests = <http.Request>[];
    final auth = _Auth();
    final client = _client((request) async {
      requests.add(request);
      if (requests.length == 1) {
        return _problem(401, 'urn:stube:problem:unauthenticated');
      }
      return _tableResponse();
    }, auth: auth);

    await TablesApi(client.forMutation('auth-key'))
        .createTable(body: const TableTitle(title: 'Inventory'));

    expect(auth.refreshCalls, 1);
    expect(auth.signOutCalls, 0);
    expect(requests, hasLength(2));
    expect(requests[0].headers['authorization'], 'Bearer expired');
    expect(requests[1].headers['authorization'], 'Bearer fresh');
    expect(
      requests.map((request) => request.headers['idempotency-key']).toSet(),
      {'"auth-key"'},
    );
  });

  test('for_mutation_rejects_raw_writes_before_transport', () async {
    final requests = <http.Request>[];
    final client = _client((request) async {
      requests.add(request);
      return _tableResponse();
    });
    final derived = client.forMutation('json-key');

    for (final method in ['POST', 'PUT', 'PATCH', 'DELETE']) {
      await expectLater(
        derived.send(method, '/api/tables/v1/tables'),
        throwsA(isA<UnsupportedError>()),
        reason: method,
      );
    }
    expect(requests, isEmpty);

    final raw = utf8.encode('{"title":"Raw"}');
    final baseResponse = await client.send(
      'POST',
      '/api/tables/v1/tables',
      headers: {'content-type': 'application/json'},
      body: Stream.value(raw),
      contentLength: raw.length,
    );
    expect(baseResponse.statusCode, 201);
    expect(requests, hasLength(1));
    expect(requests.single.headers['idempotency-key'], isNull);

    await TablesApi(derived).createTable(body: const TableTitle(title: 'JSON'));
    expect(requests, hasLength(2));
    expect(requests.last.headers['idempotency-key'], '"json-key"');
  });

  test('for_mutation_keeps_default_abort_trigger', () async {
    final transport = _AbortTransport();
    final abort = Completer<void>();
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      httpClient: transport,
      defaultAbortTrigger: abort.future,
    );

    final pending = TablesApi(client.forMutation('abort-key'))
        .createTable(body: const TableTitle(title: 'Inventory'));
    final outcome = expectLater(
      pending,
      throwsA(isA<http.RequestAbortedException>()),
    );
    await transport.arrived.future;
    abort.complete();
    await outcome;

    expect(transport.requests, hasLength(1));
    expect(transport.dropped, 1);
    expect(transport.requests.single.headers['idempotency-key'], '"abort-key"');
  });
}
