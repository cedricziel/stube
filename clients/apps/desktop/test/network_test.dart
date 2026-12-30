import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient, StubeProblem;
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;
import 'pair_test.dart' show id, owner;

const _stall = Duration(milliseconds: 400);

BoundClient _bound(
  http.Client transport, {
  Duration stall = _stall,
  Future<(String?, String?)> Function()? current,
}) => BoundClient(
  transport,
  current ?? () async => ('token', 'home'),
  'home',
  stall: stall,
);

Future<({int port, Future<void> closed, int Function() requests})> _stalledPeer(
  String? reply,
) async {
  final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
  Socket? peer;
  final closed = Completer<void>();
  var requests = 0;
  addTearDown(() async {
    peer?.destroy();
    await server.close();
  });
  void finished() {
    if (!closed.isCompleted) closed.complete();
  }

  server.listen((socket) {
    peer = socket;
    requests++;
    var answered = false;
    socket.listen(
      (data) {
        if (answered || !latin1.decode(data).contains('\r\n\r\n')) return;
        answered = true;
        if (reply == null) return;
        socket.add(utf8.encode(reply));
        unawaited(socket.flush().catchError((_) {}));
      },
      onDone: finished,
      onError: (_) => finished(),
    );
  });
  return (port: server.port, closed: closed.future, requests: () => requests);
}

void main() {
  test('real_broken_tls_is_transient_and_keeps_pairing', () async {
    final raw = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(raw.close);
    raw.listen((socket) => socket.destroy());
    final client = http.Client();
    addTearDown(client.close);

    Object? failure;
    try {
      await client.get(Uri.parse('https://127.0.0.1:${raw.port}/'));
      fail('a broken TLS handshake must fail');
    } on Object catch (error) {
      failure = error;
    }
    expect(failure, isA<HandshakeException>());
    expect(transientSyncFailure(failure), isTrue);

    final home = Directory.systemTemp.createTempSync();
    addTearDown(() => home.deleteSync(recursive: true));
    final local = Directory('${home.path}/docs')..createSync();
    File('${home.path}/pair.json').writeAsStringSync(
      jsonEncode({
        'owner': owner,
        'folder': folder,
        'path': local.path,
        'entries': <String, dynamic>{},
      }),
    );
    final paired = Pair(
      home,
      StubeClient(
        baseUrl: Uri.parse('https://127.0.0.1:${raw.port}'),
        httpClient: client,
      ),
      owner,
    );
    await watchOnce(paired);
    expect(File('${home.path}/pair.json').existsSync(), isTrue);
    expect(local.existsSync(), isTrue);
  });

  test('certificate_verification_failure_is_terminal', () {
    const failure = HandshakeException(
      'Handshake error in client',
      OSError('CERTIFICATE_VERIFY_FAILED: self signed certificate', -1),
    );
    expect(transientSyncFailure(failure), isFalse);
  });

  test('access_and_draft_failures_are_terminal', () {
    for (final error in [
      const StubeProblem(
        type: 'urn:stube:problem:unauthenticated',
        title: 'Sign in',
        status: 401,
      ),
      const StubeProblem(
        type: 'urn:stube:problem:forbidden',
        title: 'Forbidden',
        status: 403,
      ),
      const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Not found',
        status: 404,
      ),
      SignedOut(),
      StateError('Damaged pending draft'),
    ]) {
      expect(transientSyncFailure(error), isFalse);
    }
  });

  test('stalled_headers_close_the_connection', () async {
    final peer = await _stalledPeer(null);
    final transport = http.Client();
    addTearDown(transport.close);
    await expectLater(
      _bound(transport).get(Uri.parse('http://127.0.0.1:${peer.port}/')),
      throwsA(isA<http.RequestAbortedException>()),
    );
    await peer.closed.timeout(const Duration(seconds: 2));
  }, timeout: const Timeout(Duration(seconds: 5)));

  test('stalled_body_closes_the_connection', () async {
    final peer = await _stalledPeer(
      'HTTP/1.1 200 OK\r\ncontent-length: 20\r\n\r\nab',
    );
    final transport = http.Client();
    addTearDown(transport.close);
    await expectLater(
      _bound(transport).get(Uri.parse('http://127.0.0.1:${peer.port}/')),
      throwsA(isA<http.RequestAbortedException>()),
    );
    await peer.closed.timeout(const Duration(seconds: 2));
  }, timeout: const Timeout(Duration(seconds: 5)));

  test('slow_body_that_moves_is_not_cut', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    server.listen((request) async {
      request.response
        ..contentLength = 8
        ..bufferOutput = false;
      for (final byte in utf8.encode('abcdefgh')) {
        request.response.add([byte]);
        await request.response.flush();
        await Future<void>.delayed(const Duration(milliseconds: 80));
      }
      await request.response.close();
    });
    final transport = http.Client();
    addTearDown(transport.close);
    final watch = Stopwatch()..start();
    final response = await _bound(transport)
        .get(Uri.parse('http://127.0.0.1:${server.port}/'));
    watch.stop();
    expect(response.body, 'abcdefgh');
    expect(watch.elapsed, greaterThan(_stall));
  });

  test('stalled_tls_handshake_returns', () async {
    final peer = await _stalledPeer(null);
    final transport = http.Client();
    addTearDown(transport.close);
    await expectLater(
      _bound(transport).get(Uri.parse('https://127.0.0.1:${peer.port}/')),
      throwsA(isA<http.RequestAbortedException>()),
    );
  }, timeout: const Timeout(Duration(seconds: 5)));

  test('upload_requests_pass_through', () async {
    final trigger = Completer<void>();
    final request = http.AbortableRequest(
      'PUT',
      Uri.parse('http://127.0.0.1:1/upload'),
      abortTrigger: trigger.future,
    )..body = 'chunk';
    http.BaseRequest? seen;
    final transport = MockClient.streaming((received, _) async {
      seen = received;
      await (received as http.Abortable).abortTrigger!;
      throw http.RequestAbortedException(received.url);
    });
    var finished = false;
    final future = _bound(transport).send(request);
    unawaited(
      future.then<void>(
        (_) => finished = true,
        onError: (Object _) => finished = true,
      ),
    );
    await Future<void>.delayed(_stall * 3);
    expect(finished, isFalse);
    expect(seen, same(request));
    expect(request.headers['Authorization'], 'Bearer token');
    trigger.complete();
    await expectLater(future, throwsA(isA<http.RequestAbortedException>()));
  });

  test('streamed_body_without_trigger_is_copied', () async {
    final source = http.StreamedRequest(
      'POST',
      Uri.parse('http://home.example/upload'),
    );
    source.sink.add(utf8.encode('bytes'));
    unawaited(source.sink.close());
    final transport = MockClient.streaming((request, body) async {
      expect(await body.toBytes(), utf8.encode('bytes'));
      return http.StreamedResponse(Stream.value(utf8.encode('ok')), 200);
    });
    final response = await _bound(transport).send(source);
    expect(await response.stream.bytesToString(), 'ok');
  });

  test('slow_token_step_is_not_timed', () async {
    final transport = MockClient((_) async => http.Response('ok', 200));
    final response = await _bound(
      transport,
      current: () async {
        await Future<void>.delayed(_stall * 2);
        return ('token', 'home');
      },
    ).get(Uri.parse('http://home.example/'));
    expect(response.body, 'ok');
  });

  test('cancel_and_pause_reach_the_source', () async {
    final cancelSource = StreamController<List<int>>();
    var canceled = false;
    cancelSource.onCancel = () => canceled = true;
    final pauseSource = StreamController<List<int>>();
    var pauses = 0;
    var resumes = 0;
    pauseSource.onPause = () => pauses++;
    pauseSource.onResume = () => resumes++;
    addTearDown(() {
      if (!cancelSource.isClosed) unawaited(cancelSource.close());
      if (!pauseSource.isClosed) unawaited(pauseSource.close());
    });
    final transport = MockClient.streaming((request, _) async {
      return http.StreamedResponse(
        request.url.path == '/cancel'
            ? cancelSource.stream
            : pauseSource.stream,
        200,
      );
    });
    final client = _bound(transport);
    final canceledResponse = await client.send(
      http.Request('GET', Uri.parse('http://home.example/cancel')),
    );
    final subscription = canceledResponse.stream.listen((_) {});
    await subscription.cancel();
    expect(canceled, isTrue);

    final pausedResponse = await client.send(
      http.Request('GET', Uri.parse('http://home.example/pause')),
    );
    final chunks = <int>[];
    final got = Completer<void>();
    final finished = Completer<void>();
    final listener = pausedResponse.stream.listen(
      (data) {
        chunks.addAll(data);
        if (chunks.length >= 2 && !got.isCompleted) got.complete();
      },
      onError: (Object error) => fail('$error'),
      onDone: () => finished.complete(),
    );
    listener.pause();
    await Future<void>.delayed(_stall * 3);
    expect(pauses, greaterThan(0));
    expect(finished.isCompleted, isFalse);
    pauseSource.add([1, 2]);
    listener.resume();
    await got.future.timeout(const Duration(seconds: 2));
    expect(resumes, greaterThan(0));
    pauseSource.add([3]);
    await pauseSource.close();
    await finished.future.timeout(const Duration(seconds: 2));
    await listener.cancel();
    expect(chunks, [1, 2, 3]);
  });

  test('stalled_denial_body_stays_terminal', () async {
    for (final (status, slug) in const [
      (401, 'unauthenticated'),
      (403, 'forbidden'),
      (404, 'not-found'),
    ]) {
      final peer = await _stalledPeer(
        'HTTP/1.1 $status $slug\r\n'
        'content-type: application/problem+json\r\n'
        'content-length: 100\r\n\r\n'
        '{"type":',
      );
      final transport = http.Client();
      addTearDown(transport.close);
      final client = StubeClient(
        baseUrl: Uri.parse('http://127.0.0.1:${peer.port}'),
        httpClient: _bound(transport),
      );
      Object? failure;
      try {
        await client.put<Object?>(
          '/api/files/v1/files/${id.split(':').last}/content',
          body: {'blob': 'x'},
          idempotencyKey: 'denial-$status',
        );
        fail('a denial must fail');
      } on Object catch (error) {
        failure = error;
      }
      expect(failure, isA<StubeProblem>());
      final problem = failure as StubeProblem;
      expect(problem.status, status);
      expect(problem.type, 'urn:stube:problem:$slug');
      expect(transientSyncFailure(problem), isFalse);
      expect(peer.requests(), 1);
      await peer.closed.timeout(const Duration(seconds: 2));
    }
  }, timeout: const Timeout(Duration(seconds: 10)));
}
