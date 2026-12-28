import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/vertical_scrollable.dart';

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

PhotosTimelineBucketItem _item(int n) => PhotosTimelineBucketItem(
  archived: false,
  favourite: false,
  hasMotion: false,
  id:
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  kind: 'photo',
  takenLocal: '2026-01-01T00:00:00',
  thumbV: 'v1',
);

/// A loader over a fetch the test answers by hand.
class _World {
  _World({int maxInFlight = 6}) {
    loader = PhotosLibraryThumbnailLoader(
      accountKey: 'account-a',
      fetch: fetch,
      maxInFlight: maxInFlight,
    );
    addTearDown(dispose);
  }

  late final PhotosLibraryThumbnailLoader loader;
  final requested = <String>[];
  final _answers = <Completer<Stream<List<int>>>>[];
  var _disposed = false;

  Future<Stream<List<int>>> fetch({
    required String assetId,
    required String thumbV,
    required ThumbnailTransfer transfer,
    required bool Function() canSendRequest,
  }) {
    requested.add(assetId);
    final answer = Completer<Stream<List<int>>>();
    _answers.add(answer);
    return answer.future.whenComplete(transfer.settleWithoutRequest);
  }

  int get pending => _answers.where((a) => !a.isCompleted).length;

  void succeed(int call) => _answers[call].complete(Stream.value(_png));

  void succeedAll() {
    for (final answer in _answers) {
      if (!answer.isCompleted) answer.complete(Stream.value(_png));
    }
  }

  void refuse(int call, {Duration? wait = const Duration(seconds: 2)}) =>
      _answers[call].completeError(
        StubeProblem(
          type: 'urn:stube:problem:rate-limited',
          title: 't',
          status: 429,
          retryAfter: wait,
        ),
      );

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    loader.dispose();
  }
}

void main() {
  testWidgets('thumbnail_rate_limit_holds_every_request_then_reloads', (
    tester,
  ) async {
    final w = _World(maxInFlight: 2);
    for (var i = 0; i < 4; i++) {
      w.loader.demand(_item(i));
    }
    expect(w.requested, hasLength(2));

    w
      ..refuse(0)
      ..refuse(1, wait: const Duration(seconds: 5));
    await tester.pump();
    expect(w.loader.failureFor(_item(0)), isNull);

    await tester.pump(const Duration(milliseconds: 4900));
    expect(w.requested, hasLength(2), reason: 'the longest wait counts');

    await tester.pump(const Duration(milliseconds: 200));
    expect(w.requested, hasLength(4));
    while (w.pending > 0) {
      w.succeedAll();
      await tester.pump();
    }
    expect(w.requested, hasLength(6));
    for (var i = 0; i < 4; i++) {
      expect(w.loader.imageFor(_item(i)), isNotNull);
    }
    w.dispose();
  });

  testWidgets('thumbnail_rate_limited_five_times_offers_retry', (tester) async {
    final w = _World();
    w.loader.demand(_item(1));
    for (var i = 0; i < 5; i++) {
      expect(w.requested, hasLength(i + 1));
      expect(w.loader.failureFor(_item(1)), isNull);
      w.refuse(i);
      await tester.pump();
      await tester.pump(const Duration(seconds: 2));
    }
    expect(w.requested, hasLength(5));
    expect(w.loader.failureFor(_item(1)), isA<PhotosThumbnailRetryable>());
    w.dispose();
  });

  for (final (name, wait) in [
    ('missing', null),
    ('long', const Duration(seconds: 61)),
  ]) {
    testWidgets('thumbnail_rate_limit_with_${name}_wait_offers_retry', (
      tester,
    ) async {
      final w = _World();
      w.loader.demand(_item(1));
      w.refuse(0, wait: wait);
      await tester.pump();
      await tester.pump(const Duration(minutes: 5));
      expect(w.requested, hasLength(1));
      expect(w.loader.failureFor(_item(1)), isA<PhotosThumbnailRetryable>());
      w.dispose();
    });
  }

  testWidgets('thumbnail_released_while_queued_or_held_is_not_requested', (
    tester,
  ) async {
    final w = _World(maxInFlight: 1);
    for (var i = 0; i < 4; i++) {
      w.loader.demand(_item(i));
    }
    w.loader
      ..release(_item(1))
      // Sent already: it finishes, but a refusal does not bring it back.
      ..release(_item(0));
    w.refuse(0);
    await tester.pump();
    w.loader.release(_item(2));
    await tester.pump(const Duration(seconds: 2));
    expect(w.requested, [_item(0).id, _item(3).id]);

    w.succeed(1);
    await tester.pump();
    w.loader.demand(_item(1));
    expect(w.requested.last, _item(1).id, reason: 'a returning tile asks');
    w.dispose();
  });

  testWidgets('thumbnail_release_keeps_a_started_request_and_its_image', (
    tester,
  ) async {
    final w = _World();
    w.loader
      ..demand(_item(1))
      ..release(_item(1));
    w.succeed(0);
    await tester.pump();
    w.loader.release(_item(1));
    expect(w.loader.imageFor(_item(1)), isNotNull);
    w.dispose();
  });

  testWidgets('thumbnail_rate_limit_ends_with_the_account', (tester) async {
    final w = _World();
    w.loader.demand(_item(1));
    w.refuse(0);
    await tester.pump();
    w.loader
      ..reset(accountKey: 'account-b', fetch: w.fetch)
      ..demand(_item(1));
    expect(w.requested, hasLength(2));
    w.dispose();
  });

  group('the one list', () {
    final items = [for (var i = 0; i < 300; i++) _item(i)];
    final months = [
      PhotosLibraryTimelineMonth('2026-01', count: items.length, items: items),
    ];
    final retry = find.widgetWithText(FilledButton, 'Retry');

    Future<void> mount(WidgetTester tester, _World w) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: PhotosLibraryTimelineThumbnails(
              months: months,
              loader: w.loader,
            ),
          ),
        ),
      );
      await tester.pump();
    }

    Future<void> finish(WidgetTester tester, _World w) async {
      while (w.pending > 0) {
        w.succeedAll();
        await tester.pump();
        await tester.pump();
      }
    }

    testWidgets('timeline_thumbnails_reload_themselves_after_a_rate_limit', (
      tester,
    ) async {
      final w = _World();
      await mount(tester, w);
      expect(w.requested, hasLength(6));
      for (var i = 0; i < 6; i++) {
        w.refuse(i);
      }
      await tester.pump();
      await tester.pump();
      expect(retry, findsNothing);

      await tester.pump(const Duration(seconds: 2));
      expect(w.requested, hasLength(12));
      await finish(tester, w);
      expect(retry, findsNothing);
      expect(w.loader.imageFor(items.first), isNotNull);
      w.dispose();
    });

    testWidgets('timeline_thumbnails_scrolled_past_send_no_request', (
      tester,
    ) async {
      final w = _World();
      await mount(tester, w);
      final position = tester
          .state<ScrollableState>(verticalScrollable.first)
          .position;
      final step = position.viewportDimension;
      for (var i = 1; i <= 8; i++) {
        position.jumpTo(step * i);
        await tester.pump();
        await tester.pump();
      }
      await finish(tester, w);

      // The six already sent, and one screen of tiles where the scroll ended.
      final sent = w.requested.toSet();
      expect(w.requested, hasLength(sent.length));
      final visible = tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .map((tile) => tile.item.id)
          .toSet();
      expect(sent.length, greaterThan(6));
      expect(
        w.requested.skip(6).toSet().difference(visible),
        isEmpty,
        reason: 'nothing for the screens scrolled past',
      );

      position.jumpTo(step);
      await tester.pump();
      await tester.pump();
      expect(w.pending, greaterThan(0), reason: 'back on screen, asked again');
      w.dispose();
    });

    testWidgets('timeline_thumbnails_unmounted_while_held_send_no_request', (
      tester,
    ) async {
      final w = _World();
      await mount(tester, w);
      for (var i = 0; i < 6; i++) {
        w.refuse(i);
      }
      await tester.pump();
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 3));
      expect(w.requested, hasLength(6));
      w.dispose();
    });
  });
}
