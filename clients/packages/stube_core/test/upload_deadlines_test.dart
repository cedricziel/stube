import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/src/upload/http_client.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// A response that never comes.
Future<http.StreamedResponse> _hang() =>
    Completer<http.StreamedResponse>().future;

final _tiny = UploadTimeouts(
  request: Duration(milliseconds: 20),
  chunkBase: Duration(milliseconds: 20),
  abortGrace: Duration(milliseconds: 20),
);

/// Closes [client] when the test ends.
http.Client _closing(http.Client client) {
  addTearDown(client.close);
  return client;
}

void main() {
  late FakeUploadServer server;
  late BytesSource source;
  late InMemoryUploadStateStore store;

  ResumableUploader uploader({UploadTimeouts? timeouts, http.Client? client}) =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: client ?? AbortAwareClient(server.client),
        ),
        store: store,
        chunkBytes: 4,
        newIdempotencyKey: () => 'key',
        timeouts: timeouts ?? _tiny,
      );

  Future<UploadResult> run({
    UploadTimeouts? timeouts,
    Future<void>? cancel,
    http.Client? client,
  }) => uploader(timeouts: timeouts, client: client).upload(
    itemKey: 'item',
    blake3: _hash,
    size: 10,
    source: source,
    cancel: cancel,
  );

  setUp(() {
    server = FakeUploadServer();
    source = BytesSource(_bytes);
    store = InMemoryUploadStateStore();
  });

  test('upload_timeouts_defaults_and_the_chunk_formula', () {
    final defaults = UploadTimeouts();

    expect(defaults.request, const Duration(seconds: 60));
    expect(defaults.abortGrace, const Duration(seconds: 15));
    expect(defaults.chunk(0), const Duration(seconds: 60));
    expect(defaults.chunk(8 * 1024 * 1024), const Duration(seconds: 60 + 256));
    expect(defaults.chunk(32 * 1024), const Duration(seconds: 61));
  });

  test('upload_timeouts_must_be_positive_also_in_a_release_build', () {
    final invalid = <UploadTimeouts Function()>[
      () => UploadTimeouts(request: Duration.zero),
      () => UploadTimeouts(chunkBase: const Duration(seconds: -1)),
      () => UploadTimeouts(abortGrace: Duration.zero),
      () => UploadTimeouts(probe: Duration.zero),
      () => UploadTimeouts(store: const Duration(seconds: -1)),
      () => UploadTimeouts(chunkBytesPerSecond: 0),
      () => UploadTimeouts(chunkBytesPerSecond: -5),
    ];
    for (final make in invalid) {
      expect(make, throwsArgumentError);
    }
  });

  group('a deadline', () {
    test('ends_a_request_the_transport_cannot_abort_after_the_grace', () async {
      server.intercept = (r) =>
          r.path.endsWith('/blobs/check') ? _hang() : null;
      final watch = Stopwatch()..start();

      final result = await run(client: server.client);

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      expect(result.retryable, isTrue);
      expect(watch.elapsedMilliseconds, lessThan(2000));
    });

    test(
      'a_settling_abort_ends_the_request_before_the_grace_runs_out',
      () async {
        server.intercept = (r) => _creation(r) ? _hang() : null;
        final watch = Stopwatch()..start();

        final result = await run(
          timeouts: UploadTimeouts(
            request: Duration(milliseconds: 20),
            abortGrace: Duration(seconds: 30),
          ),
        );

        expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
        expect(server.requests('POST').where(_creation), hasLength(4));
        expect(watch.elapsedMilliseconds, lessThan(5000));
        expect(await store.load('item'), isNotNull);
      },
    );

    test(
      'a_timed_out_append_is_mended_with_a_head_never_a_body_replay',
      () async {
        var patches = 0;
        server.intercept = (r) =>
            r.method == 'PATCH' && ++patches == 1 ? _hang() : null;

        final result = await run();

        expect(result, isA<UploadCompleted>());
        expect(server.seen.skip(1).map((r) => r.method).take(4), [
          'POST',
          'PATCH',
          'HEAD',
          'PATCH',
        ]);
        expect(server.stored(uploadId(1)), _bytes);
        expect(source.opens.first, (0, 4));
      },
    );
  });

  group('cancellation', () {
    test(
      'caller_cancel_is_cancelled_not_timed_out_and_sends_nothing_more',
      () async {
        final cancel = Completer<void>();
        server.intercept = (r) {
          if (_creation(r)) {
            Timer(const Duration(milliseconds: 5), cancel.complete);
            return _hang();
          }
          return null;
        };

        final result = await run(
          cancel: cancel.future,
          timeouts: UploadTimeouts(request: Duration(seconds: 30)),
        );

        expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
        expect(server.requests('POST').where(_creation), hasLength(1));
        expect(server.requests('PATCH'), isEmpty);
        expect(await store.load('item'), isNotNull);
      },
    );
  });

  group('over a real socket', () {
    late HttpServer http1;
    late Uri base;
    var patchesSeen = 0;
    var patchesClosed = 0;

    setUp(() async {
      patchesSeen = 0;
      patchesClosed = 0;
      http1 = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      base = Uri.parse('http://127.0.0.1:${http1.port}');
      http1.listen((request) async {
        final path = request.uri.path;
        if (path.endsWith('/blobs/check')) {
          await request.drain<void>();
          request.response
            ..headers.contentType = ContentType.json
            ..write(
              jsonEncode({
                'present': <Object>[],
                'absent': [_hash],
              }),
            );
          await request.response.close();
        } else if (request.method == 'HEAD') {
          request.response
            ..statusCode = 204
            ..headers.set('upload-offset', '0')
            ..headers.set('upload-complete', '?0')
            ..headers.set('upload-length', '4')
            ..headers.set('upload-limit', 'max-size=4, max-age=60');
          await request.response.close();
        } else {
          patchesSeen++;
          request.listen((_) {}, onError: (Object _) => patchesClosed++);
        }
      });
    });

    tearDown(() => http1.close(force: true));

    test('a_deadline_closes_the_socket_and_cancels_the_source', () async {
      var cancelled = 0;
      final stalled = _StalledSource(() => cancelled++);
      await store.save(
        'item',
        UploadState(
          blake3: _hash,
          size: 4,
          idempotencyKey: 'k',
          uploadPath: _route(1),
        ),
      );

      final result = await ResumableUploader(
        client: StubeClient(
          baseUrl: base,
          httpClient: _closing(uploadHttpClient()),
        ),
        store: store,
        chunkBytes: 4,
        timeouts: UploadTimeouts(
          request: Duration(seconds: 5),
          chunkBase: Duration(milliseconds: 60),
        ),
      ).upload(itemKey: 'item', blake3: _hash, size: 4, source: stalled);

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(cancelled, 4, reason: 'every stalled source was cancelled');
      expect(patchesSeen, 4, reason: 'one append and three recoveries');
      expect(
        patchesClosed,
        patchesSeen,
        reason: 'the server saw each socket close',
      );
    });

    test('upload_http_client_has_a_finite_connect_timeout', () {
      final byDefault = createUploadIoClient();
      final chosen = createUploadIoClient(
        connectTimeout: const Duration(seconds: 3),
      );
      addTearDown(() {
        byDefault.close(force: true);
        chosen.close(force: true);
      });

      expect(byDefault.connectionTimeout, const Duration(seconds: 15));
      expect(chosen.connectionTimeout, const Duration(seconds: 3));
    });

    test(
      'a_connection_that_never_opens_fails_at_the_connect_timeout',
      () async {
        final io =
            createUploadIoClient(
                connectTimeout: const Duration(milliseconds: 50),
              )
              ..connectionFactory = (uri, proxyHost, proxyPort) async =>
                  ConnectionTask.fromSocket(Completer<Socket>().future, () {});

        addTearDown(() => io.close(force: true));

        await expectLater(
          io.getUrl(Uri.parse('http://127.0.0.1:1/')),
          throwsA(isA<SocketException>()),
        );
      },
      timeout: const Timeout(Duration(seconds: 5)),
    );

    test('a_caller_cancel_closes_the_socket_and_cancels_the_source', () async {
      var cancelled = 0;
      final cancel = Completer<void>();
      Timer(const Duration(milliseconds: 100), cancel.complete);
      await store.save(
        'item',
        UploadState(
          blake3: _hash,
          size: 4,
          idempotencyKey: 'k',
          uploadPath: _route(1),
        ),
      );

      final result =
          await ResumableUploader(
            client: StubeClient(
              baseUrl: base,
              httpClient: _closing(uploadHttpClient()),
            ),
            store: store,
            chunkBytes: 4,
            timeouts: UploadTimeouts(request: Duration(seconds: 5)),
          ).upload(
            itemKey: 'item',
            blake3: _hash,
            size: 4,
            source: _StalledSource(() => cancelled++),
            cancel: cancel.future,
          );

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(cancelled, 1, reason: 'the source was cancelled');
      expect(patchesSeen, 1);
      expect(patchesClosed, 1, reason: 'the server saw the socket close');
    });
  });
}

/// A source that yields two bytes and then waits for ever, counting each cancellation.
class _StalledSource implements UploadSource {
  _StalledSource(this._onCancel);

  final void Function() _onCancel;

  @override
  Stream<List<int>> open(int offset, int length) {
    late final StreamController<List<int>> controller;
    controller = StreamController<List<int>>(
      onListen: () => controller.add([1, 2]),
      onCancel: () {
        _onCancel();
        // Not returned: the cancel would wait for a `done` that waits for the cancel.
        unawaited(controller.close());
      },
    );
    return controller.stream;
  }
}
