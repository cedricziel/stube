import 'dart:async';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';
import 'support/held_store.dart';
import 'support/manual_timers.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// A source the test feeds by hand: its first open waits for [emit] and [close]; later
/// opens read the bytes at once.
class _HandSource implements UploadSource {
  _HandSource(this.bytes);

  final List<int> bytes;
  var opens = 0;
  StreamController<List<int>>? _first;

  void emit(int byte) => _first!.add([byte]);

  void close() => unawaited(_first!.close());

  @override
  Stream<List<int>> open(int offset, int length) {
    if (opens++ > 0) {
      return Stream.value(bytes.sublist(offset, offset + length));
    }
    return (_first = StreamController<List<int>>(
      onCancel: () => unawaited(_first!.close()),
    )).stream;
  }
}

/// A transport that reads an append's body only once [gate] opens.
class _SlowToPull extends http.BaseClient {
  _SlowToPull(this._inner, this.gate);

  final http.Client _inner;
  final Future<void> gate;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request.method == 'PATCH') await gate;
    return _inner.send(request);
  }
}

void main() {
  late FakeUploadServer server;
  late HeldStore store;
  late ManualTimers timers;

  ResumableUploader uploader(
    UploadTimeouts timeouts, {
    int size = 10,
    http.Client Function(http.Client)? around,
    bool aware = true,
  }) {
    final inner = around?.call(server.client) ?? server.client;
    return ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: aware ? AbortAwareClient(inner) : inner,
      ),
      store: store,
      chunkBytes: 10,
      newIdempotencyKey: () => 'key',
      timeouts: timeouts,
      timers: timers.call,
    );
  }

  Future<UploadResult> upload(
    ResumableUploader up,
    UploadSource source, {
    int size = 10,
    Future<void>? cancel,
  }) => up.upload(
    itemKey: 'item',
    blake3: _hash,
    size: size,
    source: source,
    cancel: cancel,
  );

  setUp(() {
    server = FakeUploadServer();
    store = HeldStore();
    timers = ManualTimers();
  });

  // The watchdog is 10 s and the chunk deadline 100 s: time is moved by hand, so no test
  // waits for a clock.
  final watched = UploadTimeouts(
    noProgress: Duration(seconds: 10),
    chunkBase: Duration(seconds: 100),
    abortGrace: Duration(seconds: 5),
  );

  group('the no-progress watchdog', () {
    test(
      'a_stalled_append_is_aborted_as_timed_out_and_resumes_with_a_head',
      () async {
        final source = _HandSource(_bytes);
        final done = upload(uploader(watched), source);
        await pumpEventQueue();
        source.emit(1);
        await pumpEventQueue();

        await timers.advance(const Duration(seconds: 10));
        final result = await done;

        expect(result, isA<UploadCompleted>());
        expect(server.seen.skip(1).map((r) => r.method).take(4), [
          'POST',
          'HEAD',
          'PATCH',
        ], reason: 'the stalled body never finished, so the server is asked');
        expect(source.opens, 2);
        expect(server.stored(uploadId(1)), _bytes);
      },
    );

    test(
      'a_slow_upload_that_keeps_moving_is_not_aborted_past_the_watchdog',
      () async {
        final source = _HandSource(_bytes);
        final done = upload(uploader(watched), source);
        await pumpEventQueue();

        // Ten bytes, one every 4 s: 40 s in all, four times the watchdog.
        for (final byte in _bytes) {
          source.emit(byte);
          await timers.advance(const Duration(seconds: 4));
        }
        source.close();
        final result = await done;

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(1));
        expect(server.requests('HEAD'), isEmpty);
        expect(source.opens, 1);
      },
    );
  });

  group('the watchdog measures the flow of the body only', () {
    const wait = Duration(seconds: 30);

    Future<void> idle(Future<UploadResult> done) async {
      var finished = false;
      unawaited(done.then((_) => finished = true));
      await timers.advance(wait);
      expect(finished, isFalse, reason: 'the call waits for the answer');
    }

    test(
      'a_final_answer_after_the_body_but_within_the_chunk_deadline_completes',
      () async {
        final answer = Completer<void>();
        server.intercept = (r) =>
            r.method == 'PATCH' ? answer.future.then((_) => null) : null;
        final source = BytesSource(_bytes);
        final done = upload(uploader(watched), source);
        await pumpEventQueue();

        await idle(done);
        answer.complete();
        final result = await done;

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
        final answer = Completer<void>();
        var patches = 0;
        server.intercept = (r) => r.method == 'PATCH' && ++patches == 1
            ? answer.future.then((_) => null)
            : null;
        final source = BytesSource(twenty);
        final done = upload(uploader(watched), source, size: 20);
        await pumpEventQueue();

        await idle(done);
        answer.complete();
        final result = await done;

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(2));
        expect(server.requests('HEAD'), isEmpty);
        expect(source.opens, [(0, 10), (10, 10)]);
      },
    );

    test(
      'a_transport_that_pulls_the_body_late_is_not_aborted_before_it_does',
      () async {
        final pull = Completer<void>();
        final source = BytesSource(_bytes);
        final done = upload(
          uploader(watched, around: (inner) => _SlowToPull(inner, pull.future)),
          source,
        );
        await pumpEventQueue();

        await idle(done);
        pull.complete();
        final result = await done;

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH'), hasLength(1));
        expect(server.requests('HEAD'), isEmpty);
        expect(source.opens, hasLength(1));
      },
    );
  });

  group('answers that arrive after the call has ended', () {
    // Deadlines of 10 s and a grace of 5 s, on a transport that ignores the abort.
    final bounded = UploadTimeouts(
      request: Duration(seconds: 10),
      chunkBase: Duration(seconds: 10),
      abortGrace: Duration(seconds: 5),
    );
    const pastBoth = Duration(seconds: 16);

    test('a_late_creation_answer_after_a_cancel_changes_nothing', () async {
      final cancel = Completer<void>();
      final late = Completer<http.StreamedResponse>();
      server.intercept = (r) {
        if (!_creation(r)) return null;
        cancel.complete();
        return late.future;
      };
      final done = upload(
        uploader(bounded, aware: false),
        BytesSource(_bytes),
        cancel: cancel.future,
      );
      await pumpEventQueue();
      await timers.advance(pastBoth);
      final result = await done;
      final writes = store.entered.length;
      final requests = server.seen.length;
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
      await pumpEventQueue();

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(
        store.entered,
        hasLength(writes),
        reason: 'no store step after return',
      );
      expect(server.seen, hasLength(requests));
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
      final done = upload(uploader(bounded, aware: false), BytesSource(_bytes));
      for (var round = 0; round < 4; round++) {
        await pumpEventQueue();
        await timers.advance(pastBoth);
      }
      final result = await done;
      final writes = store.entered.length;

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
      await pumpEventQueue();

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      expect(lateAnswers, hasLength(4));
      expect(store.entered, hasLength(writes));
      expect(
        server.requests('PATCH'),
        isEmpty,
        reason: 'no append after the call',
      );
    });

    test(
      'a_late_append_answer_after_the_call_completed_changes_nothing',
      () async {
        var patches = 0;
        final late = Completer<http.StreamedResponse>();
        server.intercept = (r) =>
            r.method == 'PATCH' && ++patches == 1 ? late.future : null;
        final done = upload(
          uploader(bounded, aware: false),
          BytesSource(_bytes),
        );
        await pumpEventQueue();
        await timers.advance(pastBoth);
        final result = await done;
        final writes = store.entered.length;

        late.complete(
          http.StreamedResponse(
            const Stream.empty(),
            204,
            headers: {'upload-offset': '10', 'upload-complete': '?0'},
          ),
        );
        await pumpEventQueue();

        expect(result, isA<UploadCompleted>());
        expect(store.entered, hasLength(writes));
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
