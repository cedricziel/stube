// Synthetic captures of the search screen (photos-online-search group 9, task 9.2): the states the
// guide shows, at 390dp and at 320dp short height, in Day and in Evening. Everything on screen and
// on the wire is generated; the checks read the real widgets, not a mock of them.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/run_keeper.dart' show noticeLanguageChannel;
import 'package:photos/backup/stuck_notice.dart' show MethodChannelStuckNotice;
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/search_capture_fixture.dart';
import 'support/search_session.dart';

const _syntheticText = {
  'Show all albums (4)',
  'Search',
  'Search photos',
  'Search your photos',
  'Type a word to search.',
  'Results for “sunset”',
  'Results for “summer”',
  photosSearchEmptyTitle,
  photosSearchEmptyHint,
  'Photos is turned off',
  'Photos is turned off for this household.',
  "Search isn't available on this server right now",
  'Search is off on this server',
  'Forbidden',
  'You do not have access to search photos in this household.',
  "Can't check whether search is available",
  'Search is off until the server confirms it',
  'Search is off while it checks',
  'Checking search',
  'Retry',
  'Back',
  'Zoom in',
  'Library',
  'Albums',
  'A',
};

/// Text that is generated, not fixed: the held time and a synthetic photo's title.
final _generatedText = RegExp(
  r'^(Try again after \d{1,2}:\d{2}( [AP]M)?|Photo [0-5]|Summer [a-z ]+|\d+ items?( · Shared by Alex)?)$',
);

final _syntheticPath = RegExp(
  r'^/('
  r'\.well-known/(stube|openid-configuration)'
  r'|oauth/token'
  r'|api/v1/(search|me/session|household/(modules|members))'
  r'|api/photos/v1/(albums|status)'
  r'|api/photos/v1/timeline/buckets(/[0-9-]+)?'
  r'|api/photos/v1/assets/([0-9a-f-]{36})/thumbnail/(thumb|preview)'
  r')$',
);

void main() {
  late SignedInSearch app;
  final channels = <String>[];

  setUp(() async => app = await SignedInSearch.create());
  tearDown(() => app.dispose());

  /// A new signed-in app; its fixtures do real file work, so it is made outside the test clock.
  Future<void> fresh(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox.shrink());
    await real(tester, app.dispose);
    app = (await tester.runAsync(SignedInSearch.create))!;
  }

  Future<SearchCaptureScene> open(
    WidgetTester tester,
    SearchCapture capture,
  ) async {
    final scene = SearchCaptureScene(app, capture);
    await scene.show(tester);
    scene.expectState(tester);
    expect(tester.takeException(), isNull);
    channels
      ..clear()
      ..addAll(scene.channels);
    return scene;
  }

  /// Nothing on screen or on the wire is anything but generated, and nothing asks the device.
  void expectSyntheticAndQuiet(WidgetTester tester, SearchCaptureScene scene) {
    final texts = {
      for (final text in tester.widgetList<Text>(find.byType(Text)))
        text.data ?? text.textSpan!.toPlainText(),
    };
    final unknown = texts
        .difference(_syntheticText)
        .where((text) => !_generatedText.hasMatch(text));
    expect(unknown, isEmpty);
    for (final tile in tester.widgetList<StubeMediaTile>(
      find.byType(StubeMediaTile),
    )) {
      final uuid = tile.item.id.replaceFirst('stube:photos:asset:', '');
      expect(syntheticSearchAssets, contains(uuid));
      expect(tile.item.caption, matches(RegExp(r'^Photo [0-5]$')));
    }
    for (final request in scene.net.asked) {
      expect(request.url.host, endsWith('.example.org'));
      expect(request.url.path, matches(_syntheticPath));
      if (request.url.path == '/api/v1/search') {
        expect(
          syntheticQueries,
          contains(request.url.queryParameters['query']),
        );
        expect(
          request.url.queryParameters['type'],
          anyOf('photos/asset', 'photos/album'),
        );
      }
    }
    // Told at the start: the schedule, as the saved choice says, and the language of notices.
    // Asked at the start: whether a tap on the stuck notice opened the app (mobile-apps A42),
    // and nothing else of that channel.
    final told = {
      BackgroundTasks.channelName,
      noticeLanguageChannel.name,
      MethodChannelStuckNotice.channelName,
    };
    expect(scene.stuckAsked, everyElement('takeTap'));
    expect(
      scene.channels.where(
        (name) => !name.startsWith('flutter/') && !told.contains(name),
      ),
      isEmpty,
    );
    expect(
      scene.channels.where(
        (name) =>
            !told.contains(name) &&
            RegExp('permission|photo', caseSensitive: false).hasMatch(name),
      ),
      isEmpty,
      reason: 'no device permission prompt',
    );
  }

  /// Every control a person can see is one that works; the disabled field is a field, with its
  /// reason on screen, not a button that does nothing.
  void expectNoInactiveControls(WidgetTester tester) {
    for (final button in tester.widgetList<ButtonStyleButton>(
      find.bySubtype<ButtonStyleButton>(),
    )) {
      expect(button.onPressed, isNotNull);
    }
    for (final icon in tester.widgetList<IconButton>(find.byType(IconButton))) {
      expect(icon.onPressed, isNotNull);
    }
    final field = find.byType(TextField);
    if (field.evaluate().isNotEmpty &&
        !(tester.widget<TextField>(field).enabled ?? true)) {
      final helper = tester.widget<TextField>(field).decoration!.helperText;
      expect(helper, isNotNull, reason: 'a disabled field says why');
      expect(find.text(helper!), findsOneWidget);
    }
  }

  /// A way back to the Library is on screen and inside it.
  void expectNavigationReachable(WidgetTester tester) {
    final screen = Offset.zero & tester.view.physicalSize;
    final back = find.byType(BackButton);
    expect(back, findsOneWidget);
    expect(screen.contains(tester.getRect(back).topLeft), isTrue);
    expect(screen.contains(tester.getRect(back).bottomRight), isTrue);
    expect(find.byType(NavigationBar), findsNothing);
  }

  testWidgets('photos_search_capture_390dp_synthetic', (tester) async {
    final scene = await open(
      tester,
      const SearchCapture(SearchCaptureState.results),
    );

    final tiles = find.byType(StubeMediaTile);
    final first = tester.getRect(tiles.at(0));
    final second = tester.getRect(tiles.at(1));
    final third = tester.getRect(tiles.at(2));
    final fourth = tester.getRect(tiles.at(3));
    expect(first.left, 0);
    expect(first.width, closeTo((390 - 2 * 2) / 3, 0.1));
    expect(first.width, closeTo(first.height, 0.01));
    expect(second.left - first.right, closeTo(2, 0.01));
    expect(third.left - second.right, closeTo(2, 0.01));
    expect(third.right, closeTo(390, 0.01), reason: 'three columns');
    expect(fourth.left, first.left);
    expect(fourth.top - first.bottom, closeTo(2, 0.01));
    expect(
      find.descendant(of: find.byType(AppBar), matching: find.text('Search')),
      findsOneWidget,
    );
    expect(find.text('Results for “sunset”'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isTrue);
    expectNavigationReachable(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, scene);

    for (final state in [
      SearchCaptureState.idle,
      SearchCaptureState.noMatches,
      SearchCaptureState.denied,
    ]) {
      await fresh(tester);
      final other = await open(tester, SearchCapture(state));
      expectNavigationReachable(tester);
      expectNoInactiveControls(tester);
      expectSyntheticAndQuiet(tester, other);
    }
  });

  testWidgets('photos_search_capture_320dp_short_height_synthetic', (
    tester,
  ) async {
    final scene = await open(
      tester,
      const SearchCapture(SearchCaptureState.results, compact: true),
    );

    expect(tester.view.physicalSize, const Size(320, 480));
    final tiles = find.byType(StubeMediaTile);
    final first = tester.getRect(tiles.at(0));
    final second = tester.getRect(tiles.at(1));
    final third = tester.getRect(tiles.at(2));
    expect(first.left, 0);
    expect(first.width, closeTo((320 - 2 * 2) / 3, 0.1));
    expect(second.top, first.top);
    expect(third.top, first.top, reason: 'three columns at 320dp too');
    expect(third.right, closeTo(320, 0.01));
    expect(tiles.evaluate().length, 6);
    expect(tester.getRect(tiles.at(3)).top - first.bottom, closeTo(2, 0.01));

    // The grid scrolls to its last row and that row ends inside the screen.
    final scrollable = find.descendant(
      of: find.byType(StubeMediaGrid),
      matching: find.byType(Scrollable),
    );
    final position = tester.state<ScrollableState>(scrollable.first).position;
    position.jumpTo(position.maxScrollExtent);
    await tester.pump();
    final last = tester.getRect(tiles.last);
    expect(last.bottom, lessThanOrEqualTo(480));
    expect(
      tester.getRect(find.byType(TextField)).bottom,
      lessThan(tester.getRect(find.byType(StubeMediaGrid)).top),
      reason: 'the field stays above the grid',
    );
    expectNavigationReachable(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, scene);
  });

  testWidgets('photos_search_albums_capture_320dp_at_double_text', (
    tester,
  ) async {
    for (final evening in [false, true]) {
      await fresh(tester);
      final scene = await open(
        tester,
        SearchCapture(
          SearchCaptureState.albums,
          largeText: true,
          evening: evening,
        ),
      );

      expect(tester.view.physicalSize, const Size(320, 568));
      expect(tester.takeException(), isNull);
      for (final row in find.byType(PhotosAlbumRow).evaluate()) {
        final box = row.renderObject! as RenderBox;
        expect(box.size.height, greaterThanOrEqualTo(56));
        expect(box.size.width, lessThanOrEqualTo(320));
        expect(box.localToGlobal(Offset.zero).dx, greaterThanOrEqualTo(0));
      }
      for (final cover in find.byType(PhotosAlbumCover).evaluate()) {
        expect((cover.renderObject! as RenderBox).size, const Size(56, 56));
      }
      expectNoInactiveControls(tester);
      expectSyntheticAndQuiet(tester, scene);
    }
  });

  testWidgets('photos_search_capture_states_synthetic', (tester) async {
    for (final capture in SearchCapture.all.where((c) => !c.evening)) {
      await fresh(tester);
      final scene = await open(tester, capture);
      final label = capture.screen;

      expectNoInactiveControls(tester);
      expectSyntheticAndQuiet(tester, scene);
      switch (capture.state) {
        case SearchCaptureState.idle:
          expect(find.text('Type a word to search.'), findsOneWidget);
          expect(find.byType(StubeMediaTile), findsNothing, reason: label);
          expect(find.text('Retry'), findsNothing, reason: label);
        case SearchCaptureState.results:
          expect(find.byType(StubeMediaTile), findsNWidgets(6), reason: label);
        case SearchCaptureState.albums:
          expect(find.byType(PhotosAlbumRow), findsNWidgets(3), reason: label);
          expect(find.text('8 items · Shared by Alex'), findsOneWidget);
          expect(find.text('1 item'), findsOneWidget);
          for (final row in tester.widgetList<PhotosAlbumRow>(
            find.byType(PhotosAlbumRow),
          )) {
            expect(row.title, startsWith('Summer'));
          }
          // A short screen, or large text, leaves no room for a photo below the albums.
          if (find.byType(StubeMediaTile).evaluate().isNotEmpty) {
            final rows = tester.getRect(find.byType(PhotosAlbumRow).first);
            expect(
              rows.bottom,
              lessThan(tester.getRect(find.byType(StubeMediaTile).first).top),
              reason: 'albums sit above the photos',
            );
          }
        case SearchCaptureState.noMatches:
          expect(find.text(photosSearchEmptyHint), findsOneWidget);
          expect(find.byType(StubeMediaTile), findsNothing, reason: label);
          expect(find.text('Retry'), findsNothing, reason: label);
        case SearchCaptureState.turnedOff:
          expect(
            find.text('Photos is turned off for this household.'),
            findsOneWidget,
          );
          expect(find.text('Retry'), findsNothing, reason: label);
        case SearchCaptureState.notAvailable:
          expect(
            tester.widget<TextField>(find.byType(TextField)).enabled,
            isFalse,
          );
          expect(
            find.text('Search is off on this server'),
            findsOneWidget,
            reason: 'the disabled reason is on screen',
          );
          expect(find.text('Retry'), findsNothing, reason: 'nothing to retry');
          expect(find.byType(StubeMediaTile), findsNothing, reason: label);
        case SearchCaptureState.denied:
          expect(find.text('Forbidden'), findsOneWidget);
          expect(find.text('Retry'), findsNothing, reason: 'no retry for a no');
          expect(find.byType(StubeMediaTile), findsNothing, reason: label);
        case SearchCaptureState.preview:
          final preview = find.byType(PhotosSearchStillPreview);
          expect(preview, findsOneWidget);
          expect(
            find.descendant(of: preview, matching: find.text('Photo 2')),
            findsOneWidget,
          );
          expectNavigationReachable(tester);
          expect(find.byType(TextField), findsNothing);
          await tester.tap(find.byType(BackButton));
          await app.frames(tester);
          expect(find.byType(StubeMediaTile), findsNWidgets(6));
        case SearchCaptureState.cannotConfirm:
          expect(
            tester.widget<TextField>(find.byType(TextField)).enabled,
            isFalse,
          );
          expect(
            find.text('Search is off until the server confirms it'),
            findsOneWidget,
            reason: 'the disabled reason is on screen',
          );
          expect(find.widgetWithText(FilledButton, 'Retry'), findsOneWidget);
          expect(app.net.searches, isEmpty, reason: 'nothing is sent');
          expect(find.byType(StubeMediaTile), findsNothing, reason: label);
        case SearchCaptureState.foregroundReturn:
          expect(
            tester.widget<TextField>(find.byType(TextField)).enabled,
            isFalse,
          );
          expect(
            find.text('Search is off while it checks'),
            findsOneWidget,
            reason: 'the disabled reason is on screen',
          );
          expect(find.byType(StubeMediaTile), findsNothing, reason: label);
          expect(find.text('Results for “sunset”'), findsNothing);
          expect(
            app.net.searches,
            hasLength(1),
            reason: 'the return sent no new search while it checks',
          );
          await scene.release(tester);
          expect(
            find.byType(StubeMediaTile),
            findsNWidgets(6),
            reason: 'once confirmed, the retained query runs again',
          );
      }
    }
  });
}
