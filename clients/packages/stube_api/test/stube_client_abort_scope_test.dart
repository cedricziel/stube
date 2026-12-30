import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

/// A transport that answers only when [gate] opens, and drops the request when its abort
/// trigger completes first, as a real client closes the connection.
class _AbortTransport extends http.BaseClient {
  final gate = Completer<void>();
  final arrived = Completer<void>();
  final requests = <http.BaseRequest>[];
  var dropped = 0;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    requests.add(request);
    if (!arrived.isCompleted) arrived.complete();
    final aborted = request is http.Abortable ? request.abortTrigger : null;
    final first = await Future.any<String>([
      gate.future.then((_) => 'answer'),
      if (aborted != null) aborted.then((_) => 'aborted'),
    ]);
    if (first == 'aborted') {
      dropped++;
      throw http.RequestAbortedException(request.url);
    }
    return http.StreamedResponse(
      Stream.value(utf8.encode('{"ok":true}')),
      200,
      headers: {'content-type': 'application/json'},
    );
  }
}

void main() {
  test('scoped_abort_cancels_the_transport_request', () async {
    final transport = _AbortTransport();
    final abort = Completer<void>();
    final client = StubeClient(
      baseUrl: Uri.parse('https://stube.test'),
      httpClient: transport,
      bearerToken: () => 'token',
    ).withAbortTrigger(abort.future);

    final pending = TablesApi(client)
        .readTable(id: '018f0f3e-8b2a-7c11-9a4d-6d10a2b30001');
    final outcome = expectLater(
      pending,
      throwsA(isA<http.RequestAbortedException>()),
    );
    await transport.arrived.future;
    abort.complete();
    await outcome;

    expect(transport.requests, hasLength(1));
    expect(transport.requests.single.headers['authorization'], 'Bearer token');
    expect(transport.dropped, 1);
  });

  test('scoped_client_keeps_a_prior_default_abort_trigger', () async {
    final transport = _AbortTransport();
    final prior = Completer<void>();
    final local = Completer<void>();
    final client = StubeClient(
      baseUrl: Uri.parse('https://stube.test'),
      httpClient: transport,
      defaultAbortTrigger: prior.future,
    ).withAbortTrigger(local.future);

    final pending = client.get<Object?>('/api/v1/search');
    final outcome = expectLater(
      pending,
      throwsA(isA<http.RequestAbortedException>()),
    );
    await transport.arrived.future;
    prior.complete();
    await outcome;

    expect(local.isCompleted, isFalse);
    expect(transport.dropped, 1);
  });

  test('scoped_client_does_not_bypass_for_mutation_restrictions', () async {
    final requests = <http.Request>[];
    final keys = <String?>[];
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      httpClient: MockClient((request) async {
        requests.add(request);
        keys.add(request.headers['idempotency-key']);
        return http.Response(
          jsonEncode({
            'fields': <Object?>[],
            'id': '018f0f3e-8b2a-7c11-9a4d-6d10a2b30001',
            'revision': 1,
            'role': 'owner',
            'title': 'Inventory',
          }),
          201,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    final mutation = client.forMutation('scoped-key');
    final scoped = mutation.withAbortTrigger(Completer<void>().future);

    await expectLater(
      scoped.send('POST', '/api/tables/v1/tables'),
      throwsA(isA<UnsupportedError>()),
    );
    await TablesApi(scoped)
        .createTable(body: const TableTitle(title: 'Inventory'));
    await expectLater(
      TablesApi(mutation).createTable(body: const TableTitle(title: 'Second')),
      throwsA(isA<StateError>()),
    );

    expect(requests, hasLength(1));
    expect(keys, ['"scoped-key"']);
  });
}
