import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

/// A transport that answers a request only when its [gate] opens, and drops it when the request
/// is aborted first, as a real client closes the connection.
class _Transport extends http.BaseClient {
  final gate = Completer<void>();
  final requests = <http.BaseRequest>[];
  var dropped = 0;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    requests.add(request);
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
  StubeClient clientOver(http.Client transport) => StubeClient(
    baseUrl: Uri.parse('https://stube.test'),
    httpClient: transport,
    bearerToken: () => 'token',
  );

  test('a_get_aborted_before_its_answer_closes_the_request', () async {
    final transport = _Transport();
    final abort = Completer<void>();
    final pending = clientOver(transport)
        .get<Object?>('/api/v1/search', abortTrigger: abort.future);
    final outcome = expectLater(
      pending,
      throwsA(isA<http.RequestAbortedException>()),
    );
    await Future<void>.delayed(Duration.zero);
    abort.complete();
    await outcome;
    expect(transport.dropped, 1);
  });

  test('aborting_a_client_does_not_retry_a_stalled_report', () async {
    final transport = _Transport();
    final abort = Completer<void>();
    final client = StubeClient(
      baseUrl: Uri.parse('https://stube.test'),
      httpClient: transport,
      defaultAbortTrigger: abort.future,
    );
    final outcome = expectLater(
      client.post<void>('/report'),
      throwsA(isA<http.RequestAbortedException>()),
    );
    abort.complete();
    await outcome;
    expect(transport.requests, hasLength(1));
    expect(transport.dropped, 1);
  });

  test('a_get_without_a_trigger_is_an_ordinary_request', () async {
    final transport = _Transport()..gate.complete();
    final body = await clientOver(transport).get<Object?>('/api/v1/search');
    expect(body, {'ok': true});
    expect(transport.requests.single, isNot(isA<http.Abortable>()));
  });

  test('a_get_whose_trigger_never_fires_gets_its_answer', () async {
    final transport = _Transport()..gate.complete();
    final body = await clientOver(transport)
        .get<Object?>('/api/v1/search', abortTrigger: Completer<void>().future);
    expect(body, {'ok': true});
  });
}
