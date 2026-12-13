import 'dart:async';

import 'package:stube_core/src/upload/exchange.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

/// A source built from a controller the test describes.
class _Source implements UploadSource {
  _Source(this.build);

  final Stream<List<int>> Function() build;

  @override
  Stream<List<int>> open(int offset, int length) => build();
}

/// How a source's subscription answers a cancel.
enum _Cancel { works, throws, rejects }

/// A stream that delivers every event inside `listen`, before it returns the subscription,
/// as a source that reads from memory may. Whatever the consumer does, all of them are
/// delivered.
class _Inline extends Stream<List<int>> {
  _Inline(this.events, this.outcome, [this.cancel = _Cancel.works]);

  /// Chunks (`List<int>`), errors (`Error`) and `null` for the end.
  final List<Object?> events;
  final _Outcome outcome;
  final _Cancel cancel;

  @override
  StreamSubscription<List<int>> listen(
    void Function(List<int> event)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) {
    for (final event in events) {
      if (event == null) {
        onDone?.call();
      } else if (event is Error) {
        (onError as void Function(Object)?)?.call(event);
      } else {
        onData?.call(event as List<int>);
      }
    }
    return _InlineSubscription(outcome, cancel);
  }
}

class _InlineSubscription implements StreamSubscription<List<int>> {
  _InlineSubscription(this.outcome, this.how);

  final _Outcome outcome;
  final _Cancel how;

  @override
  Future<void> cancel() {
    outcome.cancels++;
    return switch (how) {
      _Cancel.works => Future<void>.value(),
      _Cancel.throws => throw StateError('close failed SECRET'),
      _Cancel.rejects => Future<void>.error(StateError('close failed SECRET')),
    };
  }

  @override
  void onData(void Function(List<int> data)? handleData) {}

  @override
  void onError(Function? handleError) {}

  @override
  void onDone(void Function()? handleDone) {}

  @override
  void pause([Future<void>? resumeSignal]) {}

  @override
  void resume() {}

  @override
  bool get isPaused => false;

  @override
  Future<E> asFuture<E>([E? futureValue]) => Future<E>.value(futureValue as E);
}

/// Everything the guard did to a body, and what escaped to the zone.
class _Outcome {
  final received = <int>[];
  Object? error;
  var done = false;
  final uncaught = <Object>[];
  var cancels = 0;
  UploadFailure? failure;
}

/// Runs [body] in a zone that records what is thrown into it from nowhere.
Future<_Outcome> _guarded(Future<void> Function(_Outcome outcome) body) async {
  final outcome = _Outcome();
  final finished = Completer<void>();
  unawaited(
    runZonedGuarded(() async {
      try {
        await body(outcome);
        await pumpEventQueue();
      } finally {
        finished.complete();
      }
    }, (error, _) => outcome.uncaught.add(error)),
  );
  await finished.future;
  return outcome;
}

/// Reads [source] through a guard to the end; the body's error or end is kept.
Future<void> _read(
  _Outcome outcome,
  Stream<List<int>> Function() source,
  int length,
) async {
  final guard = SourceGuard();
  final finished = Completer<void>();
  guard
      .bind(_Source(source), 0, length)
      .listen(
        outcome.received.addAll,
        onError: (Object e) => outcome.error = e,
        onDone: () {
          outcome.done = true;
          finished.complete();
        },
      );
  await finished.future;
  outcome.failure = guard.failure;
}

void main() {
  /// A source that adds [chunks] when listened to, over a real controller, and fails its
  /// cancel as [cancel] says.
  Stream<List<int>> controlled(
    _Outcome o,
    List<List<int>> chunks, [
    _Cancel cancel = _Cancel.works,
  ]) {
    late final StreamController<List<int>> c;
    // The controller is closed by its own cancel.
    c = StreamController<List<int>>(
      onListen: () => chunks.forEach(c.add),
      onCancel: () {
        o.cancels++;
        return switch (cancel) {
          _Cancel.works => null,
          _Cancel.throws => throw StateError('close failed SECRET'),
          _Cancel.rejects => Future<void>.error(
            StateError('close failed SECRET'),
          ),
        };
      },
    );
    addTearDown(c.close);
    return c.stream;
  }

  group('a source that has delivered the length', () {
    for (final (name, chunks) in [
      (
        'in_one_chunk',
        [
          [1, 2, 3, 4],
        ],
      ),
      (
        'in_several_chunks',
        [
          [1],
          [2, 3],
          [4],
        ],
      ),
    ]) {
      test('is_not_read_past_it_${name}_even_when_it_has_more', () async {
        final outcome = await _guarded(
          (o) => _read(
            o,
            () => controlled(o, [
              ...chunks,
              [9],
            ]),
            4,
          ),
        );

        expect(outcome.received, [1, 2, 3, 4], reason: 'the extra is not read');
        expect(outcome.failure, isNull, reason: 'not a source change');
        expect(outcome.error, isNull);
        expect(outcome.done, isTrue);
        expect(outcome.cancels, 1);
        expect(outcome.uncaught, isEmpty);
      });
    }

    test('is_let_go_of_when_it_delivers_everything_inside_listen', () async {
      final outcome = await _guarded(
        (o) => _read(
          o,
          () => _Inline([
            [1, 2],
            [3, 4],
            [9],
            null,
          ], o),
          4,
        ),
      );

      expect(outcome.received, [
        1,
        2,
        3,
        4,
      ], reason: 'the extra is not forwarded');
      expect(outcome.failure, isNull);
      expect(outcome.error, isNull);
      expect(outcome.done, isTrue);
      expect(outcome.cancels, 1, reason: 'the source is let go of once');
      expect(outcome.uncaught, isEmpty);
    });
  });

  group('a source that delivers everything inside listen', () {
    test('and crosses the length is source_changed once', () async {
      final outcome = await _guarded(
        (o) => _read(
          o,
          () => _Inline([
            [1, 2, 3],
            [4, 5],
            [6],
            null,
          ], o),
          4,
        ),
      );

      expect(outcome.failure!.kind, UploadFailureKind.sourceChanged);
      expect(outcome.error, isNotNull);
      expect(outcome.cancels, 1);
      expect(outcome.uncaught, isEmpty);
    });

    test('and fails then closes is source_unreadable once', () async {
      final outcome = await _guarded(
        (o) => _read(o, () => _Inline([StateError('SECRET'), null], o), 4),
      );

      expect(outcome.failure!.kind, UploadFailureKind.sourceUnreadable);
      expect(outcome.cancels, 1);
      expect(outcome.uncaught, isEmpty);
    });

    test('and closes short is source_changed once', () async {
      final outcome = await _guarded(
        (o) => _read(
          o,
          () => _Inline([
            [1, 2],
            null,
          ], o),
          4,
        ),
      );

      expect(outcome.failure!.kind, UploadFailureKind.sourceChanged);
      expect(outcome.cancels, 1);
      expect(outcome.uncaught, isEmpty);
    });
  });

  group('a source whose cancel fails', () {
    for (final cancel in [_Cancel.throws, _Cancel.rejects]) {
      for (final inline in [false, true]) {
        final how = '${cancel.name}_${inline ? 'inline' : 'controlled'}';

        Stream<List<int>> source(_Outcome o, List<List<int>> chunks) => inline
            ? _Inline([...chunks, null], o, cancel)
            : controlled(o, chunks, cancel);

        test('leaves_an_exact_length_a_success_$how', () async {
          final outcome = await _guarded(
            (o) => _read(
              o,
              () => source(o, [
                [1, 2, 3, 4],
              ]),
              4,
            ),
          );

          expect(outcome.received, [1, 2, 3, 4]);
          expect(outcome.failure, isNull);
          expect(outcome.done, isTrue);
          expect(outcome.uncaught, isEmpty);
        });

        test('leaves_an_overrun_source_changed_$how', () async {
          final outcome = await _guarded(
            (o) => _read(
              o,
              () => source(o, [
                [1, 2, 3, 4, 5],
              ]),
              4,
            ),
          );

          expect(outcome.failure!.kind, UploadFailureKind.sourceChanged);
          expect(outcome.uncaught, isEmpty);
        });

        if (inline) {
          test('leaves_a_failed_read_source_unreadable_$how', () async {
            final outcome = await _guarded(
              (o) => _read(
                o,
                () => _Inline([StateError('SECRET'), null], o, cancel),
                4,
              ),
            );

            expect(outcome.failure!.kind, UploadFailureKind.sourceUnreadable);
            expect(outcome.uncaught, isEmpty);
          });
        }

        test('lets_an_aborted_body_end_without_a_throw_$how', () async {
          final outcome = await _guarded((o) async {
            final subscription = SourceGuard()
                .bind(_Source(() => source(o, [])), 0, 4)
                .listen((_) {});

            await subscription.cancel();
            o.done = true;
          });

          expect(outcome.done, isTrue, reason: 'the cancel returned normally');
          expect(outcome.cancels, 1);
          expect(outcome.uncaught, isEmpty);
        });
      }
    }
  });
}
