import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/library_session.dart';
import 'support/vertical_scrollable.dart';

/// Go to month and the list's keys, on the real Library screen.
void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-go-to');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<_Rig> open(WidgetTester tester, Map<String, int> months) async {
    tester.view.physicalSize = const Size(390, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rig = _Rig(tester, months)
      ..session = await librarySession(tester, locks);
    await rig.pump();
    return rig;
  }

  testWidgets('the_button_is_only_on_the_library_tab', (tester) async {
    await open(tester, {
      '2026-07': 3,
      '2026-06': 0,
      '2025-03': 3,
      '2019-11': 3,
    });

    expect(find.byTooltip('Go to month'), findsOneWidget);

    await tester.tap(find.text('Albums'));
    await tester.pump();
    expect(find.byTooltip('Go to month'), findsNothing);

    await tester.tap(find.text('Library').last);
    await tester.pump();
    expect(find.byTooltip('Go to month'), findsOneWidget);
  });

  testWidgets('offers_only_months_with_photos', (tester) async {
    final rig = await open(tester, {
      '2026-07': 3,
      '2026-06': 0,
      '2025-03': 3,
      '2019-11': 3,
    });

    await tester.tap(find.byTooltip('Go to month'));
    await rig.settle();
    expect(rig.choices, ['2026', '2025', '2019']);
    expect(find.byType(TextField), findsNothing);

    await rig.choose('2026');
    expect(rig.choices, ['July 2026']);
  });

  testWidgets('shows_the_month_and_announces_it_once', (tester) async {
    final semantics = tester.ensureSemantics();
    final spoken = <Map<Object?, Object?>>[];
    tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler(
      SystemChannels.accessibility,
      (message) async => spoken.add(message! as Map<Object?, Object?>),
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler(
        SystemChannels.accessibility,
        null,
      ),
    );
    final rig = await open(tester, {
      for (var year = 2026; year > 2016; year--)
        for (var month = 12; month > 0; month--)
          '$year-${'$month'.padLeft(2, '0')}': 40,
    });
    final before = rig.monthReads;
    final thumbnails = rig.thumbnailMonths;
    spoken.clear();

    await tester.tap(find.byTooltip('Go to month'));
    await rig.settle();
    await rig.choose('2019');
    await rig.choose('March 2019');

    final heading = find.text('March 2019');
    expect(heading, findsOneWidget);
    expect(
      tester.getTopLeft(heading).dy - tester.getTopLeft(rig.list).dy,
      inInclusiveRange(0, 32),
      reason: 'its first photo is below the heading',
    );
    expect(find.byKey(rig.tile('2019-03', 0)), findsOneWidget);
    expect(Focus.of(tester.element(heading)).hasPrimaryFocus, isTrue);
    final node = tester.getSemantics(heading);
    expect('March 2019'.allMatches(node.label), hasLength(1));
    expect(
      [
        for (final message in spoken)
          if (message['type'] == 'announce' || message['type'] == 'focus')
            (message['type'], message['nodeId']),
      ],
      [('focus', node.id)],
    );
    expect(rig.monthReads.difference(before), {
      '2019-04',
      '2019-03',
      '2019-02',
    });
    expect(
      rig.thumbnailMonths.difference(thumbnails),
      isNot(contains(anyOf(startsWith('202'), '2019-12', '2019-05'))),
    );
    semantics.dispose();
  });

  testWidgets('home_and_end_reach_both_ends', (tester) async {
    final rig = await open(tester, {
      for (var month = 9; month > 0; month--) '2026-0$month': 40,
    });
    Focus.of(tester.element(find.byKey(rig.tile('2026-09', 0)))).requestFocus();
    await tester.tap(find.byKey(rig.tile('2026-09', 0)));
    await rig.settle();
    await tester.tap(find.byTooltip('Back to Library'));
    await rig.settle();
    final view = rig.position.viewportDimension;

    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyEvent(key);
      await rig.settle();
    }

    await press(LogicalKeyboardKey.pageDown);
    expect(rig.position.pixels, view);
    await press(LogicalKeyboardKey.pageDown);
    expect(rig.position.pixels, 2 * view);
    await press(LogicalKeyboardKey.pageUp);
    expect(rig.position.pixels, view);

    await press(LogicalKeyboardKey.end);
    expect(find.byKey(rig.tile('2026-01', 39)).hitTestable(), findsOneWidget);
    expect(rig.position.pixels, rig.position.maxScrollExtent);

    await press(LogicalKeyboardKey.home);
    expect(rig.position.pixels, 0);
  });

  testWidgets('the_chooser_closes_when_access_is_lost', (tester) async {
    final rig = await open(tester, {'2026-07': 3});
    await tester.tap(find.byTooltip('Go to month'));
    await rig.settle();
    // The month sheet, which opens over the leaving year sheet.
    await rig.choose('2026');

    rig.denied = true;
    rig.refreshRequest++;
    await rig.pump();

    expect(find.byType(StubeSheet), findsNothing);
    expect(find.byTooltip('Go to month'), findsNothing);
  });
}

const _index = '/api/photos/v1/timeline/buckets';
const _pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

class _Previews extends Fake implements OwnerAlbumContentsClient {
  @override
  bool get endSessionOnAuthenticationFailure => false;

  @override
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) async => Stream.value(base64Decode(_pixel));
}

class _Rig {
  _Rig(this.tester, this.months);

  final WidgetTester tester;
  final Map<String, int> months;
  final requests = <String>[];
  var denied = false;
  var refreshRequest = 0;
  late AccountSession session;

  Set<String> get monthReads => {
    for (final path in requests)
      if (path.startsWith('$_index/')) path.split('/').last,
  };

  Set<String> get thumbnailMonths => {
    for (final path in requests)
      if (RegExp(r'-8000-(\d{4})(\d{2})').firstMatch(path) case final match?)
        '${match[1]}-${match[2]}',
  };

  Finder get list => find.byType(CustomScrollView);

  /// The rows of the open sheet, top to bottom.
  List<String> get choices => [
    for (final tile in tester.widgetList<ListTile>(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.byType(ListTile),
      ),
    ))
      (tile.title! as Text).data!,
  ];

  Future<void> choose(String label) async {
    final row = find.widgetWithText(ListTile, label);
    await tester.ensureVisible(row);
    await tester.pump();
    await tester.tap(row);
    await settle();
  }

  ScrollPosition get position => tester
      .state<ScrollableState>(
        find.descendant(of: list, matching: verticalScrollable).first,
      )
      .position;

  String _id(String month, int i) =>
      'stube:photos:asset:00000000-0000-7000-8000-'
      '${month.replaceAll('-', '')}${i.toString().padLeft(6, '0')}';

  Key tile(String month, int i) =>
      ValueKey('photos-library-item-${_id(month, i)}');

  http.StreamedResponse _response(int status, List<int> body, String type) =>
      http.StreamedResponse(
        Stream.value(body),
        status,
        headers: {'content-type': type},
      );

  http.StreamedResponse _json(Object body) =>
      _response(200, utf8.encode(jsonEncode(body)), 'application/json');

  late final _client = MockClient.streaming((request, _) async {
    final path = request.url.path;
    requests.add(Uri.decodeFull(path));
    if (path.contains('/thumbnail/')) {
      return _response(200, base64Decode(_pixel), 'image/png');
    }
    if (denied) {
      return _response(
        403,
        utf8.encode(
          jsonEncode({
            'type': 'urn:stube:problem:forbidden',
            'title': 'Forbidden',
            'status': 403,
          }),
        ),
        'application/problem+json',
      );
    }
    if (path == _index) {
      return _json({
        'buckets': [
          for (final MapEntry(:key, :value) in months.entries)
            {'count': value, 'etag': '$key-$value', 'key': key},
        ],
      });
    }
    final month = path.split('/').last;
    return _json({
      'items': [
        // Four days, so a loaded month is taller than its estimate.
        for (var i = 0; i < months[month]!; i++)
          {
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'id': _id(month, i),
            'kind': 'photo',
            'taken_local': '$month-0${9 - i ~/ 10}T12:00:00',
            'thumb_v': 'v1',
          },
      ],
    });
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
        home: PhotosLibraryNavigation(
          albums: const Text('Albums slot'),
          accountName: 'Alex',
          onAccount: () {},
          library: PhotosLibraryScreen(
            session: session,
            refreshRequest: refreshRequest,
            isSessionActive: (_) => true,
            createPreviewClient: ({required session, required isCurrent}) =>
                _Previews(),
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

  Future<void> settle() async {
    for (var i = 0; i < 12; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }
}
