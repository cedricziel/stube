import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/run_keeper.dart' show noticeLanguageChannel;
import 'package:photos/backup/stuck_notice.dart' show MethodChannelStuckNotice;
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_capture_fixture.dart';
import 'support/library_grid_viewport.dart';
import 'support/vertical_scrollable.dart';

const _syntheticText = {
  'July 2026',
  'Select',
  '8 items',
  '1:23',
  'Jul 5',
  'Jul 4',
  'June 2026',
  '3 items',
  'Jun 5',
  'Library',
  'All',
  'Photos',
  'Videos',
  'Favourites',
  'Albums',
  'A',
  'No photos yet',
  'Photos in your household library will show up here.',
  'Back up your photos',
  'Photos is unavailable',
  'Try again in a moment.',
  'Retry',
  'Jul 5, 2026',
  '12:00 PM',
  'Photo 3 of 7',
};

final _syntheticPath = RegExp(
  r'^/(oauth/token'
  r'|api/v1/authz/check'
  r'|api/photos/v1/timeline/buckets(/2026-0[67])?'
  // Whether faces are recognised, asked when a photo opens.
  r'|api/photos/v1/status'
  r'|api/photos/v1/assets/([0-9a-f-]{36})/thumbnail/(thumb|preview))$',
);

void main() {
  late Phone phone;
  final channels = <String>[];
  // What the channel of the stuck notice was asked: it can also prompt for notifications.
  final stuckAsked = <String>[];

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  Future<LibraryCaptureFixture> open(
    WidgetTester tester,
    LibraryCapture capture, {
    bool seed = true,
  }) async {
    tester.view.physicalSize = capture.size;
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 1;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    channels.clear();
    stuckAsked.clear();
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (channel, handler, message) async {
      channels.add(channel);
      if (channel == MethodChannelStuckNotice.channelName) {
        stuckAsked.add(
          const StandardMethodCodec().decodeMethodCall(message).method,
        );
      }
      return handler?.call(message);
    };
    addTearDown(() => messenger.allMessagesHandler = null);

    final fixture = LibraryCaptureFixture(capture);
    addTearDown(fixture.client.close);
    await fixture.prepare(tester);
    if (seed) await real(tester, phone.seed);
    await tester.pumpWidget(fixture.app(phone));
    await fixture.settleScreen(tester);
    expect(tester.takeException(), isNull);
    return fixture;
  }

  void expectSyntheticAndQuiet(
    WidgetTester tester,
    LibraryCaptureFixture fixture,
  ) {
    final texts = {
      for (final text in tester.widgetList<Text>(find.byType(Text)))
        text.data ?? text.textSpan!.toPlainText(),
    };
    expect(texts.difference(_syntheticText), isEmpty);
    for (final tile in tester.widgetList<StubeMediaTile>(
      find.byType(StubeMediaTile),
    )) {
      final uuid = tile.item.id.replaceFirst('stube:photos:asset:', '');
      expect(syntheticLibraryAssets, contains(uuid));
    }
    expect(Uri.parse(home).host, endsWith('.example.org'));
    for (final request in fixture.discovery) {
      expect(request.method, 'GET');
      expect(request.host, Uri.parse(home).host);
      expect(request.query, isEmpty);
      expect(request.bodyLength, 0);
      expect(
        request.headers.keys.map((name) => name.toLowerCase()),
        everyElement(isNot(anyOf('authorization', 'cookie'))),
        reason: 'the public discovery request carries no credentials',
      );
    }
    for (final path in fixture.paths) {
      expect(path, matches(_syntheticPath));
      final uuid = _syntheticPath.firstMatch(path)!.group(3);
      if (uuid != null) expect(syntheticLibraryAssets, contains(uuid));
    }
    // Told at the start: the schedule, as the saved choice says, and the language of notices.
    // Asked at the start: whether a tap on the stuck notice opened the app (mobile-apps A42),
    // and nothing else of that channel.
    final told = {
      BackgroundTasks.channelName,
      noticeLanguageChannel.name,
      MethodChannelStuckNotice.channelName,
    };
    expect(stuckAsked, everyElement('takeTap'));
    expect(
      channels.where(
        (name) => !name.startsWith('flutter/') && !told.contains(name),
      ),
      isEmpty,
    );
    expect(
      channels.where(
        (name) =>
            !told.contains(name) &&
            RegExp('permission|photo', caseSensitive: false).hasMatch(name),
      ),
      isEmpty,
    );
  }

  void expectNoInactiveControls(WidgetTester tester) {
    for (final button in tester.widgetList<ButtonStyleButton>(
      find.bySubtype<ButtonStyleButton>(),
    )) {
      expect(button.onPressed, isNotNull);
    }
    for (final destination in tester.widgetList<NavigationDestination>(
      find.byType(NavigationDestination),
    )) {
      expect(destination.enabled, isTrue);
    }
  }

  void expectNavigationReachable(WidgetTester tester) {
    final height = tester.view.physicalSize.height;
    final bar = find.byType(NavigationBar);
    expect(tester.getRect(bar).bottom, lessThanOrEqualTo(height));
    for (final label in ['Library', 'Albums']) {
      final tab = find.descendant(of: bar, matching: find.text(label));
      expect(tab, findsOneWidget);
    }
    final account = find.byTooltip('Account');
    expect(account, findsOneWidget);
    expect(tester.getRect(account).bottom, lessThan(tester.getRect(bar).top));
  }

  testWidgets('photos_library_capture_390dp_synthetic', (tester) async {
    final fixture = await open(tester, LibraryCapture.library);

    final tiles = find.byType(StubeMediaTile);
    final first = tester.getRect(tiles.at(0));
    final second = tester.getRect(tiles.at(1));
    expect(
      find.descendant(
        of: tiles.at(1),
        matching: find.byIcon(Icons.motion_photos_on),
      ),
      findsOneWidget,
    );
    final third = tester.getRect(tiles.at(2));
    final fourth = tester.getRect(tiles.at(3));
    expect(first.left, 0);
    expect(first.width, closeTo((390 - 2 * 2) / 3, 0.1));
    expect(first.width, closeTo(first.height, 0.01));
    expect(second.left - first.right, closeTo(2, 0.01));
    expect(third.left - second.right, closeTo(2, 0.01));
    expect(third.right, closeTo(390, 0.01));
    expect(fourth.left, first.left);
    expect(fourth.top - first.bottom, closeTo(2, 0.01));
    expect(visibleTileIds(tester), hasLength(11));
    expect(find.text('July 2026'), findsOneWidget);
    // Without day headings, June's heading fits below July's photos.
    expect(find.text('Select').hitTestable(), findsNWidgets(2));
    expect(find.text('8 items'), findsOneWidget);
    expect(find.byKey(StubeMediaTile.favouriteBadgeKey), findsNWidgets(2));
    expect(find.byKey(StubeMediaTile.durationBadgeKey), findsOneWidget);
    expect(find.text('1:23'), findsOneWidget);
    expect(find.text('Jul 5'), findsOneWidget);
    expect(find.text('Jul 4'), findsOneWidget);
    expect(find.text('Sunday, July 5, 2026'), findsNothing);
    expect(
      find.descendant(of: find.byType(AppBar), matching: find.text('Library')),
      findsOneWidget,
    );

    expectNavigationReachable(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, fixture);
  });

  testWidgets('photos_library_capture_320dp_short_height_synthetic', (
    tester,
  ) async {
    final fixture = await open(tester, LibraryCapture.compact);

    final tiles = find.byType(StubeMediaTile);
    final first = tester.getRect(tiles.at(0));
    final second = tester.getRect(tiles.at(1));
    expect(
      find.descendant(
        of: tiles.at(1),
        matching: find.byIcon(Icons.motion_photos_on),
      ),
      findsOneWidget,
    );
    final third = tester.getRect(tiles.at(2));
    expect(first.left, 0);
    expect(first.width, closeTo((320 - 2) / 2, 0.1));
    expect(second.top, first.top);
    expect(second.right, closeTo(320, 0.01));
    expect(third.left, first.left);
    expect(third.top - first.bottom, closeTo(2, 0.01));

    final scrollable = find.descendant(
      of: find.byType(PhotosLibraryTimelineGrid),
      matching: verticalScrollable,
    );
    final position = tester.state<ScrollableState>(scrollable.first).position;
    position.jumpTo(position.maxScrollExtent);
    await tester.pump();

    final barTop = tester.getTopLeft(find.byType(NavigationBar)).dy;
    final bottoms = [
      for (final tile in tester.widgetList(tiles))
        tester.getRect(find.byWidget(tile)).bottom,
    ];
    expect(bottoms.reduce((a, b) => a > b ? a : b), lessThanOrEqualTo(barTop));

    expectNavigationReachable(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, fixture);
  });

  testWidgets('photos_library_capture_states_synthetic', (tester) async {
    final empty = await open(tester, LibraryCapture.empty);

    expect(find.text('No photos yet'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);
    expect(find.text('Retry'), findsNothing);
    // The one action of an empty Library on a phone that can back up.
    expect(find.byType(FilledButton), findsOneWidget);
    expect(
      find.widgetWithText(FilledButton, 'Back up your photos'),
      findsOneWidget,
    );
    expect(find.byType(TextButton), findsNothing);
    expect(find.byType(OutlinedButton), findsNothing);
    expectNavigationReachable(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, empty);

    await tester.pumpWidget(const SizedBox.shrink());
    final failing = await open(tester, LibraryCapture.error, seed: false);

    expect(find.text('Photos is unavailable'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
    expect(find.byType(StubeMediaTile), findsNothing);
    final retry = find.widgetWithText(FilledButton, 'Retry');
    expect(retry, findsOneWidget);
    expect(tester.widget<FilledButton>(retry).onPressed, isNotNull);
    expectNavigationReachable(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, failing);

    await tester.tap(retry);
    await settle(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
    );
    expect(find.byType(StubeMediaTile), findsWidgets);
    expect(find.text('Retry'), findsNothing);
    const index = '/api/photos/v1/timeline/buckets';
    expect(failing.paths.where((path) => path == index), hasLength(2));
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, failing);
  });

  /// Every viewer control sits inside the screen at the token touch size.
  void expectViewerControlsInside(WidgetTester tester, List<String> tooltips) {
    final tokens = Theme.of(
      tester.element(find.byType(PhotosLibraryStillPreview)),
    ).extension<StubeTokens>()!;
    final screen = Offset.zero & tester.view.physicalSize;
    final padding = tester.view.padding;
    final safe = Rect.fromLTRB(
      padding.left,
      padding.top,
      screen.width - padding.right,
      screen.height - padding.bottom,
    );
    for (final tooltip in tooltips) {
      final control = find.byTooltip(tooltip);
      expect(control, findsOneWidget, reason: tooltip);
      final rect = tester.getRect(control);
      expect(safe.contains(rect.topLeft), isTrue, reason: tooltip);
      expect(safe.contains(rect.bottomRight - const Offset(1, 1)), isTrue);
      expect(rect.width, greaterThanOrEqualTo(tokens.touchTarget));
      expect(rect.height, greaterThanOrEqualTo(tokens.touchTarget));
    }
    final label = tester.getRect(find.text('Photo 3 of 7'));
    expect(safe.contains(label.topLeft), isTrue);
    expect(safe.contains(label.bottomRight - const Offset(1, 1)), isTrue);
  }

  void expectViewerPicture(WidgetTester tester) {
    final image = tester.getRect(
      find.byKey(const ValueKey('photos-library-still-zoom-surface')),
    );
    final bar = tester.getRect(find.byTooltip('Next photo'));
    expect(image.height, greaterThan(150));
    expect(image.bottom, lessThanOrEqualTo(bar.top));
    expect(image.left, greaterThanOrEqualTo(0));
    expect(image.right, lessThanOrEqualTo(tester.view.physicalSize.width));
  }

  testWidgets('library_month_home_end', (tester) async {
    final fixture = await open(tester, LibraryCapture.stillViewer);
    final image = find.byKey(const ValueKey('photos-library-still-image'));
    tester.widget<Focus>(image).focusNode!.requestFocus();
    await tester.pump();
    for (final (key, position) in [
      (LogicalKeyboardKey.end, 7),
      (LogicalKeyboardKey.home, 1),
    ]) {
      await tester.sendKeyEvent(key);
      await settleOrFail(
        tester,
        done: () =>
            find.text('Photo $position of 7').evaluate().isNotEmpty &&
            find
                .descendant(of: image, matching: find.byType(RawImage))
                .evaluate()
                .any((e) => (e.widget as RawImage).image != null),
        what: 'photo $position',
      );
      await tester.sendKeyEvent(key);
      await tester.pump();
    }
    expect(
      fixture.paths
          .where((path) => path.endsWith('/thumbnail/preview'))
          .map((path) => path.split('/').reversed.elementAt(2)),
      [
        for (final n in [3, 7, 1]) '00000000-0000-7000-8000-00000000000$n',
      ],
    );
  });

  testWidgets('the wide capture shows the photo beside the grid', (
    tester,
  ) async {
    await open(tester, LibraryCapture.stillViewerWide);
    expect(find.byType(StubeMediaTile), findsAtLeastNWidgets(8));
    expect(find.byTooltip('Close photo'), findsOneWidget);
    expect(find.byTooltip('Next photo'), findsOneWidget);
  });

  testWidgets('library_motion_preview', (tester) async {
    final fixture = await open(tester, LibraryCapture.stillViewerCompact);
    await tester.tap(find.byTooltip('Previous photo'));
    await settleOrFail(
      tester,
      what: 'the selected Library preview',
      done: () => find.text('Play motion').evaluate().isNotEmpty,
    );
    expect(find.text('Play motion'), findsOneWidget);
    await tester.tap(find.byTooltip('Next photo'));
    await settleOrFail(
      tester,
      what: 'the selected Library preview',
      done: () => find.text('Photo 3 of 7').evaluate().isNotEmpty,
    );
    expect(find.text('Play motion'), findsNothing);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expectSyntheticAndQuiet(tester, fixture);
  });

  testWidgets('photos_library_still_navigation_capture_390dp_synthetic', (
    tester,
  ) async {
    final fixture = await open(tester, LibraryCapture.stillViewer);

    expect(find.text('Photo 3 of 7'), findsOneWidget);
    expectViewerControlsInside(tester, [
      'Back to Library',
      'Previous photo',
      'Next photo',
    ]);
    expect(find.byTooltip('Reset zoom'), findsNothing, reason: 'only zoomed');
    expectViewerPicture(tester);
    expectNoInactiveControls(tester);
    expectSyntheticAndQuiet(tester, fixture);
    expect(fixture.paths.any((path) => path.endsWith('/preview')), isTrue);
  });

  testWidgets(
    'photos_library_still_navigation_capture_320dp_short_height_synthetic',
    (tester) async {
      final fixture = await open(tester, LibraryCapture.stillViewerCompact);

      expect(tester.view.physicalSize, const Size(320, 480));
      expectViewerControlsInside(tester, [
        'Back to Library',
        'Previous photo',
        'Next photo',
      ]);
      expectViewerPicture(tester);
      expectNoInactiveControls(tester);
      expectSyntheticAndQuiet(tester, fixture);
    },
  );
}
