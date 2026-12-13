import 'dart:async';
import 'dart:typed_data';

import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';
import 'support/held_store.dart';
import 'support/manual_timers.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

/// What decides a request that is aborted: the deadline or the caller's cancel, then the
/// transport's late answer and the grace timer in some order. The transport here ignores the
/// abort, so only the answer or the grace can end the request.
void main() {
  late FakeUploadServer server;
  late HeldStore store;
  late ManualTimers timers;
  late List<Completer<void>> creations;
  late Completer<void> cancel;

  // 10 s to answer, then 5 s of grace; the first 4 s of a 10 s deadline are quiet.
  final bounded = UploadTimeouts(
    request: Duration(seconds: 10),
    chunkBase: Duration(seconds: 10),
    abortGrace: Duration(seconds: 5),
  );
  const deadline = Duration(seconds: 10);
  const grace = Duration(seconds: 5);

  Future<UploadResult> start() =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: server.client,
        ),
        store: store,
        chunkBytes: 10,
        newIdempotencyKey: () => 'key',
        timeouts: bounded,
        timers: timers.call,
      ).upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: BytesSource(_bytes),
        cancel: cancel.future,
      );

  setUp(() {
    server = FakeUploadServer();
    store = HeldStore();
    timers = ManualTimers();
    cancel = Completer<void>();
    creations = [];
    // Each creation waits for the test to answer it.
    server.intercept = (r) {
      if (!_creation(r)) return null;
      final answer = Completer<void>();
      creations.add(answer);
      return answer.future.then((_) => null);
    };
  });

  /// Lets the first creation reach the transport.
  Future<Future<UploadResult>> sendCreation() async {
    final done = start();
    await pumpEventQueue();
    expect(creations, hasLength(1));
    return done;
  }

  test(
    'an_answer_between_the_deadline_and_the_grace_decides_the_call',
    () async {
      final done = await sendCreation();

      await timers.advance(deadline);
      creations.single.complete();
      server.intercept = null;
      final result = await done;
      expect(result, isA<UploadCompleted>());
      expect(server.requests('PATCH'), hasLength(1));
    },
  );

  test('an_answer_after_the_grace_changes_nothing', () async {
    final done = await sendCreation();
    for (var round = 0; round < 3; round++) {
      await timers.advance(deadline + grace);
      expect(creations, hasLength(round + 2));
    }
    await timers.advance(deadline + grace);
    final result = await done;
    final writes = store.entered.length;
    final requests = server.seen.length;

    for (final late in creations) {
      late.complete();
    }
    await pumpEventQueue();

    expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
    expect(
      store.entered,
      hasLength(writes),
      reason: 'no store write after return',
    );
    expect(server.seen, hasLength(requests), reason: 'no request after return');
  });

  test('an_answer_between_the_cancel_and_the_grace_is_not_used', () async {
    final done = await sendCreation();

    cancel.complete();
    await pumpEventQueue();
    creations.single.complete();
    server.intercept = null;
    final result = await done;
    await timers.advance(deadline + grace);

    expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
    expect(store.entered.where((o) => o.startsWith('save-path')), isEmpty);
    expect(server.requests('PATCH'), isEmpty);
    expect(server.requests('HEAD'), isEmpty);
  });

  test('an_answer_after_the_cancel_and_the_grace_changes_nothing', () async {
    final done = await sendCreation();

    cancel.complete();
    await timers.advance(grace);
    final result = await done;
    final writes = store.entered.length;
    final requests = server.seen.length;
    creations.single.complete();
    await pumpEventQueue();

    expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
    expect(store.entered, hasLength(writes));
    expect(server.seen, hasLength(requests));
  });

  test(
    'a_cancel_between_the_deadline_and_the_grace_ends_the_call_cancelled',
    () async {
      final done = await sendCreation();

      await timers.advance(deadline);
      cancel.complete();
      await timers.advance(grace);
      final result = await done;

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(
        creations,
        hasLength(1),
        reason: 'no creation is sent after the cancel',
      );
      expect(server.requests('PATCH'), isEmpty);
    },
  );

  test('a_deadline_after_the_cancel_changes_nothing', () async {
    final done = await sendCreation();

    cancel.complete();
    await pumpEventQueue();
    await timers.advance(deadline + grace);
    final result = await done;

    expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
    expect(creations, hasLength(1));
  });

  test(
    'the_grace_alone_ends_a_request_whose_transport_never_answers',
    () async {
      final done = await sendCreation();
      for (var round = 0; round < 3; round++) {
        await timers.advance(deadline + grace);
      }
      await timers.advance(deadline + grace);
      final result = await done;

      expect((result as UploadFailure).kind, UploadFailureKind.timedOut);
      expect(
        creations,
        hasLength(4),
        reason: 'the first send and three recoveries',
      );
      expect(timers.active, 0, reason: 'no timer outlives the call');
    },
  );
}
