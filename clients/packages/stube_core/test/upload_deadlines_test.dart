import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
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

const _tiny = UploadTimeouts(
  request: Duration(milliseconds: 20),
  chunkBase: Duration(milliseconds: 20),
  abortGrace: Duration(milliseconds: 20),
);

void main() {
  late FakeUploadServer server;
  late BytesSource source;
  late InMemoryUploadStateStore store;

  ResumableUploader uploader({
    UploadTimeouts timeouts = _tiny,
    http.Client? client,
  }) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: client ?? AbortAwareClient(server.client),
    ),
    store: store,
    chunkBytes: 4,
    newIdempotencyKey: () => 'key',
    timeouts: timeouts,
  );

  Future<UploadResult> run({
    UploadTimeouts timeouts = _tiny,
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
    const defaults = UploadTimeouts();

    expect(defaults.request, const Duration(seconds: 60));
    expect(defaults.abortGrace, const Duration(seconds: 15));
    expect(defaults.chunk(0), const Duration(seconds: 60));
    expect(defaults.chunk(8 * 1024 * 1024), const Duration(seconds: 60 + 256));
    expect(defaults.chunk(32 * 1024), const Duration(seconds: 61));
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
          timeouts: const UploadTimeouts(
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
          timeouts: const UploadTimeouts(request: Duration(seconds: 30)),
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
        client: StubeClient(baseUrl: base, httpClient: uploadHttpClient()),
        store: store,
        chunkBytes: 4,
        timeouts: const UploadTimeouts(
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

    test('upload_http_client_has_a_finite_connect_timeout', () async {
      final result = await ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('http://10.255.255.1:81'),
          httpClient: uploadHttpClient(
            connectTimeout: const Duration(milliseconds: 50),
          ),
        ),
        store: store,
        timeouts: const UploadTimeouts(request: Duration(seconds: 30)),
      ).upload(itemKey: 'item', blake3: _hash, size: 4, source: source);

      expect((result as UploadFailure).kind, UploadFailureKind.network);
    }, timeout: const Timeout(Duration(seconds: 10)));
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
        return controller.close();
      },
    );
    return controller.stream;
  }
}
