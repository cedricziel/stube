import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/library_session.dart';

/// The real Library screen over a synthetic server, as one list of all months.
void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-continuous');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<_Rig> open(
    WidgetTester tester, {
    Map<String, int> months = const {'2026-07': 30, '2026-06': 30},
    bool tabs = false,
    bool saved = false,
    Set<String> unreachable = const {},
  }) async {
    tester.view.physicalSize = const Size(390, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rig = _Rig(tester, {...months})
      ..session = await librarySession(tester, locks)
      ..tabs = tabs
      ..unreachable.addAll(unreachable);
    if (saved) rig.directory = Directory('${locks.path}/cache');
    await rig.pump();
    return rig;
  }

  testWidgets('months_in_view_are_loaded', (tester) async {
    final rig = await open(
      tester,
      months: {for (var m = 9; m > 0; m--) '2026-0$m': 30},
    );
    expect(rig.monthReads, {'2026-09', '2026-08'}, reason: 'and one beside');
    expect(find.text('Older'), findsNothing);
    expect(find.text('Newer'), findsNothing);

    rig.position.jumpTo(rig.position.maxScrollExtent);
    await rig.settle();

    expect(rig.monthReads, containsAll(['2026-01', '2026-02']));
    expect(rig.monthReads, isNot(contains('2026-05')));
    expect(find.byKey(rig.tile('2026-01', 29)), findsOneWidget);
  });

  testWidgets('an_unsaved_month_says_it_needs_the_server', (tester) async {
    final rig = await open(
      tester,
      months: {'2026-07': 3, '2026-06': 3},
      saved: true,
      unreachable: {'2026-06'},
    );

    expect(find.byKey(rig.tile('2026-07', 0)), findsOneWidget);
    expect(find.text('June 2026'), findsOneWidget);
    expect(find.text('Its photos need the server'), findsOneWidget);

    rig.unreachable.clear();
    await tester.tap(find.text('Retry'));
    await rig.settle();

    expect(find.text('Its photos need the server'), findsNothing);
    expect(find.byKey(rig.tile('2026-06', 0)), findsOneWidget);
    expect(rig.indexReads, 1, reason: 'only the month was asked again');
  });

  testWidgets('the_library_tab_goes_to_the_newest_photo', (tester) async {
    final rig = await open(
      tester,
      months: {'2026-07': 60, '2026-06': 60, '2026-05': 60},
      tabs: true,
    );
    rig.position.jumpTo(rig.position.maxScrollExtent);
    await rig.settle();

    await tester.tap(find.widgetWithText(NavigationDestination, 'Library'));
    await rig.settle();

    expect(rig.position.pixels, 0);
    expect(find.byKey(rig.tile('2026-07', 0)), findsOneWidget);
    expect(rig.indexReads, 1, reason: 'no refresh');

    // While selecting, the tab leaves the place alone.
    await tester.tap(find.text('Select').first);
    await rig.settle();
    rig.position.jumpTo(900);
    await rig.settle();
    await tester.tap(find.widgetWithText(NavigationDestination, 'Library'));
    await rig.settle();
    expect(rig.position.pixels, 900);
  });

  testWidgets('a_pull_refreshes_only_at_the_newest_end', (tester) async {
    final rig = await open(tester);
    Future<void> pull() async {
      await tester.drag(find.byType(CustomScrollView), const Offset(0, 300));
      await rig.settle();
    }

    rig.position.jumpTo(900);
    await rig.settle();
    await pull();
    expect(rig.indexReads, 1);
    expect(rig.position.pixels, lessThan(900), reason: 'it only scrolls');

    rig.position.jumpTo(0);
    await rig.settle();
    await pull();
    expect(rig.indexReads, 2);
  });

  testWidgets('back_from_a_photo_returns_to_its_tile', (tester) async {
    final rig = await open(tester);
    rig.position.jumpTo(rig.position.maxScrollExtent - 100);
    await rig.settle();
    final tile = find.byKey(rig.tile('2026-06', 25));
    final top = tester.getTopLeft(tile);

    await tester.tap(tile);
    await rig.settle();
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    await tester.tap(find.byTooltip('Back to Library'));
    await rig.settle();

    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(tester.getTopLeft(tile), top);
    final focused = tester.widget<InkWell>(
      find.descendant(of: tile, matching: find.byType(InkWell)),
    );
    expect(focused.focusNode!.hasPrimaryFocus, isTrue);
  });

  testWidgets('selecting_in_another_month_is_explained', (tester) async {
    final rig = await open(
      tester,
      months: {'2026-07': 3, '2026-06': 3, '2026-05': 90, '2026-04': 90},
    );
    await tester.tap(find.text('Select').first);
    await rig.settle();

    await tester.tap(find.byKey(rig.tile('2026-06', 0)));
    await rig.settle();

    const explained = 'Only photos from July 2026 can be selected now.';
    expect(find.text(explained), findsOneWidget);
    expect(find.text('0 selected'), findsOneWidget);
    expect(
      tester.getSemantics(find.text(explained)).flagsCollection.isLiveRegion,
      isTrue,
    );

    await tester.tap(find.byKey(rig.tile('2026-07', 0)));
    await rig.settle();
    expect(find.text(explained), findsNothing);
    expect(find.text('1 selected'), findsOneWidget);

    // Far from July, which stays loaded as long as it is selected from.
    rig.position.jumpTo(rig.position.maxScrollExtent);
    await rig.settle();
    expect(find.text('1 selected'), findsOneWidget);
    rig.position.jumpTo(0);
    await rig.settle();
    expect(rig.reads('2026-07'), 1);
    expect(find.text('1 selected'), findsOneWidget);
  });

  testWidgets('a_thumbnail_arriving_does_not_cut_the_rows_again', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rig = _Rig(tester, {'2026-07': 3})
      ..session = await librarySession(tester, locks)
      ..held = Completer<void>();
    await rig.pump();
    List<PhotosLibraryTimelineMonth> drawn() => tester
        .widget<PhotosLibraryTimelineGrid>(
          find.byType(PhotosLibraryTimelineGrid),
        )
        .months;
    final before = drawn();
    expect(find.byType(RawImage), findsNothing);

    rig.held!.complete();
    await rig.settle();

    expect(find.byType(RawImage), findsNWidgets(3));
    expect(identical(drawn(), before), isTrue);
  });

  testWidgets('a_refresh_with_new_photos_keeps_the_place', (tester) async {
    final rig = await open(
      tester,
      months: {'2026-07': 6, '2026-06': 60, '2026-05': 60},
    );
    rig.position.jumpTo(900);
    await rig.settle();
    final tile = find.byKey(rig.tile('2026-06', 18));
    final top = tester.getTopLeft(tile);

    rig.months = {'2026-08': 30, ...rig.months, '2026-07': 12};
    rig.refreshRequest++;
    await rig.pump();

    expect(rig.indexReads, 2);
    expect(tester.getTopLeft(tile), top);
  });
}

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

  /// Photo counts, newest month first.
  Map<String, int> months;
  final unreachable = <String>{};
  final requests = <String>[];
  var tabs = false;
  var refreshRequest = 0;

  /// Where the Photos app's saved copy goes; null as in Hub.
  Directory? directory;

  /// Holds back every thumbnail until it completes.
  Completer<void>? held;
  late AccountSession session;
  SavedPhotosLibrary? _saved;

  int get indexReads => requests.where((path) => path == _index).length;

  int reads(String month) =>
      requests.where((path) => path == '$_index/$month').length;

  Set<String> get monthReads => {
    for (final path in requests)
      if (path.startsWith('$_index/')) path.split('/').last,
  };

  ScrollPosition get position => tester
      .state<ScrollableState>(
        find
            .descendant(
              of: find.byType(CustomScrollView),
              matching: find.byType(Scrollable),
            )
            .first,
      )
      .position;

  String _id(String month, int i) =>
      'stube:photos:asset:00000000-0000-7000-8000-'
      '${month.replaceAll('-', '')}${i.toString().padLeft(6, '0')}';

  Key tile(String month, int i) =>
      ValueKey('photos-library-item-${_id(month, i)}');

  late final _client = MockClient.streaming((request, _) async {
    final path = request.url.path;
    requests.add(path);
    if (path.contains('/thumbnail/')) {
      await held?.future;
      return _bytes(base64Decode(_pixel), 'image/png');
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
    if (unreachable.contains(month)) {
      throw http.ClientException('Network is unreachable');
    }
    return _json({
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
    });
  });

  Widget _app() {
    PhotosLibraryClient connect() => PhotosLibraryClient(
      session: session,
      httpClient: _client,
      isCurrent: () => true,
      refreshGeneration: () => 1,
    );
    final directory = this.directory;
    final saved = directory == null
        ? null
        : _saved ??= SavedPhotosLibrary(
            client: connect(),
            session: session,
            isCurrent: () => true,
            directory: directory,
          );
    final client = connect();
    final screen = PhotosLibraryScreen(
      session: session,
      offline: saved?.offline,
      refreshRequest: refreshRequest,
      isSessionActive: (_) => true,
      createPreviewClient: ({required session, required isCurrent}) =>
          _Previews(),
      createLoader: (_) => PhotosLibraryMonthLoader(
        readBuckets: saved?.listTimelineBuckets ?? client.listTimelineBuckets,
        readMonth:
            saved?.getTimelineBucket ??
            (key) => client.getTimelineBucket(key: key),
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
            }) => (saved?.getAssetThumbnail ?? client.getAssetThumbnail)(
              assetId: assetId,
              thumbV: thumbV,
              transfer: transfer,
              canSendRequest: canSendRequest,
            ),
      ),
    );
    return MaterialApp(
      theme: StubeTheme.light(),
      home: tabs
          ? PhotosLibraryNavigation(
              library: screen,
              albums: const Text('Albums slot'),
              accountName: 'Alex',
              onAccount: () {},
            )
          : Scaffold(body: screen),
    );
  }

  Future<void> pump() async {
    await tester.pumpWidget(_app());
    await settle();
  }

  Future<void> settle() async {
    // The saved copy takes several turns of real file work.
    for (var i = 0; i < (directory == null ? 12 : 80); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }
}

const _index = '/api/photos/v1/timeline/buckets';
const _pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

http.StreamedResponse _bytes(List<int> body, String type) =>
    http.StreamedResponse(
      Stream.value(body),
      200,
      headers: {'content-type': type},
    );

http.StreamedResponse _json(Object body) =>
    _bytes(utf8.encode(jsonEncode(body)), 'application/json');
