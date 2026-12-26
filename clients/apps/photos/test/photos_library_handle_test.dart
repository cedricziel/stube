import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/library_session.dart';
import 'support/vertical_scrollable.dart';

/// The drag handle of the one list, on the real Library screen.
void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-handle');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<_Rig> open(
    WidgetTester tester,
    Map<String, int> months, {
    Completer<void>? heldMonths,
    Completer<void>? heldThumbnails,
  }) async {
    tester.view.physicalSize = const Size(390, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rig = _Rig(tester, months)
      ..session = await librarySession(tester, locks)
      ..heldMonths = heldMonths
      ..heldThumbnails = heldThumbnails;
    await rig.pump();
    return rig;
  }

  testWidgets('dragging_names_months_from_the_bucket_list', (tester) async {
    final months = _decade(170)..remove('2019-07');
    final rig = await open(tester, months);
    expect(rig.handle.hitTestable(), findsNothing, reason: 'at rest');

    final drag = await rig.grab();
    final named = <String>{};
    for (var i = 0; i < 40; i++) {
      await drag.moveBy(const Offset(0, 20));
      await tester.pump(const Duration(milliseconds: 16));
      named.add(rig.label!);
    }

    expect(rig.label, 'January 2017', reason: 'the oldest month, never read');
    expect(rig.monthReads, isNot(contains('2017-01')));
    expect(named.length, greaterThan(20));
    expect(named, isNot(contains('July 2019')));
    final listed = tester.element(find.byType(CustomScrollView));
    final names = {
      for (final key in months.keys)
        MaterialLocalizations.of(listed)
            .formatMonthYear(DateTime.parse('$key-01')),
    };
    expect(names, containsAll(named));

    await drag.moveBy(const Offset(0, -900));
    await tester.pump();
    expect(rig.label, 'December 2026');
    expect(rig.indexReads, 1, reason: 'no pull to refresh');
    await drag.up();
    await rig.settle();
    expect(rig.label, isNull);
  });

  testWidgets('nothing_is_requested_while_it_moves', (tester) async {
    final thumbnails = Completer<void>();
    // Three months: a short drag stays among the tiles already asked for.
    final rig = await open(tester, {
      '2026-07': 30,
      '2026-06': 30,
      '2026-05': 30,
    }, heldThumbnails: thumbnails);
    final drag = await rig.grab();
    final before = rig.requests.length;

    // Just past the touch slop.
    await drag.moveBy(const Offset(0, 20));
    await tester.pump(const Duration(milliseconds: 50));
    thumbnails.complete();
    await rig.turn();
    expect(rig.requests.length, before, reason: 'queued ones wait too');

    for (var i = 0; i < 20; i++) {
      await drag.moveBy(const Offset(0, 25));
      await tester.pump(const Duration(milliseconds: 100));
    }
    await rig.turn();
    expect(rig.requests.length, before);
    await drag.up();
    await rig.settle();
  });

  testWidgets('a_queued_month_waits_until_the_handle_rests', (tester) async {
    final months = Completer<void>();
    // Small months: more are wanted than the three requests sent at once.
    final rig = await open(tester, _decade(3), heldMonths: months);
    expect(rig.monthReads, hasLength(3));

    final drag = await rig.grab();
    await drag.moveBy(const Offset(0, 20));
    months.complete();
    await rig.turn();
    expect(rig.monthReads, hasLength(3));

    await tester.pump(const Duration(milliseconds: 250));
    await rig.settle();
    expect(rig.monthReads.length, greaterThan(3), reason: 'it rested');
    await drag.up();
    await rig.settle();
  });

  testWidgets('release_loads_what_is_in_view', (tester) async {
    final rig = await open(tester, _decade(170));
    final first = rig.monthReads;
    final drag = await rig.grab();
    for (var i = 0; i < 8; i++) {
      await drag.moveBy(const Offset(0, 100));
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect(rig.monthReads, first);

    await drag.up();
    await rig.settle();

    expect(rig.monthReads.difference(first), {'2017-01', '2017-02'});
    expect(rig.thumbnailsOf('2017-01'), isNotEmpty);
    expect(rig.thumbnailsOf('2017-02'), isEmpty, reason: 'only beside');
  });
}

/// Ten years of months, newest first.
Map<String, int> _decade(int count) => {
  for (var year = 2026; year > 2016; year--)
    for (var month = 12; month > 0; month--)
      '$year-${'$month'.padLeft(2, '0')}': count,
};

const _index = '/api/photos/v1/timeline/buckets';
const _pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQ'
    'DwAEhQGAhWpzGAAAAABJRU5ErkJggg==';

class _Rig {
  _Rig(this.tester, this.months);

  final WidgetTester tester;
  final Map<String, int> months;
  final requests = <String>[];
  Completer<void>? heldMonths;
  Completer<void>? heldThumbnails;
  late AccountSession session;

  int get indexReads => requests.where((path) => path == _index).length;

  Set<String> get monthReads => {
    for (final path in requests)
      if (path.startsWith('$_index/')) path.split('/').last,
  };

  /// Thumbnail requests for the photos of one month.
  Iterable<String> thumbnailsOf(String month) => requests.where(
    (path) => path.contains('-8000-${month.replaceAll('-', '')}'),
  );

  Finder get handle =>
      find.byKey(const ValueKey('photos-library-timeline-handle'));

  String? get label {
    final text = find.byKey(const ValueKey('photos-library-timeline-label'));
    return text.evaluate().isEmpty ? null : tester.widget<Text>(text).data;
  }

  ScrollPosition get position => tester
      .state<ScrollableState>(
        find
            .descendant(
              of: find.byType(CustomScrollView),
              matching: verticalScrollable,
            )
            .first,
      )
      .position;

  /// Scrolls a little, which shows the handle, and takes hold of it.
  Future<TestGesture> grab() async {
    position.jumpTo(1);
    await tester.pump(const Duration(milliseconds: 300));
    return tester.startGesture(tester.getCenter(handle));
  }

  String _id(String month, int i) =>
      'stube:photos:asset:00000000-0000-7000-8000-'
      '${month.replaceAll('-', '')}${i.toString().padLeft(6, '0')}';

  http.StreamedResponse _response(List<int> body, String type) =>
      http.StreamedResponse(
        Stream.value(body),
        200,
        headers: {'content-type': type},
      );

  late final _client = MockClient.streaming((request, _) async {
    final path = request.url.path;
    requests.add(Uri.decodeFull(path));
    if (path.contains('/thumbnail/')) {
      await heldThumbnails?.future;
      return _response(base64Decode(_pixel), 'image/png');
    }
    if (path == _index) {
      return _response(
        utf8.encode(
          jsonEncode({
            'buckets': [
              for (final MapEntry(:key, :value) in months.entries)
                {'count': value, 'etag': '$key-$value', 'key': key},
            ],
          }),
        ),
        'application/json',
      );
    }
    await heldMonths?.future;
    final month = path.split('/').last;
    return _response(
      utf8.encode(
        jsonEncode({
          'items': [
            for (var i = 0; i < months[month]!; i++)
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': _id(month, i),
                'kind': 'photo',
                'taken_local': '$month-05T12:00:00',
                'thumb_v': 'v1',
              },
          ],
        }),
      ),
      'application/json',
    );
  });

  Future<void> pump() async {
    PhotosLibraryClient connect() => PhotosLibraryClient(
      session: session,
      httpClient: _client,
      isCurrent: () => true,
      refreshGeneration: () => 1,
    );
    final client = connect();
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosLibraryScreen(
            session: session,
            isSessionActive: (_) => true,
            createLoader: (_) => PhotosLibraryMonthLoader(
              readBuckets: client.listTimelineBuckets,
              readMonth: (key) => client.getTimelineBucket(key: key),
              isSessionCurrent: () => true,
              refreshGeneration: () => 1,
            ),
            createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
              accountKey: active.record.accountId,
              fetch:
                  ({
                    required assetId,
                    required thumbV,
                    required transfer,
                    required canSendRequest,
                  }) => client.getAssetThumbnail(
                    assetId: assetId,
                    thumbV: thumbV,
                    transfer: transfer,
                    canSendRequest: canSendRequest,
                  ),
            ),
          ),
        ),
      ),
    );
    await settle();
  }

  /// One turn of the network and a frame, well inside the 200 ms rest.
  Future<void> turn() async {
    for (var i = 0; i < 3; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 10));
    }
  }

  Future<void> settle() async {
    for (var i = 0; i < 12; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }
}
