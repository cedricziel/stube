import 'dart:async';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// A store that notes every write and whether the call had returned by then.
class _WatchedStore extends InMemoryUploadStateStore {
  var returned = false;
  var writesAfterReturn = 0;

  @override
  Future<void> save(String itemKey, UploadState state) {
    if (returned) writesAfterReturn++;
    return super.save(itemKey, state);
  }

  @override
  Future<void> clear(String itemKey) {
    if (returned) writesAfterReturn++;
    return super.clear(itemKey);
  }
}

/// A source whose first open yields [script] with a pause before each chunk; later opens
/// read the bytes at once. A `null` pause stalls for ever.
class _PacedSource implements UploadSource {
  _PacedSource(this.bytes, {required this.pauses, this.pacedOpens = 1});

  final List<int> bytes;
  final List<Duration?> pauses;
  final int pacedOpens;
  var opens = 0;

  @override
  Stream<List<int>> open(int offset, int length) {
    final paced = opens++ < pacedOpens;
    final data = bytes.sublist(offset, offset + length);
    if (!paced) return Stream.value(data);
    late final StreamController<List<int>> controller;
    Timer? timer;
    var index = 0;
    void next() {
      if (index >= data.length) {
        controller.close();
        return;
      }
      final pause = pauses[index % pauses.length];
      if (pause == null) return;
      timer = Timer(pause, () {
        controller.add([data[index++]]);
        next();
      });
    }

    controller = StreamController<List<int>>(
      onListen: next,
      onCancel: () => timer?.cancel(),
    );
    return controller.stream;
  }
}

/// A transport that only starts to read an append's body after [delay].
class _SlowToPull extends http.BaseClient {
  _SlowToPull(this._inner, this._delay);

  final http.Client _inner;
  final Duration _delay;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request.method == 'PATCH') await Future<void>.delayed(_delay);
    return _inner.send(request);
  }
}

void main() {
  late FakeUploadServer server;
  late _WatchedStore store;

  ResumableUploader uploader(
    UploadTimeouts timeouts, {
    http.Client Function(http.Client)? around,
  }) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: AbortAwareClient(
        around?.call(server.client) ?? server.client,
      ),
    ),
    store: store,
    chunkBytes: 10,
    newIdempotencyKey: () => 'key',
    timeouts: timeouts,
  );

  setUp(() {
    server = FakeUploadServer();
    store = _WatchedStore();
  });

  group('the no-progress watchdog', () {
    final watchdog = UploadTimeouts(
      noProgress: Duration(milliseconds: 80),
      abortGrace: Duration(milliseconds: 20),
    );

    test(
      'a_stalled_append_is_aborted_as_timed_out_and_resumes_with_a_head',
      () async {
        final source = _PacedSource(_bytes, pauses: [Duration.zero, null]);

        final result = await uploader(watchdog)
            .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

        expect(result, isA<UploadCompleted>());
        expect(
          server.seen.skip(1).map((r) => r.method).take(4),
          ['POST', 'HEAD', 'PATCH'],
          reason: 'the stalled body never finished, so the server is asked where it is',
        );
        expect(source.opens, 2);
        expect(server.stored(uploadId(1)), _bytes);
      },
    );

    test(
      'a_slow_upload_that_keeps_moving_is_not_aborted_past_the_watchdog',
      () async {
        // 10 bytes, one every 20 ms: 200 ms in all, more than twice the 80 ms watchdog.
        final source = _PacedSource(
          _bytes,
          pauses: [const Duration(milliseconds: 20)],
        );

        final result = await uploader(watchdog)
            .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(1));
        expect(server.requests('HEAD'), isEmpty);
      },
    );
  });

  group('the watchdog measures the flow of the body only', () {
    // The watchdog is 80 ms and the chunk deadline 30 s; each wait below is 240 ms.
    final slowAnswer = UploadTimeouts(
      noProgress: Duration(milliseconds: 80),
      chunkBase: Duration(seconds: 30),
      abortGrace: Duration(milliseconds: 20),
    );
    const wait = Duration(milliseconds: 240);

    test(
      'a_final_answer_after_the_body_but_within_the_chunk_deadline_completes',
      () async {
        server.intercept = (r) => r.method == 'PATCH'
            ? Future<http.StreamedResponse?>.delayed(wait)
            : null;
        final source = BytesSource(_bytes);

        final result = await uploader(slowAnswer)
            .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(1));
        expect(server.requests('HEAD'), isEmpty);
        expect(source.opens, hasLength(1));
      },
    );

    test(
      'a_delayed_answer_to_a_non_final_append_continues_without_a_head',
      () async {
        final twenty = Uint8List.fromList(List.generate(20, (i) => i + 1));
        var patches = 0;
        server.intercept = (r) => r.method == 'PATCH' && ++patches == 1
            ? Future<http.StreamedResponse?>.delayed(wait)
            : null;
        final source = BytesSource(twenty);

        final result = await uploader(slowAnswer)
            .upload(itemKey: 'item', blake3: _hash, size: 20, source: source);

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(2));
        expect(server.requests('HEAD'), isEmpty);
        expect(source.opens, [(0, 10), (10, 10)]);
      },
    );

    test(
      'a_transport_that_pulls_the_body_late_is_not_aborted_before_it_does',
      () async {
        final source = BytesSource(_bytes);

        final result = await uploader(
          slowAnswer,
          around: (inner) => _SlowToPull(inner, wait),
        ).upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(1));
        expect(server.requests('HEAD'), isEmpty);
        expect(source.opens, hasLength(1));
      },
    );
  });

  group('answers that arrive after the call has ended', () {
    final tiny = UploadTimeouts(
      request: Duration(milliseconds: 20),
      chunkBase: Duration(milliseconds: 20),
      abortGrace: Duration(milliseconds: 20),
    );

    Future<void> settle() =>
        Future<void>.delayed(const Duration(milliseconds: 60));

    test('a_late_creation_answer_after_a_cancel_changes_nothing', () async {
      final cancel = Completer<void>();
      final late = Completer<http.StreamedResponse>();
      server.intercept = (r) {
        if (!_creation(r)) return null;
        Timer(const Duration(milliseconds: 5), cancel.complete);
        return late.future;
      };

      final result =
          await ResumableUploader(
            client: StubeClient(
              baseUrl: Uri.parse('https://home.example.org'),
              bearerToken: () => 'tok',
              httpClient: server.client,
            ),
            store: store,
            chunkBytes: 10,
            newIdempotencyKey: () => 'key',
            timeouts: tiny,
          ).upload(
            itemKey: 'item',
            blake3: _hash,
            size: 10,
            source: _PacedSource(
              _bytes,
              pauses: [Duration.zero],
              pacedOpens: 0,
            ),
            cancel: cancel.future,
          );
      store.returned = true;
      server.intercept = null;
      late.complete(
        http.StreamedResponse(
          const Stream.empty(),
          201,
          headers: {
            'location': '/api/v1/uploads/${uploadId(1)}',
            'upload-offset': '0',
            'upload-complete': '?0',
            'upload-limit': 'max-size=10, max-age=60',
          },
        ),
      );
      await settle();

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(store.writesAfterReturn, 0);
      expect(server.requests('PATCH'), isEmpty);
      expect((await store.load('item'))!.uploadPath, isNull);
    });

    test('late_head_answers_after_the_rounds_ran_out_change_nothing', () async {
      final lateAnswers = <Completer<http.StreamedResponse>>[];
      server.intercept = (r) {
        if (r.method != 'HEAD') return null;
        final late = Completer<http.StreamedResponse>();
        lateAnswers.add(late);
        return late.future;
      };
      await store.save(
        'item',
        UploadState(
          blake3: _hash,
          size: 10,
          idempotencyKey: 'k',
          uploadPath: '/api/v1/uploads/${uploadId(1)}',
        ),
      );

      final result = await uploader(tiny).upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: BytesSource(_bytes),
      );
      store.returned = true;
      for (final late in lateAnswers) {
        late.complete(
          http.StreamedResponse(
            const Stream.empty(),
            204,
            headers: {
              'upload-offset': '0',
              'upload-complete': '?0',
              'upload-length': '10',
            },
          ),
        );
      }
      await settle();

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      expect(lateAnswers, hasLength(4));
      expect(store.writesAfterReturn, 0);
      expect(
        server.requests('PATCH'),
        isEmpty,
        reason: 'no append after the call ended',
      );
    });

    test(
      'a_late_append_answer_after_the_call_completed_changes_nothing',
      () async {
        var patches = 0;
        final late = Completer<http.StreamedResponse>();
        server.intercept = (r) =>
            r.method == 'PATCH' && ++patches == 1 ? late.future : null;
        final source = BytesSource(_bytes);

        final result = await uploader(tiny)
            .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);
        store.returned = true;
        late.complete(
          http.StreamedResponse(
            const Stream.empty(),
            204,
            headers: {'upload-offset': '10', 'upload-complete': '?0'},
          ),
        );
        await settle();

        expect(result, isA<UploadCompleted>());
        expect(store.writesAfterReturn, 0);
        expect(
          server.requests('PATCH'),
          hasLength(2),
          reason: 'the body is sent once per attempt',
        );
        expect(await store.load('item'), isNull);
      },
    );
  });
}
