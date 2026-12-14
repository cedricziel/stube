import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';

PhotosTimelineBucketItem _item(String id, {String thumbV = 'v1'}) =>
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id: id,
      kind: 'image',
      takenLocal: '2026-01-01T00:00:00',
      thumbV: thumbV,
    );

StubeProblem _problem(String type, int status, {Duration? retryAfter}) =>
    StubeProblem(
      type: type,
      title: 'title',
      status: status,
      retryAfter: retryAfter,
    );

/// One fake `fetch` call: the test decides when headers arrive and what the
/// body does.
class _Call {
  _Call(this.assetId, this.thumbV);

  final String assetId;
  final String thumbV;
  final response = Completer<Stream<List<int>>>();
  Completer<void>? cancelGate;
  var listened = false;
  var cancelled = false;
  late final body = StreamController<List<int>>(
    onListen: () => listened = true,
    onCancel: () {
      cancelled = true;
      return cancelGate?.future;
    },
  );

  void headers() => response.complete(body.stream);

  void send(List<int> bytes) => body.add(bytes);

  Future<void> finish() => body.close();
}

class _Fake {
  final calls = <_Call>[];

  Future<Stream<List<int>>> call({
    required String assetId,
    required String thumbV,
  }) {
    final call = _Call(assetId, thumbV);
    calls.add(call);
    return call.response.future;
  }
}

class _Harness {
  _Harness({int maxInFlight = 6, DateTime Function()? now}) {
    loader = PhotosLibraryThumbnailLoader(
      accountKey: 'account-a',
      fetch: fake.call,
      maxInFlight: maxInFlight,
      now: now,
    )..addListener(() => notifications++);
  }

  final fake = _Fake();
  late final PhotosLibraryThumbnailLoader loader;
  var notifications = 0;

  /// Completes call [index] with `bytes` as its whole body.
  Future<void> complete(int index, [List<int> bytes = const [1, 2, 3]]) async {
    final call = fake.calls[index];
    call.headers();
    call.send(bytes);
    await call.finish();
    await pumpEventQueue();
  }

  Future<void> fail(int index, Object error) async {
    fake.calls[index].response.completeError(error);
    await pumpEventQueue();
  }
}

Uint8List _bytesOf(ImageProvider? image) => (image! as MemoryImage).bytes;

void main() {
  test('thumbnail_demand_dedups_by_account_asset_and_thumb_version', () async {
    final h = _Harness();
    final a = _item('a');

    h.loader
      ..demand(a)
      ..demand(a);
    expect(h.fake.calls, hasLength(1));

    await h.complete(0);
    expect(_bytesOf(h.loader.imageFor(a)), [1, 2, 3]);
    h.loader.demand(a);
    expect(h.fake.calls, hasLength(1));

    final newer = _item('a', thumbV: 'v2');
    h.loader.demand(newer);
    expect(h.fake.calls, hasLength(2));
    expect(h.loader.imageFor(a), isNull);
    expect(h.loader.imageFor(newer), isNull);
    await h.complete(1, [9]);
    expect(_bytesOf(h.loader.imageFor(newer)), [9]);
    expect(h.loader.imageFor(a), isNull);

    h.loader.reset(accountKey: 'account-b', fetch: h.fake.call);
    h.loader.demand(newer);
    expect(h.fake.calls, hasLength(3));
  });

  test('thumbnail_requests_never_exceed_six_including_draining', () async {
    final h = _Harness();
    final seen = <int>[];
    h.loader.addListener(() {});
    for (var i = 0; i < 10; i++) {
      h.loader.demand(_item('asset-$i'));
      seen.add(h.loader.inFlight);
    }
    expect(h.fake.calls, hasLength(6));
    expect(seen.reduce((a, b) => a > b ? a : b), 6);

    h.fake.calls[0].cancelGate = Completer<void>();
    h.fake.calls[0].headers();
    await pumpEventQueue();
    h.loader.evict('asset-0');
    await pumpEventQueue();
    expect(h.fake.calls[0].cancelled, isTrue);
    expect(h.loader.inFlight, 6);
    expect(h.fake.calls, hasLength(6), reason: 'a draining slot is still held');

    h.fake.calls[0].cancelGate!.complete();
    await pumpEventQueue();
    expect(h.fake.calls, hasLength(7));
    expect(h.loader.inFlight, 6);

    await h.complete(1);
    expect(h.fake.calls, hasLength(8));
    for (var i = 2; i < h.fake.calls.length; i++) {
      await h.complete(i);
    }
    expect(h.fake.calls, hasLength(10));
    expect(h.loader.inFlight, 0);
  });

  test('thumbnail_reset_discards_stale_generation_results', () async {
    final h = _Harness();
    final a = _item('a');
    final b = _item('b');
    final c = _item('c');
    h.loader
      ..demand(a)
      ..demand(b)
      ..demand(c);

    h.fake.calls[1].headers();
    h.fake.calls[1].send([7]);
    await pumpEventQueue();

    h.loader.reset(accountKey: 'account-a', fetch: h.fake.call);
    final afterReset = h.notifications;
    expect(h.fake.calls[1].cancelled, isTrue);

    // Late headers for a request that had not resolved when the reset came.
    h.fake.calls[0].headers();
    await pumpEventQueue();
    expect(h.fake.calls[0].cancelled, isTrue);
    expect(h.fake.calls[0].listened, isTrue);
    // Late failure of another old request.
    await h.fail(2, _problem('urn:stube:problem:forbidden', 403));
    h.fake.calls[1].send([8]);
    await h.fake.calls[1].finish().catchError((_) {});
    await pumpEventQueue();

    expect(h.loader.imageFor(a), isNull);
    expect(h.loader.imageFor(b), isNull);
    expect(h.loader.failureFor(c), isNull);
    expect(h.notifications, afterReset);
    expect(h.loader.inFlight, 0);
  });

  test('thumbnail_evict_cancels_and_ignores_late_completion', () async {
    final h = _Harness();
    final a = _item('a');
    h.loader.demand(a);
    h.fake.calls[0].headers();
    h.fake.calls[0].send([1]);
    await pumpEventQueue();

    h.loader.evict('a');
    await pumpEventQueue();
    final afterEvict = h.notifications;
    expect(h.fake.calls[0].cancelled, isTrue);
    h.fake.calls[0].send([2]);
    await pumpEventQueue();
    expect(h.loader.imageFor(a), isNull);
    expect(h.notifications, afterEvict);

    h.loader
      ..demand(_item('q1'))
      ..evict('q1');
    expect(h.loader.imageFor(_item('q1')), isNull);
  });

  test(
    'thumbnail_failures_classify_removed_retryable_reauthenticate',
    () async {
      final now = DateTime.utc(2026, 1, 1);
      final cases = <(Object, Type)>[
        (_problem('urn:stube:problem:forbidden', 403), PhotosThumbnailRemoved),
        (_problem('urn:stube:problem:not-found', 404), PhotosThumbnailRemoved),
        (
          _problem('urn:stube:problem:derivative-unavailable', 404),
          PhotosThumbnailRetryable,
        ),
        (
          _problem('urn:stube:problem:rate-limited', 429),
          PhotosThumbnailRetryable,
        ),
        (
          _problem('urn:stube:problem:unavailable', 503),
          PhotosThumbnailRetryable,
        ),
        (_problem('urn:example:weird', 500), PhotosThumbnailRetryable),
        (Exception('socket'), PhotosThumbnailRetryable),
        (
          _problem('urn:stube:problem:unauthenticated', 401),
          PhotosThumbnailReauthenticate,
        ),
      ];
      for (final (error, type) in cases) {
        final h = _Harness(now: () => now);
        final item = _item('x');
        h.loader.demand(item);
        await h.fail(0, error);
        final failure = h.loader.failureFor(item);
        expect(failure.runtimeType, type, reason: '$error');
        expect(failure!.problem, error is StubeProblem ? error : isNull);
        expect(h.notifications, 1);
        expect(h.loader.imageFor(item), isNull);
        expect(h.loader.inFlight, 0);
        if (failure is! PhotosThumbnailRetryable) {
          h.loader
            ..demand(item)
            ..retry(item);
          expect(h.fake.calls, hasLength(1), reason: 'never re-fetched');
        }
      }
    },
  );

  test('thumbnail_retry_respects_retry_after', () async {
    var now = DateTime.utc(2026, 1, 1);
    final h = _Harness(now: () => now);
    final item = _item('x');
    h.loader.demand(item);
    await h.fail(
      0,
      _problem(
        'urn:stube:problem:rate-limited',
        429,
        retryAfter: const Duration(seconds: 30),
      ),
    );
    final failure = h.loader.failureFor(item)! as PhotosThumbnailRetryable;
    expect(failure.retryAt, now.add(const Duration(seconds: 30)));

    h.loader
      ..demand(item)
      ..retry(item);
    expect(h.fake.calls, hasLength(1));

    now = now.add(const Duration(seconds: 31));
    h.loader
      ..retry(item)
      ..retry(item);
    expect(h.fake.calls, hasLength(2));
    expect(h.loader.failureFor(item), isNull);

    await h.complete(1);
    expect(_bytesOf(h.loader.imageFor(item)), [1, 2, 3]);
  });

  test('thumbnail_stale_state_error_is_silent', () async {
    final h = _Harness();
    final a = _item('a');
    h.loader.demand(a);
    await h.fail(0, StateError('refresh generation is no longer current'));
    expect(h.loader.failureFor(a), isNull);
    expect(h.loader.imageFor(a), isNull);
    expect(h.loader.inFlight, 0);
    expect(h.notifications, 0);

    h.loader.demand(a);
    h.fake.calls[1].headers();
    h.fake.calls[1].body.addError(StateError('stale'));
    await pumpEventQueue();
    expect(h.loader.failureFor(a), isNull);
    expect(h.loader.inFlight, 0);
    expect(h.notifications, 0);
  });

  test('thumbnail_dispose_stops_all_work', () async {
    final h = _Harness(maxInFlight: 1);
    h.loader
      ..demand(_item('a'))
      ..demand(_item('b'));
    h.fake.calls[0].headers();
    h.fake.calls[0].send([1]);
    await pumpEventQueue();

    h.loader.dispose();
    await pumpEventQueue();
    expect(h.fake.calls[0].cancelled, isTrue);
    final count = h.notifications;
    h.fake.calls[0].send([2]);
    await pumpEventQueue();
    h.loader.demand(_item('c'));
    expect(h.fake.calls, hasLength(1), reason: 'queued work never starts');
    expect(h.notifications, count);
  });
}
