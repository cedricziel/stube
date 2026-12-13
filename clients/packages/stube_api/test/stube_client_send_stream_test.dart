import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:http/io_client.dart';
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

/// A source that generates [total] bytes on demand and records what happened to it.
class _Source {
  _Source({this.total = 1 << 30, this.failAfter});

  final int total;
  static const chunk = 64 * 1024;
  final int? failAfter;
  int produced = 0;
  bool listened = false;
  bool cancelled = false;

  Stream<List<int>> get stream async* {
    listened = true;
    try {
      while (produced < total) {
        if (failAfter != null && produced >= failAfter!) {
          throw StateError('disk went away');
        }
        final size = chunk < total - produced ? chunk : total - produced;
        produced += size;
        yield Uint8List(size);
      }
    } finally {
      cancelled = true;
    }
  }
}

class _Auth implements AuthHandler {
  int refreshCalls = 0;

  @override
  String? get accessToken => 'expired';

  @override
  Future<String?> refresh() async {
    refreshCalls++;
    return null;
  }

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {}
}

/// A loopback server for the tests that need a real socket.
class _Server {
  _Server(this.http);

  final HttpServer http;
  final requests = <HttpRequest>[];

  static Future<_Server> start(
    FutureOr<void> Function(HttpRequest request) handler,
  ) async {
    final server = _Server(
      await HttpServer.bind(InternetAddress.loopbackIPv4, 0),
    );
    server.http.listen((request) {
      server.requests.add(request);
      unawaited(Future.sync(() => handler(request)).catchError((Object _) {}));
    });
    return server;
  }

  /// A server that answers 204 once it has read the whole body.
  static Future<_Server> draining() => start((request) async {
    await request.drain<void>();
    request.response.statusCode = 204;
    await request.response.close();
  });

  /// A server that accepts the request and never reads its body.
  static Future<_Server> stalled() =>
      start((request) => Completer<void>().future);

  int get port => http.port;
}

StubeClient _real(int port) => StubeClient(
  baseUrl: Uri.parse('http://127.0.0.1:$port'),
  bearerToken: () => 'tok',
  httpClient: IOClient(),
);

Future<void> _until(bool Function() done) async {
  for (var i = 0; i < 100 && !done(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
}

void main() {
  _Server? server;
  tearDown(() async {
    await server?.http.close(force: true);
    server = null;
  });

  test('send_does_not_read_the_body_before_the_client_pipes_it', () async {
    final source = _Source(total: 4);
    var listenedDuringWait = true;
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: MockClient.streaming((request, body) async {
        await Future<void>.delayed(const Duration(milliseconds: 100));
        listenedDuringWait = source.listened;
        await body.drain<void>();
        return http.StreamedResponse(const Stream.empty(), 204);
      }),
    );

    await client.send(
      'PATCH',
      '/api/v1/uploads/abc',
      body: source.stream,
      contentLength: 4,
    );

    expect(listenedDuringWait, isFalse);
    expect(source.produced, 4);
  });

  test('send_does_not_open_the_source_when_the_connection_fails', () async {
    final probe = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = probe.port;
    await probe.close();
    final source = _Source(total: 1024);

    await expectLater(
      _real(port).send(
        'PATCH',
        '/api/v1/uploads/abc',
        body: source.stream,
        contentLength: 1024,
      ),
      throwsA(isA<http.ClientException>()),
    );

    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(source.listened, isFalse);
    expect(source.produced, 0);
  });

  test('send_applies_backpressure_to_a_stalled_server', () async {
    server = await _Server.stalled();
    const total = 256 * 1024 * 1024;
    final source = _Source(total: total);
    final abort = Completer<void>();
    final sent = _real(server!.port).send(
      'PATCH',
      '/api/v1/uploads/abc',
      body: source.stream,
      contentLength: total,
      abortTrigger: abort.future,
    );
    final failure = expectLater(sent, throwsA(isA<http.ClientException>()));

    await Future<void>.delayed(const Duration(seconds: 1));

    expect(source.listened, isTrue);
    expect(
      source.produced,
      lessThan(64 * 1024 * 1024),
      reason: 'a stalled socket must stop the source, not buffer it',
    );
    abort.complete();
    await failure;
  });

  test(
    'send_abort_before_the_response_cancels_the_socket_and_the_source',
    () async {
      server = await _Server.stalled();
      final source = _Source();
      final abort = Completer<void>();
      final sent = _real(server!.port).send(
        'PATCH',
        '/api/v1/uploads/abc',
        body: source.stream,
        contentLength: 1 << 30,
        abortTrigger: abort.future,
      );
      final failure = expectLater(
        sent,
        throwsA(isA<http.RequestAbortedException>()),
      );
      await _until(() => source.produced > 0);

      abort.complete();
      await failure;

      await _until(() => source.cancelled);
      expect(source.cancelled, isTrue);
    },
  );

  test('send_surfaces_a_source_error', () async {
    server = await _Server.draining();
    final source = _Source(total: 1 << 20, failAfter: 128 * 1024);

    await expectLater(
      _real(server!.port)
          .send(
            'PATCH',
            '/api/v1/uploads/abc',
            body: source.stream,
            contentLength: 1 << 20,
          )
          .timeout(const Duration(seconds: 10)),
      throwsA(
        isA<StateError>().having((e) => e.message, 'message', 'disk went away'),
      ),
    );
  });

  test(
    'send_fails_when_the_source_is_shorter_than_its_content_length',
    () async {
      server = await _Server.draining();

      await expectLater(
        _real(server!.port)
            .send(
              'PATCH',
              '/api/v1/uploads/abc',
              body: _Source(total: 3).stream,
              contentLength: 10,
            )
            .timeout(const Duration(seconds: 10)),
        throwsA(isA<http.ClientException>()),
      );
    },
  );

  test(
    'send_fails_when_the_source_is_longer_than_its_content_length',
    () async {
      server = await _Server.draining();

      await expectLater(
        _real(server!.port)
            .send(
              'PATCH',
              '/api/v1/uploads/abc',
              body: _Source(total: 10).stream,
              contentLength: 3,
            )
            .timeout(const Duration(seconds: 10)),
        throwsA(isA<http.ClientException>()),
      );
    },
  );

  test('send_refuses_framing_headers', () async {
    var requests = 0;
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: MockClient.streaming((request, body) async {
        requests++;
        return http.StreamedResponse(const Stream.empty(), 204);
      }),
    );

    for (final name in [
      'Content-Length',
      'transfer-ENCODING',
      'Connection',
      'EXPECT',
      'Te',
      'upgrade',
    ]) {
      await expectLater(
        client.send(
          'PATCH',
          '/x',
          headers: {name: '1'},
          body: Stream.value([1]),
          contentLength: 1,
        ),
        throwsA(isA<ArgumentError>()),
        reason: name,
      );
    }
    expect(requests, 0);
  });

  test('send_does_not_replay_a_body_when_refresh_returns_null', () async {
    final seen = <http.BaseRequest>[];
    final auth = _Auth();
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      auth: auth,
      httpClient: MockClient.streaming((request, body) async {
        seen.add(request);
        await body.drain<void>();
        return http.StreamedResponse(
          Stream.value(
            '{"type":"urn:stube:problem:unauthenticated","title":"no","status":401}'
                .codeUnits,
          ),
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }),
    );

    await expectLater(
      client.send(
        'PATCH',
        '/api/v1/uploads/abc',
        body: Stream.value([1, 2]),
        contentLength: 2,
      ),
      throwsA(isA<StubeProblem>()),
    );

    expect(auth.refreshCalls, 1);
    expect(seen, hasLength(1));
  });

  test('send_keeps_redirects_off_on_lazy_and_abortable_requests', () async {
    final seen = <http.BaseRequest>[];
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: MockClient.streaming((request, body) async {
        seen.add(request);
        await body.drain<void>();
        return http.StreamedResponse(const Stream.empty(), 204);
      }),
    );

    await client.send('PATCH', '/x', body: Stream.value([1]), contentLength: 1);
    await client.send(
      'PATCH',
      '/x',
      body: Stream.value([1]),
      contentLength: 1,
      abortTrigger: Completer<void>().future,
    );
    await client.send('HEAD', '/x', abortTrigger: Completer<void>().future);

    expect(seen, hasLength(3));
    for (final request in seen) {
      expect(request.followRedirects, isFalse);
      expect(request.maxRedirects, 0);
    }
  });
}
