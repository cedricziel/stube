// The filter chips above the Library: all, photos, videos and favourites.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/library_capture_fixture.dart';

void main() {
  late Phone phone;

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  Future<LibraryCaptureFixture> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
    bool noVideos = false,
  }) async {
    await tester.runAsync(loadBundledFont);
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final fixture = LibraryCaptureFixture(LibraryCapture.library)
      ..noVideos = noVideos;
    addTearDown(fixture.client.close);
    await real(tester, phone.seed);
    await fixture.prepare(tester);
    await tester.pumpWidget(fixture.app(phone));
    await settle(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
    );
    return fixture;
  }

  Finder chip(String label) => find.widgetWithText(ChoiceChip, label);

  List<bool> selected(WidgetTester tester) => [
    for (final label in ['All', 'Photos', 'Videos', 'Favourites'])
      tester.widget<ChoiceChip>(chip(label)).selected,
  ];

  int videoTiles() => find
      .byWidgetPredicate((w) => w is StubeMediaTile && w.item.duration != null)
      .evaluate()
      .length;

  Future<void> choose(
    WidgetTester tester,
    String label,
    bool Function() shown,
  ) async {
    await tester.ensureVisible(chip(label));
    await tester.pump();
    await tester.tap(chip(label));
    await settle(tester, done: shown);
  }

  testWidgets('each_chip_asks_the_server_for_its_items', (tester) async {
    final fixture = await open(tester);
    expect(selected(tester), [true, false, false, false]);

    for (final (label, query, tiles) in [
      ('Videos', {'kind': 'video'}, 1),
      ('Photos', {'kind': 'photo'}, 7),
      ('Favourites', {'view': 'favourites'}, 2),
      ('All', <String, String>{}, 8),
    ]) {
      fixture.timelineQueries.clear();
      await choose(
        tester,
        label,
        () =>
            fixture.timelineQueries.length > 1 &&
            find
                .text('$tiles ${tiles == 1 ? 'item' : 'items'}')
                .evaluate()
                .isNotEmpty,
      );
      expect(fixture.timelineQueries, everyElement(query), reason: label);
      expect(
        find.text('$tiles ${tiles == 1 ? 'item' : 'items'}'),
        findsOneWidget,
      );
      expect(tester.widget<ChoiceChip>(chip(label)).selected, isTrue);
    }
    expect(videoTiles(), 1);
  });

  testWidgets('an_empty_filter_says_so_and_keeps_the_chips', (tester) async {
    await open(tester, noVideos: true);

    await choose(
      tester,
      'Videos',
      () => find.text('No videos yet').evaluate().isNotEmpty,
    );

    expect(find.text('No videos yet'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
    expect(selected(tester), [false, false, true, false]);
  });

  testWidgets('the_filter_stays_while_the_person_switches_tabs', (
    tester,
  ) async {
    await open(tester);
    await choose(
      tester,
      'Videos',
      () => find.text('1 item').evaluate().isNotEmpty,
    );

    await tester.tap(find.widgetWithText(NavigationDestination, 'Albums'));
    await settle(tester, done: () => chip('Videos').evaluate().isEmpty);
    await tester.tap(find.widgetWithText(NavigationDestination, 'Library'));
    await settle(tester, done: () => find.text('1 item').evaluate().isNotEmpty);

    expect(selected(tester), [false, false, true, false]);
  });

  testWidgets('a_filtered_library_is_not_saved_over_the_whole_one', (
    tester,
  ) async {
    await open(tester);
    File? index() => phone.root
        .listSync(recursive: true)
        .whereType<File>()
        .where((f) => f.path.contains('photos-library'))
        .where((f) => f.path.endsWith('index.json'))
        .firstOrNull;
    await settle(tester, done: () => index() != null);
    final whole = index()!.readAsStringSync();

    await choose(
      tester,
      'Videos',
      () => find.text('1 item').evaluate().isNotEmpty,
    );
    await settle(tester);

    expect(index()!.readAsStringSync(), whole);
  });

  testWidgets('the_chips_are_slim_pills_with_a_full_size_target', (
    tester,
  ) async {
    await open(tester);

    for (final label in ['All', 'Favourites']) {
      final look = find.descendant(of: chip(label), matching: find.byType(Ink));
      expect(tester.getSize(look).height, closeTo(32, 2), reason: label);
      expect(tester.getSize(chip(label)).height, 48, reason: label);
      expect(
        (tester.widget<Ink>(look).decoration! as ShapeDecoration).shape,
        isA<StadiumBorder>(),
      );
    }
  });

  testWidgets('the_month_heading_is_bold', (tester) async {
    await open(tester);

    final heading = tester.widget<Text>(
      find.byKey(const ValueKey('photos-library-month-heading')),
    );
    final theme = Theme.of(tester.element(find.byType(ChoiceChip).first));
    expect(heading.style!.fontSize, theme.textTheme.headlineSmall!.fontSize);
    expect(heading.style!.fontWeight, theme.textTheme.titleLarge!.fontWeight);
  });

  testWidgets('the_chips_wrap_at_320_with_large_text', (tester) async {
    await open(tester, size: const Size(320, 640), textScale: 2);

    for (final label in ['All', 'Photos', 'Videos', 'Favourites']) {
      expect(tester.getSize(chip(label)).height, greaterThanOrEqualTo(48));
      expect(tester.getRect(chip(label)).right, lessThanOrEqualTo(320));
    }
    await choose(
      tester,
      'Favourites',
      () => find.text('2 items').evaluate().isNotEmpty,
    );
    expect(selected(tester), [false, false, false, true]);

    // The heading takes no more than its lines: the first day follows closely.
    final count = tester.getRect(find.text('2 items'));
    final day = tester.getRect(find.textContaining('Jul 5'));
    expect(day.top - count.bottom, lessThan(48));
    expect(tester.takeException(), isNull);
  });
}
