import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart' show settleOrFail;
import 'support/library_session.dart';
import 'support/send_copy_fixture.dart' show FakeSharer;
import 'support/vertical_scrollable.dart';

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
    _Picker? picker,
    FakeSharer? sharer,
    Size size = const Size(390, 800),
    bool tabs = false,
    bool saved = false,
    Set<String> unreachable = const {},
    http.Client? tokenClient,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rig = _Rig(tester, {...months})
      ..session = await librarySession(tester, locks, tokenClient: tokenClient)
      ..picker = picker
      ..sharer = sharer
      ..tabs = tabs
      ..unreachable.addAll(unreachable);
    if (saved) rig.directory = Directory('${locks.path}/cache');
    await rig.pump();
    return rig;
  }

  testWidgets('selecting_replaces_the_top_bar_and_the_tab_bar', (tester) async {
    final rig = await open(tester, tabs: true);
    final top = rig.position.pixels;

    await tester.longPress(find.byKey(rig.tile('2026-07', 0)));
    await rig.settle();

    expect(find.byType(NavigationBar), findsNothing);
    expect(find.byType(AppBar), findsOneWidget);
    expect(tester.getTopLeft(find.byType(AppBar)).dy, 0);
    final actions = find.byType(StubeSelectionActions);
    expect(tester.getBottomLeft(actions).dy, 800);
    expect(
      tester.getBottomLeft(find.byType(CustomScrollView).first).dy,
      lessThanOrEqualTo(tester.getTopLeft(actions).dy),
    );

    await tester.tap(find.byTooltip('Cancel'));
    await rig.settle();
    expect(find.byType(NavigationBar), findsOneWidget);
    expect(actions, findsNothing);
    expect(rig.position.pixels, top);
  });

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

    // While selecting there is no tab to tap, and the place stays.
    await tester.tap(find.text('Select').first);
    await rig.settle();
    rig.position.jumpTo(900);
    await rig.settle();
    expect(find.byType(NavigationBar), findsNothing);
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

  testWidgets('selection_zip_only_chosen_items single_original_unchanged', (
    tester,
  ) async {
    final picker = _Picker(locks);
    final rig = await open(
      tester,
      months: {'2026-07': 3, '2026-06': 3},
      picker: picker,
    );
    await tester.tap(find.text('Select').first);
    await rig.settle();
    Future<void> toggle(String month, int i) async {
      await tester.tap(find.byKey(rig.tile(month, i)));
      await rig.settle();
    }

    await toggle('2026-07', 0);
    expect(find.text('Save ZIP'), findsNothing);
    await toggle('2026-07', 1);
    await toggle('2026-06', 2);
    await toggle('2026-07', 1);
    await tester.tap(find.text('Save ZIP'));
    await rig.settle();
    expect(find.textContaining('location'), findsOneWidget);
    expect(rig.plan, isNull);
    await tester.tap(find.text('Cancel'));
    await rig.settle();
    expect(find.text('2 selected'), findsOneWidget);
    expect(rig.plan, isNull);
    await tester.tap(find.text('Save ZIP'));
    await rig.settle();
    await tester.tap(find.text('Prepare ZIP'));
    await settleOrFail(
      tester,
      done: () => find.textContaining('Save cancelled').evaluate().isNotEmpty,
      what: 'picker cancellation',
    );
    expect(rig.plan, {
      'assets': [rig._id('2026-07', 0), rig._id('2026-06', 2)],
    });
    expect(
      picker.file!.uri.pathSegments.last,
      matches(RegExp(r'^Photos \d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d\.zip$')),
    );
    expect(picker.file!.existsSync(), isFalse);
    expect(find.textContaining('ZIP saved'), findsNothing);
    await tester.tap(find.text('Done'));
    await rig.settle();
    expect(find.text('2 selected'), findsOneWidget);
  });

  testWidgets('selects_across_months', (tester) async {
    final rig = await open(
      tester,
      months: {'2026-07': 3, '2026-06': 3, '2026-05': 90, '2026-04': 90},
    );
    await tester.tap(find.text('Select').first);
    await rig.settle();
    await tester.tap(find.byKey(rig.tile('2026-07', 0)));
    await rig.settle();
    await tester.tap(find.byKey(rig.tile('2026-06', 0)));
    await rig.settle();

    expect(find.text('2 selected'), findsOneWidget);
    expect(find.text('Select'), findsNothing);
    await tester.tap(find.text('Add to album'));
    await rig.settle();
    expect(
      tester
          .widget<OwnerAlbumsSection>(find.byType(OwnerAlbumsSection))
          .addAssetIds,
      [rig._id('2026-07', 0), rig._id('2026-06', 0)],
    );
  });

  testWidgets('a_long_press_starts_choosing', (tester) async {
    final semantics = tester.ensureSemantics();
    final rig = await open(tester, months: {'2026-07': 3});
    expect(
      tester
          .getSemantics(find.byKey(rig.tile('2026-07', 1)))
          .getSemanticsData()
          .customSemanticsActionIds,
      contains(
        CustomSemanticsAction.getIdentifier(
          const CustomSemanticsAction(label: 'Select'),
        ),
      ),
    );

    await tester.longPress(find.byKey(rig.tile('2026-07', 1)));
    await rig.settle();

    expect(find.text('1 selected'), findsOneWidget);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    await tester.longPress(find.byKey(rig.tile('2026-07', 0)));
    await rig.settle();
    expect(find.text('2 selected'), findsOneWidget);
    semantics.dispose();
  });

  group('the_menu_of_a_photo', () {
    Finder entry(String label) =>
        find.widgetWithText(PopupMenuItem<VoidCallback>, label);
    Future<void> rightClick(WidgetTester tester, _Rig rig, int i) async {
      await tester.tap(
        find.byKey(rig.tile('2026-07', i)),
        buttons: kSecondaryButton,
      );
      await rig.settle();
    }

    List<String>? adding(WidgetTester tester) => tester
        .widget<OwnerAlbumsSection>(find.byType(OwnerAlbumsSection))
        .addAssetIds;

    testWidgets('opens_and_selects_that_photo', (tester) async {
      final rig = await open(tester);

      await rightClick(tester, rig, 1);
      expect(find.byType(PopupMenuItem<VoidCallback>), findsNWidgets(3));
      await tester.tap(entry('Select'));
      await rig.settle();
      expect(find.text('1 selected'), findsOneWidget);
      await tester.tap(find.byTooltip('Cancel'));
      await rig.settle();

      await rightClick(tester, rig, 1);
      await tester.tap(entry('Open'));
      await rig.settle();
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    });

    testWidgets('adds_that_photo_and_leaves_no_selection_behind', (
      tester,
    ) async {
      final rig = await open(tester);

      await rightClick(tester, rig, 1);
      await tester.tap(entry('Add to album'));
      await rig.settle();
      expect(adding(tester), [rig._id('2026-07', 1)]);
      await tester.tap(find.byTooltip('Back'));
      await rig.settle();

      expect(find.textContaining('selected'), findsNothing);
      expect(find.byKey(rig.tile('2026-07', 1)), findsOneWidget);
    });

    testWidgets('acts_on_the_whole_selection_from_inside_it', (tester) async {
      final rig = await open(tester);
      await tester.longPress(find.byKey(rig.tile('2026-07', 0)));
      await rig.settle();
      await tester.tap(find.byKey(rig.tile('2026-07', 1)));
      await rig.settle();

      await rightClick(tester, rig, 0);
      expect(entry('Open'), findsNothing);
      await tester.tap(entry('Add to album'));
      await rig.settle();

      expect(adding(tester), [rig._id('2026-07', 0), rig._id('2026-07', 1)]);
    });

    testWidgets('acts_on_another_photo_and_keeps_the_selection', (
      tester,
    ) async {
      final rig = await open(tester);
      await tester.longPress(find.byKey(rig.tile('2026-07', 0)));
      await rig.settle();
      await tester.tap(find.byKey(rig.tile('2026-07', 1)));
      await rig.settle();

      await rightClick(tester, rig, 2);
      await tester.tap(entry('Add to album'));
      await rig.settle();
      expect(adding(tester), [rig._id('2026-07', 2)]);
      await tester.tap(find.byTooltip('Back'));
      await rig.settle();

      expect(find.text('2 selected'), findsOneWidget);
    });
  });

  testWidgets('selects_videos_too', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3});
    rig.videos.add(rig._id('2026-07', 1));
    rig.refreshRequest++;
    await rig.pump();
    await tester.tap(find.text('Select').first);
    await rig.settle();
    await tester.tap(find.byKey(rig.tile('2026-07', 0)));
    await rig.settle();
    expect(find.bySemanticsLabel(RegExp('^Select video, ')), findsOneWidget);
    await tester.tap(find.byKey(rig.tile('2026-07', 1)));
    await rig.settle();

    expect(find.text('2 selected'), findsOneWidget);
    await tester.tap(find.text('Add to album'));
    await rig.settle();
    final picker = tester.widget<OwnerAlbumsSection>(
      find.byType(OwnerAlbumsSection),
    );
    expect(picker.addAssetIds, [rig._id('2026-07', 0), rig._id('2026-07', 1)]);
    expect(picker.addsVideo, isTrue);
  });

  for (final from in ['selection', 'photo']) {
    testWidgets('back_leaves_only_the_new_album_editor_from_a_$from', (
      tester,
    ) async {
      final rig = await open(tester, months: {'2026-07': 3});
      if (from == 'selection') {
        await tester.tap(find.text('Select').first);
        await rig.settle();
        await tester.tap(find.byKey(rig.tile('2026-07', 0)));
        await rig.settle();
        await tester.tap(find.text('Add to album'));
      } else {
        await tester.tap(find.byKey(rig.tile('2026-07', 0)));
        await rig.settle();
        await tester.tap(find.byTooltip('Add to album'));
      }
      await rig.settle();
      final picker = find.byType(OwnerAlbumsSection);
      Future<void> back() async {
        await tester.binding.handlePopRoute();
        await rig.settle();
      }

      for (final leave in ['system', 'button']) {
        await tester.tap(find.text('New album'));
        await rig.settle();
        await tester.enterText(find.byType(TextField).first, 'Hillside');
        if (leave == 'system') {
          await back();
        } else {
          await tester.tap(find.byTooltip('Back').first);
          await rig.settle();
        }
        expect(picker, findsOneWidget, reason: leave);
        expect(find.text('No albums yet'), findsOneWidget, reason: leave);
      }

      await back();
      expect(picker, findsNothing);
    });
  }

  testWidgets('selected_months_stay_loaded', (tester) async {
    final rig = await open(
      tester,
      months: {for (var m = 7; m > 0; m--) '2026-0$m': 30},
    );
    Future<void> jump(double to) async {
      rig.position.jumpTo(to);
      await rig.settle();
    }

    Future<void> toEnd() => jump(rig.position.maxScrollExtent);

    await tester.tap(find.text('Select').first);
    await rig.settle();
    await tester.tap(find.byKey(rig.tile('2026-07', 0)));
    await rig.settle();
    await toEnd();
    await tester.tap(find.byKey(rig.tile('2026-01', 29)));
    await rig.settle();
    await jump(0);
    await toEnd();

    expect(rig.reads('2026-07'), 1);
    expect(rig.reads('2026-01'), 1);
    expect(rig.reads('2026-06'), 2, reason: 'none of its photos is selected');
    expect(find.text('2 selected'), findsOneWidget);

    // Without a selected photo the month is dropped like any other.
    await tester.tap(find.byKey(rig.tile('2026-01', 29)));
    await rig.settle();
    await jump(0);
    await toEnd();
    expect(rig.reads('2026-01'), 2);
    expect(rig.reads('2026-07'), 1);
    expect(find.text('1 selected'), findsOneWidget);
  });

  testWidgets('says_when_500_are_selected', (tester) async {
    final rig = await open(tester, months: {'2026-07': 260, '2026-06': 260});
    await tester.tap(find.text('Select').first);
    await rig.settle();
    final grid = tester.widget<PhotosLibraryTimelineGrid>(
      find.byType(PhotosLibraryTimelineGrid),
    );
    final items = [for (final month in grid.months) ...month.items!];
    for (final item in items.take(500)) {
      grid.onOpen!(item);
    }
    await rig.settle();
    const limit = 'You can select up to 500 photos at once.';
    expect(find.text('500 selected (limit)'), findsOneWidget);
    expect(find.text(limit), findsNothing);
    tester.takeAnnouncements();

    for (var attempt = 0; attempt < 2; attempt++) {
      grid.onOpen!(items[500]);
      await rig.settle();
      expect(tester.takeAnnouncements().map((a) => a.message), [limit]);
    }
    expect(find.text(limit), findsOneWidget);
    expect(find.text('500 selected (limit)'), findsOneWidget);

    grid.onOpen!(items[0]);
    await rig.settle();
    expect(find.text('499 selected'), findsOneWidget);
    expect(find.text(limit), findsNothing);
  });

  testWidgets('a_removal_prunes_the_selection', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await tester.tap(find.text('Select').first);
    await rig.settle();
    for (final month in ['2026-07', '2026-06']) {
      await tester.tap(find.byKey(rig.tile(month, 0)));
      await rig.settle();
    }

    expect(find.text('2 selected'), findsOneWidget);

    final loader = rig.loader;
    final june = loader.captureAcceptedMonth('2026-06')!;
    loader.removeAcceptedItem(june, loader.acceptedMonths[june]!.first);
    await rig.settle();
    expect(find.text('1 selected'), findsOneWidget);
  });

  /// Starts selecting and picks the first photo of each of [keys].
  Future<void> select(WidgetTester tester, _Rig rig, List<String> keys) async {
    await tester.tap(find.text('Select').first);
    await rig.settle();
    for (final key in keys) {
      await tester.scrollUntilVisible(
        find.byKey(rig.tile(key, 0)),
        300,
        scrollable: find
            .descendant(
              of: find.byType(CustomScrollView),
              matching: verticalScrollable,
            )
            .first,
      );
      await rig.settle();
      await tester.tap(find.byKey(rig.tile(key, 0)));
      await rig.settle();
    }
    rig.position.jumpTo(0);
    await rig.settle();
  }

  bool canAdd(WidgetTester tester) =>
      tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Add to album'))
          .onPressed !=
      null;

  Future<List<String>> added(WidgetTester tester, _Rig rig) async {
    await tester.tap(find.text('Add to album'));
    await rig.settle();
    return tester
        .widget<OwnerAlbumsSection>(find.byType(OwnerAlbumsSection))
        .addAssetIds!;
  }

  Future<void> refresh(_Rig rig) async {
    rig.refreshRequest++;
    await rig.pump();
  }

  /// The Retry beside Add to album, not the one in a month's place.
  Finder barRetry() => find.descendant(
    of: find
        .ancestor(
          of: find.byType(StubeSelectionActions),
          matching: find.byType(Column),
        )
        .first,
    matching: find.widgetWithText(TextButton, 'Retry'),
  );

  testWidgets('app_resume_keeps_the_selection', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await select(tester, rig, ['2026-07', '2026-06']);

    final held = rig.indexHeld = Completer<void>();
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await rig.settle();
    expect(find.text('2 selected'), findsOneWidget);
    expect(canAdd(tester), isFalse);

    held.complete();
    await rig.settle();
    expect(rig.indexReads, 2);
    expect(find.text('2 selected'), findsOneWidget);
    expect(await added(tester, rig), [
      rig._id('2026-07', 0),
      rig._id('2026-06', 0),
    ]);
  });

  testWidgets('a_replaced_month_keeps_the_photos_still_in_it', (tester) async {
    final rig = await open(
      tester,
      months: {for (var m = 7; m > 0; m--) '2026-0$m': 30},
    );
    // January is far from the view, so nothing but the selection asks for it.
    await select(tester, rig, ['2026-07', '2026-06', '2026-01']);

    rig.months['2026-07'] = 32;
    rig.gone.add(rig._id('2026-06', 0));
    await refresh(rig);

    expect(find.text('2 selected'), findsOneWidget);
    expect(rig.reads('2026-01'), 2);
    expect(await added(tester, rig), [
      rig._id('2026-07', 0),
      rig._id('2026-01', 0),
    ]);
  });

  testWidgets('a_month_no_longer_listed_takes_its_photos', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await select(tester, rig, ['2026-07', '2026-06']);

    rig.months.remove('2026-06');
    await refresh(rig);

    expect(find.text('1 selected'), findsOneWidget);
    expect(await added(tester, rig), [rig._id('2026-07', 0)]);
  });

  testWidgets('an_unreadable_selected_month_holds_add_to_album_until_retry', (
    tester,
  ) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await select(tester, rig, ['2026-07', '2026-06']);

    rig.unreachable.add('2026-06');
    await refresh(rig);

    expect(find.text('2 selected'), findsOneWidget);
    expect(canAdd(tester), isFalse);
    expect(
      find.text('Couldn\u2019t load June 2026. Its photos need the server.'),
      findsOneWidget,
    );

    rig.unreachable.clear();
    await tester.tap(barRetry());
    await rig.settle();

    expect(find.textContaining('load June'), findsNothing);
    expect(await added(tester, rig), hasLength(2));
  });

  testWidgets('retry_waits_as_the_server_asked', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await select(tester, rig, ['2026-07', '2026-06']);

    rig.problems['2026-06'] = 429;
    await refresh(rig);
    final sent = rig.requests.length;

    expect(tester.widget<TextButton>(barRetry()).onPressed, isNull);
    await refresh(rig);
    expect(rig.requests.length, sent);
    expect(find.text('2 selected'), findsOneWidget);

    rig.problems.clear();
    rig.clock = rig.clock.add(const Duration(seconds: 61));
    await tester.pump(const Duration(seconds: 61));
    await rig.settle();

    expect(canAdd(tester), isTrue);
    expect(find.text('2 selected'), findsOneWidget);
  });

  testWidgets('chosen_library_photos_are_shared', (tester) async {
    final sharer = FakeSharer()..root = locks;
    final rig = await open(
      tester,
      months: {'2026-07': 3, '2026-06': 3},
      sharer: sharer,
    );
    await select(tester, rig, ['2026-07', '2026-06']);

    await tester.tap(find.text('Share'));
    await rig.settle();
    await tester.tap(find.text('Choose where to send'));
    for (var i = 0; i < 100 && sharer.sheets.isEmpty; i++) {
      await rig.settle();
    }
    await rig.settle();

    expect(sharer.sheets.single, hasLength(2));
    expect(find.textContaining('selected'), findsNothing);
  });

  testWidgets('selection_zip_refresh_revokes_pending_save', (tester) async {
    final picker = _Picker(locks);
    final rig = await open(
      tester,
      months: {'2026-07': 3, '2026-06': 3},
      size: const Size(820, 1180),
      picker: picker,
    );
    final held = rig.archiveHeld = Completer<void>();
    await select(tester, rig, ['2026-07', '2026-06']);
    await tester.tap(find.text('Save ZIP'));
    await rig.settle();
    await tester.tap(find.text('Prepare ZIP'));
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Downloading 2 items').evaluate().isNotEmpty,
      what: 'selection download',
    );
    rig.gone.add(rig._id('2026-06', 0));
    await refresh(rig);
    held.complete();
    await rig.settle();
    expect(picker.file, isNull);
    expect(find.text('1 selected'), findsOneWidget);
    expect(find.text('Save ZIP'), findsNothing);
  });

  testWidgets('a_refresh_closes_the_album_picker', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await select(tester, rig, ['2026-07', '2026-06']);
    await added(tester, rig);

    rig.gone.add(rig._id('2026-06', 0));
    final held = rig.indexHeld = Completer<void>();
    await refresh(rig);
    expect(find.byType(OwnerAlbumsSection), findsNothing);

    held.complete();
    await rig.settle();
    expect(find.text('1 selected'), findsOneWidget);
    expect(await added(tester, rig), [rig._id('2026-07', 0)]);
  });

  testWidgets('overlapping_refreshes_and_late_replies_keep_the_selection', (
    tester,
  ) async {
    final rig = await open(tester, months: {'2026-07': 3, '2026-06': 3});
    await select(tester, rig, ['2026-07', '2026-06']);

    // The first refresh's June answers after the second's index.
    final late_ = rig.monthHeld['2026-06'] = Completer<void>();
    await refresh(rig);
    expect(canAdd(tester), isFalse);
    rig.monthHeld.clear();
    final held = rig.indexHeld = Completer<void>();
    await refresh(rig);
    await refresh(rig);
    late_.complete();
    await rig.settle();
    expect(canAdd(tester), isFalse);
    held.complete();
    await rig.settle();

    expect(find.text('2 selected'), findsOneWidget);
    expect(canAdd(tester), isTrue);
  });

  testWidgets('a_failed_refresh_keeps_the_selection_for_retry', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3});
    await select(tester, rig, ['2026-07']);

    rig.problems[''] = 503;
    await refresh(rig);
    expect(find.text('Add to album'), findsNothing);

    rig.problems.clear();
    rig.clock = rig.clock.add(const Duration(seconds: 61));
    await tester.pump(const Duration(seconds: 61));
    await tester.tap(find.text('Retry'));
    await rig.settle();

    expect(find.text('1 selected'), findsOneWidget);
    expect(canAdd(tester), isTrue);
  });

  for (final status in [401, 403]) {
    testWidgets('access_lost_ends_the_selection_on_$status', (tester) async {
      final rig = await open(
        tester,
        months: {'2026-07': 3, '2026-06': 3},
        // The sign-in is over: a refresh of the token is refused too.
        tokenClient: MockClient(
          (_) async => http.Response('{"error":"invalid_grant"}', 400),
        ),
      );
      await select(tester, rig, ['2026-07', '2026-06']);
      await added(tester, rig);

      rig.problems['2026-06'] = status;
      await refresh(rig);
      // A 401 asks for a new token first, which takes real file work, and
      // longer on a busy machine.
      for (var i = 0; i < 20; i++) {
        if (find.textContaining('selected').evaluate().isEmpty) break;
        await rig.settle();
      }

      expect(find.textContaining('selected'), findsNothing);
      expect(find.byType(OwnerAlbumsSection), findsNothing);
    });
  }

  testWidgets('a_lost_session_ends_the_selection', (tester) async {
    final rig = await open(tester, months: {'2026-07': 3});
    await select(tester, rig, ['2026-07']);
    rig.active = false;
    await refresh(rig);
    expect(find.textContaining('selected'), findsNothing);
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
    expect(tester.getTopLeft(tile), offsetMoreOrLessEquals(top));
  });
}

class _Previews extends Fake implements OwnerAlbumContentsClient {
  _Previews(this.httpClient);

  @override
  final http.Client httpClient;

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

  /// The ids the server says are videos.
  final videos = <String>{};

  /// The status a month, or the index under '', is refused with.
  final problems = <String, int>{};

  /// Photos the server no longer has.
  final gone = <String>{};

  /// Hold back the index and month answers until they complete.
  Completer<void>? indexHeld;
  final monthHeld = <String, Completer<void>>{};
  var active = true;
  var clock = DateTime(2026, 8);
  final requests = <String>[];
  var tabs = false;
  var refreshRequest = 0;

  /// Where the Photos app's saved copy goes; null as in Hub.
  Directory? directory;

  /// Holds back every thumbnail until it completes.
  Completer<void>? held;
  late AccountSession session;
  SavedPhotosLibrary? _saved;
  late PhotosLibraryMonthLoader loader;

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
              matching: verticalScrollable,
            )
            .first,
      )
      .position;

  String _id(String month, int i) =>
      'stube:photos:asset:00000000-0000-7000-8000-'
      '${month.replaceAll('-', '')}${i.toString().padLeft(6, '0')}';

  Key tile(String month, int i) =>
      ValueKey('photos-library-item-${_id(month, i)}');

  _Picker? picker;
  FakeSharer? sharer;
  Object? plan;
  Completer<void>? archiveHeld;
  late final _client = MockClient.streaming((request, body) async {
    const pathPrefix = '/api/photos/v1/downloads';
    final address = '$pathPrefix/${'a' * 43}';
    if (request.url.path == pathPrefix) {
      plan = jsonDecode(await body.bytesToString());
      return http.StreamedResponse(
        Stream.value(
          utf8.encode(
            jsonEncode({
              'download': address,
              'items': 2,
              'bytes': 32,
              'name': 'Photos.zip',
            }),
          ),
        ),
        201,
      );
    }
    if (request.url.path == address) {
      await archiveHeld?.future;
      return _bytes([
        80,
        75,
        3,
        4,
        80,
        75,
        5,
        6,
        ...List.filled(18, 0),
      ], 'application/zip');
    }
    final path = request.url.path;
    requests.add(path);
    if (path.endsWith('/original')) {
      return _bytes(base64Decode(_pixel), 'image/png');
    }
    if (path.contains('/thumbnail/')) {
      await held?.future;
      return _bytes(base64Decode(_pixel), 'image/png');
    }
    if (path == _index) {
      await indexHeld?.future;
      if (problems[''] case final status?) return _problem(status);
      return _json({
        'buckets': [
          for (final MapEntry(:key, :value) in months.entries)
            {'count': value, 'etag': '$key-$value', 'key': key},
        ],
      });
    }
    if (path.endsWith('/albums')) {
      return _json({'items': <Object>[], 'next_cursor': null});
    }
    final month = path.split('/').last;
    await monthHeld[month]?.future;
    if (problems[month] case final status?) return _problem(status);
    if (unreachable.contains(month)) {
      throw http.ClientException('Network is unreachable');
    }
    return _json({
      'items': [
        for (var i = 0; i < months[month]!; i++)
          if (!gone.contains(_id(month, i)))
            {
              'archived': false,
              'favourite': false,
              'has_motion': false,
              'id': _id(month, i),
              'kind': videos.contains(_id(month, i)) ? 'video' : 'photo',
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
      sendCopy: picker == null && sharer == null
          ? null
          : PhotosSendCopyService(
              sharer: sharer ?? FakeSharer(),
              archiveDialog: picker,
              tempRoot: switch (sharer?.root) {
                final root? => () async => root,
                null => null,
              },
              sweepsShareCache: false,
            ),
      session: session,
      offline: saved?.offline,
      refreshRequest: refreshRequest,
      isSessionActive: (_) => active,
      now: () => clock,
      createPreviewClient: ({required session, required isCurrent}) =>
          _Previews(_client),
      createLoader: (_) => loader = PhotosLibraryMonthLoader(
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

http.StreamedResponse _problem(int status) {
  final type = switch (status) {
    401 => 'unauthenticated',
    403 => 'forbidden',
    429 => 'rate-limited',
    _ => 'unavailable',
  };
  return http.StreamedResponse(
    Stream.value(
      utf8.encode(
        jsonEncode({
          'type': 'urn:stube:problem:$type',
          'title': type,
          'status': status,
        }),
      ),
    ),
    status,
    headers: {
      'content-type': 'application/problem+json',
      if (status == 429) 'retry-after': '60',
    },
  );
}

http.StreamedResponse _json(Object body) =>
    _bytes(utf8.encode(jsonEncode(body)), 'application/json');

class _Picker implements SaveDialog {
  _Picker(this.root);
  final Directory root;
  File? file;
  @override
  Future<Directory> createScratchDirectory() => root.createTemp();
  @override
  Future<bool> save({required String sourcePath}) async {
    file = File(sourcePath);
    return false;
  }
}
