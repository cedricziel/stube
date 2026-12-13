import 'dart:async';
import 'dart:typed_data';

import 'package:stube_api/stube_api.dart';
import 'package:stube_core/src/upload/exchange.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';
import 'support/held_store.dart';
import 'support/manual_timers.dart';

final _hash = 'ab' * 32;

/// A source that hands over every byte it was asked for in one chunk and then never
/// closes, as a file read that stalls on its last read would.
class _NeverCloses implements UploadSource {
  _NeverCloses(this.bytes);

  final List<int> bytes;
  var opens = 0;
  var cancels = 0;

  @override
  Stream<List<int>> open(int offset, int length) {
    opens++;
    late final StreamController<List<int>> controller;
    controller = StreamController<List<int>>(
      onListen: () => controller.add(bytes.sublist(offset, offset + length)),
      onCancel: () {
        cancels++;
        unawaited(controller.close());
      },
    );
    return controller.stream;
  }
}

void main() {
  group('the guard', () {
    test(
      'a_source_that_delivers_every_byte_and_never_closes_is_finished_at_the_'
      'length',
      () async {
        final source = _NeverCloses([1, 2, 3, 4]);
        final guard = SourceGuard();
        var handedOver = 0;
        guard.onHandedOver = () => handedOver++;
        var done = false;
        final received = <int>[];

        guard
            .bind(source, 0, 4)
            .listen(received.addAll, onDone: () => done = true);
        await pumpEventQueue();

        expect(received, [1, 2, 3, 4]);
        expect(done, isTrue, reason: 'the body ends at its declared length');
        expect(handedOver, 1);
        expect(source.cancels, 1, reason: 'the source is let go of');
        expect(guard.failure, isNull);
      },
    );

    test('a_source_that_closes_after_the_last_byte_hands_over_once', () async {
      final guard = SourceGuard();
      var handedOver = 0;
      guard.onHandedOver = () => handedOver++;

      await guard
          .bind(
            _Late(
              () => Stream.fromIterable([
                [1, 2],
                [3, 4],
              ]),
            ),
            0,
            4,
          )
          .drain<void>();

      expect(handedOver, 1);
      expect(guard.failure, isNull);
    });

    test('a_chunk_past_the_length_is_still_source_changed', () async {
      final guard = SourceGuard();

      await expectLater(
        guard
            .bind(_Late(() => Stream.value([1, 2, 3, 4, 5])), 0, 4)
            .drain<void>(),
        throwsA(anything),
      );

      expect(guard.failure!.kind, UploadFailureKind.sourceChanged);
    });

    test('a_source_that_closes_short_is_still_source_changed', () async {
      final guard = SourceGuard();

      await expectLater(
        guard.bind(_Late(() => Stream.value([1, 2, 3])), 0, 4).drain<void>(),
        throwsA(anything),
      );

      expect(guard.failure!.kind, UploadFailureKind.sourceChanged);
    });
  });

  group('a call', () {
    late FakeUploadServer server;
    late ManualTimers timers;

    ResumableUploader uploader({int chunkBytes = 10}) => ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: AbortAwareClient(server.client),
      ),
      store: HeldStore(),
      chunkBytes: chunkBytes,
      newIdempotencyKey: () => 'key',
      timeouts: UploadTimeouts(
        chunkBase: const Duration(seconds: 100),
        noProgress: const Duration(seconds: 100),
        abortGrace: const Duration(seconds: 5),
      ),
      timers: timers.call,
    );

    setUp(() {
      server = FakeUploadServer();
      timers = ManualTimers();
    });

    Future<void> settles({required int size, required int chunkBytes}) async {
      final bytes = Uint8List.fromList(List.generate(size, (i) => i % 251));
      final source = _NeverCloses(bytes);
      UploadResult? result;
      unawaited(
        uploader(chunkBytes: chunkBytes)
            .upload(itemKey: 'item', blake3: _hash, size: size, source: source)
            .then((r) => result = r),
      );
      await pumpEventQueue(times: 200);

      expect(
        result,
        isA<UploadCompleted>(),
        reason: 'the call ends without time moving on',
      );
      expect(server.stored(uploadId(1)), bytes);
      expect(
        source.cancels,
        source.opens,
        reason: 'every read of the source was let go of',
      );
      expect(timers.active, 0);
    }

    test('a_final_append_from_a_source_that_never_closes_completes', () async {
      await settles(size: 10, chunkBytes: 10);
    });

    test(
      'a_non_final_append_from_a_source_that_never_closes_goes_on',
      () async {
        await settles(size: 20, chunkBytes: 10);
      },
    );
  });
}

class _Late implements UploadSource {
  _Late(this.run);

  final Stream<List<int>> Function() run;

  @override
  Stream<List<int>> open(int offset, int length) => run();
}
