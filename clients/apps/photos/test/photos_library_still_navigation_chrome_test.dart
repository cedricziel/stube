import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/library_session.dart';
import 'support/vertical_scrollable.dart';

const _april = '2026-04';

String _id(int n) =>
    'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
    '${n.toString().padLeft(12, '0')}';

Map<String, Object?> _item(int n) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(n),
  'kind': 'photo',
  'taken_local': '2026-04-05T12:00:00',
  'thumb_v': 'revision-$n',
};

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Answers every preview request with a never-ending one, or with [body], and records it.
class _Client extends Fake implements OwnerAlbumContentsClient {
  _Client([this.body]);

  final List<int>? body;
  final requests = <String>[];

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
  }) {
    requests.add(assetId);
    final shown = body;
    return shown == null
        ? Completer<Stream<List<int>>>().future
        : Future.value(Stream.value(shown));
  }
}

class _Observer extends NavigatorObserver {
  var pops = 0;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => pops++;
}

/// A Library of [count] stills with the viewer open on the one numbered [at].
class _Rig {
  _Rig(this.tester, {bool shows = false})
    : client = _Client(shows ? _png : null);

  final WidgetTester tester;
  final _Client client;
  final driver = PhotosLibraryStillPreviewDriver();
  final observer = _Observer();
  late final PhotosLibraryMonthLoader loader;

  Finder get back => find.byTooltip('Back to Library');
  Finder get previous =>
      find.byKey(const ValueKey('photos-library-still-previous'));
  Finder get next => find.byKey(const ValueKey('photos-library-still-next'));
  Finder get reset => find.byKey(const ValueKey('photos-library-still-reset'));
  Finder get image => find.byKey(const ValueKey('photos-library-still-image'));
  Finder get label =>
      find.byKey(const ValueKey('photos-library-still-position-focus'));

  static Future<_Rig> open(
    WidgetTester tester, {
    int count = 3,
    int at = 1,
    Size size = const Size(390, 844),
    FakeViewPadding padding = FakeViewPadding.zero,
    bool shows = false,
  }) async {
    platform(TargetPlatform.android);
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = size
      ..padding = padding
      ..viewPadding = padding;
    addTearDown(tester.view.reset);
    final rig = _Rig(tester, shows: shows);
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-chrome-test'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    final session = await librarySession(tester, locks, account: 'chrome');
    await tester.pumpWidget(rig._app(session, count));
    final tile = find.byKey(ValueKey('photos-library-item-${_id(at)}'));
    await settle(tester, done: () => tile.evaluate().isNotEmpty);
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await settle(tester, done: () => rig.client.requests.length == 1);
    return rig;
  }

  Widget _app(AccountSession session, int count) => MaterialApp(
    theme: StubeTheme.light(),
    navigatorObservers: [observer],
    home: Scaffold(
      body: PhotosLibraryScreen(
        session: session,
        stillPreviewDriver: driver,
        isSessionActive: (_) => true,
        createLoader: (_) => loader = PhotosLibraryMonthLoader(
          readBuckets: () async => PhotosTimelineBucketList.fromJson({
            'buckets': [
              {'count': count, 'etag': 'e', 'key': _april},
            ],
          }),
          readMonth: (_) async => PhotosTimelineBucketContents.fromJson({
            'items': [for (var n = 0; n < count; n++) _item(n)],
          }),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        createThumbnailLoader: (session, _) => PhotosLibraryThumbnailLoader(
          accountKey: session.record.accountId,
          fetch: ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) async => Stream<List<int>>.value(_png),
        ),
        createPreviewClient: ({required session, required isCurrent}) => client,
      ),
    ),
  );

  StubeTokens get tokens =>
      Theme.of(tester.element(find.byType(PhotosLibraryStillPreview)))
          .extension<StubeTokens>()!;

  /// Whether the primary focus sits on [finder]'s widget or inside it.
  bool focused(Finder finder) {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null) return false;
    final target = finder.evaluate().single;
    var found = identical(context, target);
    context.visitAncestorElements((element) {
      found = found || identical(element, target);
      return !found;
    });
    return found;
  }

  void focus(Finder finder) {
    final widget = tester.widget(finder);
    final inner = find
        .descendant(
          of: finder,
          matching: find.byWidgetPredicate(
            (w) => w is Icon || w is StubeIcon || w is Text,
          ),
        )
        .first;
    (widget is Focus ? widget.focusNode! : Focus.of(tester.element(inner)))
        .requestFocus();
  }

  /// Waits until the shown image is decoded, so its surface has a size.
  Future<void> decoded() async {
    await tester.pump();
    await tester.runAsync(
      () => precacheImage(
        tester.widget<Image>(find.byType(Image)).image,
        tester.element(find.byType(Image)),
      ),
    );
    await tester.pump();
    expect(tester.getSize(find.byType(Image)).isEmpty, isFalse);
  }

  /// Double-taps the shown image to 2x, which offers Reset.
  Future<void> zoomIn() async {
    await decoded();
    final at = tester.getCenter(find.byType(Image));
    await tester.tapAt(at);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(at);
    await tester.pump(const Duration(milliseconds: 400));
    expect(reset, findsOneWidget);
  }

  /// Presses [key] and waits for the move it caused, if it caused one.
  Future<void> press(LogicalKeyboardKey key, {bool moves = true}) async {
    final before = client.requests.length;
    await tester.sendKeyEvent(key);
    await tester.pump();
    if (moves) {
      await settle(tester, done: () => client.requests.length == before + 1);
    }
  }

  bool move(PhotosLibraryStillDirection direction) =>
      driver.debugMoveStillPreview(direction);

  Future<void> swipe(Offset offset) async {
    final before = client.requests.length;
    await tester.fling(find.byType(PhotosLibraryStillPreview), offset, 1200);
    await tester.pump();
    await settle(tester, done: () => client.requests.length == before + 1);
  }

  Future<void> remove(int n) async {
    final accepted = loader.captureAcceptedMonth(_april)!;
    expect(
      loader.removeAcceptedItem(
        accepted,
        PhotosTimelineBucketItem.fromJson(_item(n)),
      ),
      isTrue,
    );
    await tester.pump();
  }

  /// Every semantics node of the screen, in tree order.
  List<SemanticsNode> semanticNodes() {
    final nodes = <SemanticsNode>[];
    void visit(SemanticsNode node) {
      nodes.add(node);
      node.visitChildren((child) {
        visit(child);
        return true;
      });
    }

    visit(
      tester
          .binding
          .renderViews
          .first
          .owner!
          .semanticsOwner!
          .rootSemanticsNode!,
    );
    return nodes;
  }

  Future<void> semanticTap(Finder control) async {
    final id = tester.getSemantics(control).id;
    tester.binding.renderViews.first.owner!.semanticsOwner!.performAction(
      id,
      SemanticsAction.tap,
    );
    await tester.pump();
  }

  bool offers(String tooltip) =>
      semanticNodes().any((node) => node.tooltip == tooltip);

  /// Walks the tab order from the start and names each stop it reaches.
  Future<List<String>> tabbing(LogicalKeyboardKey key, int stops) async {
    final names = {
      'back': back,
      'info': find.byTooltip('Photo info'),
      'album': find.byTooltip('Add to album'),
      'image': image,
      'previous': previous,
      'next': next,
      'reset': reset,
      'label': label,
    };
    final reached = <String>[];
    for (var i = 0; i < stops; i++) {
      await tester.sendKeyEvent(key);
      await tester.pump();
      reached.add(
        names.entries
            .firstWhere(
              (e) => e.value.evaluate().isNotEmpty && focused(e.value),
              orElse: () => MapEntry('none', _none),
            )
            .key,
      );
    }
    return reached;
  }
}

final _none = find.byKey(const ValueKey('none'));

const _shift = LogicalKeyboardKey.shiftLeft;

void main() {
  testWidgets('the_date_is_no_smaller_than_the_position_at_large_text', (
    tester,
  ) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final rig = await _Rig.open(
      tester,
      size: const Size(320, 640),
      shows: true,
    );

    // The test font's square letters would not fit any date.
    await tester.runAsync(loadBundledFont);
    await tester.pumpAndSettle();

    final date = tester.getRect(find.text('Apr 5, 2026'));
    final position = tester.getRect(
      find.byKey(const ValueKey('photos-library-still-position')),
    );
    expect(date.height, greaterThanOrEqualTo(position.height));
    expect(date.top, greaterThanOrEqualTo(tester.getRect(rig.back).bottom));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the_date_keeps_clear_of_a_side_cutout', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await _Rig.open(
      tester,
      size: const Size(600, 390),
      padding: const FakeViewPadding(left: 44),
      shows: true,
    );
    await tester.runAsync(loadBundledFont);
    await tester.pumpAndSettle();

    expect(
      tester.getRect(find.text('Apr 5, 2026')).left,
      greaterThanOrEqualTo(44),
    );
  });

  testWidgets('photos_library_still_is_titled_with_when_it_was_taken', (
    tester,
  ) async {
    final rig = await _Rig.open(tester);
    final date = find.text('Apr 5, 2026');
    expect(date, findsOneWidget);
    expect(find.text('12:00 PM'), findsOneWidget);
    expect(tester.getSemantics(date).label, contains('Sunday, April 5, 2026'));
    expect(rig.back, findsOneWidget);
    expect(find.byIcon(Icons.arrow_back), findsOneWidget);
    expect(
      tester.getTopLeft(rig.back).dx,
      lessThan(tester.getTopLeft(date).dx),
      reason: 'Back leads the title',
    );
  });

  for (final (name, size, padding) in [
    (
      'photos_library_still_controls_fit_safe_area_at_390dp',
      const Size(390, 844),
      const FakeViewPadding(left: 20, top: 47, right: 20, bottom: 34),
    ),
    (
      'photos_library_still_controls_fit_safe_area_at_320dp_short_height',
      const Size(320, 240),
      const FakeViewPadding(left: 20, top: 24, right: 20, bottom: 16),
    ),
  ]) {
    testWidgets(name, (tester) async {
      final rig = await _Rig.open(
        tester,
        size: size,
        padding: padding,
        shows: true,
      );
      final safe = Rect.fromLTRB(
        padding.left,
        padding.top,
        size.width - padding.right,
        size.height - padding.bottom,
      );
      final tokens = rig.tokens;
      expect(tokens.touchTarget, greaterThan(tokens.targetMin));
      Future<void> fit(List<Finder> controls) async {
        final rects = <Rect>[];
        for (final control in controls) {
          final rect = tester.getRect(control);
          expect(safe.contains(rect.topLeft), isTrue, reason: '$rect in $safe');
          expect(safe.contains(rect.bottomRight), isTrue, reason: '$rect');
          expect(rect.width, greaterThanOrEqualTo(tokens.touchTarget));
          expect(rect.height, greaterThanOrEqualTo(tokens.touchTarget));
          final glyph = tester.getSize(
            find.descendant(
              of: control,
              matching: find.byWidgetPredicate(
                (w) => w is Icon || w is StubeIcon,
              ),
            ),
          );
          expect(glyph.shortestSide, greaterThanOrEqualTo(tokens.targetMin));
          rects.add(rect);
        }
        rects.add(
          tester.getRect(
            find.byKey(const ValueKey('photos-library-still-position')),
          ),
        );
        for (var i = 0; i < rects.length; i++) {
          for (var j = i + 1; j < rects.length; j++) {
            expect(rects[i].overlaps(rects[j]), isFalse, reason: '$i and $j');
          }
        }
      }

      final info = find.byTooltip('Photo info');
      await fit([rig.back, info, rig.previous, rig.next]);
      await rig.zoomIn();
      await fit([rig.back, info, rig.previous, rig.next, rig.reset]);
    });
  }

  for (final (name, size, padding) in [
    (
      'photos_library_still_lone_still_reset_fits_safe_area_at_390dp',
      const Size(390, 844),
      const FakeViewPadding(left: 20, top: 47, right: 20, bottom: 34),
    ),
    (
      'photos_library_still_lone_still_reset_fits_safe_area_at_320dp_short_height',
      const Size(320, 240),
      const FakeViewPadding(left: 20, top: 24, right: 20, bottom: 16),
    ),
  ]) {
    testWidgets(name, (tester) async {
      final rig = await _Rig.open(
        tester,
        count: 1,
        at: 0,
        size: size,
        padding: padding,
        shows: true,
      );
      final safe = Rect.fromLTRB(
        padding.left,
        padding.top,
        size.width - padding.right,
        size.height - padding.bottom,
      );
      final tokens = rig.tokens;
      expect(rig.reset, findsNothing, reason: 'nothing to reset at 1x');
      expect(rig.previous, findsNothing);
      expect(rig.next, findsNothing);
      await rig.zoomIn();
      final rect = tester.getRect(rig.reset);
      expect(safe.contains(rect.topLeft), isTrue, reason: '$rect in $safe');
      expect(safe.contains(rect.bottomRight), isTrue, reason: '$rect');
      expect(rect.width, greaterThanOrEqualTo(tokens.touchTarget));
      expect(rect.height, greaterThanOrEqualTo(tokens.touchTarget));
      final glyph = tester.getSize(
        find.descendant(
          of: rig.reset,
          matching: find.byWidgetPredicate((w) => w is Icon || w is StubeIcon),
        ),
      );
      expect(glyph.shortestSide, greaterThanOrEqualTo(tokens.targetMin));
      expect(
        tester.getRect(rig.back).overlaps(rect),
        isFalse,
        reason: 'Back and Reset never share a spot',
      );
    });
  }

  testWidgets('photos_library_still_lone_still_tab_order_is_back_image_reset', (
    tester,
  ) async {
    final rig = await _Rig.open(tester, count: 1, at: 0, shows: true);
    await rig.zoomIn();
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pump();
    expect(await rig.tabbing(LogicalKeyboardKey.tab, 6), [
      'back',
      'info',
      'album',
      'image',
      'reset',
      'back',
    ], reason: 'Reset is the only control after the image');
  });

  testWidgets('photos_library_still_buttons_have_accessible_names', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final rig = await _Rig.open(tester);
    for (final (control, name) in [
      (rig.back, 'Back to Library'),
      (rig.previous, 'Previous photo'),
      (rig.next, 'Next photo'),
    ]) {
      final node = tester.getSemantics(control);
      expect(
        node,
        matchesSemantics(
          isButton: true,
          hasTapAction: true,
          hasFocusAction: true,
          isFocusable: true,
          hasEnabledState: true,
          isEnabled: true,
          tooltip: name,
        ),
        reason: name,
      );
    }
    semantics.dispose();
  });

  testWidgets('photos_library_still_tab_order_is_back_image_previous_next', (
    tester,
  ) async {
    final rig = await _Rig.open(tester, shows: true);
    expect(await rig.tabbing(LogicalKeyboardKey.tab, 7), [
      'back',
      'info',
      'album',
      'image',
      'previous',
      'next',
      'back',
    ], reason: 'the label is never a stop, and the order wraps');
    await tester.sendKeyDownEvent(_shift);
    expect(await rig.tabbing(LogicalKeyboardKey.tab, 3), [
      'next',
      'previous',
      'image',
    ]);
    await tester.sendKeyUpEvent(_shift);
    rig.focus(rig.label);
    await tester.pump();
    expect(rig.focused(rig.label), isTrue, reason: 'focusable by code');
    await rig.zoomIn();
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pump();
    expect(await rig.tabbing(LogicalKeyboardKey.tab, 8), [
      'back',
      'info',
      'album',
      'image',
      'previous',
      'next',
      'reset',
      'back',
    ], reason: 'Reset follows Next while zoomed');
  });

  testWidgets('photos_library_still_focus_ring_never_shifts_layout', (
    tester,
  ) async {
    final rig = await _Rig.open(tester);
    final stops = [rig.back, rig.image, rig.previous, rig.next];
    BoxDecoration ring(Finder stop) {
      final box = tester.widget<DecoratedBox>(
        tester.widget(stop) is Focus
            ? find
                  .descendant(of: stop, matching: find.byType(DecoratedBox))
                  .first
            : find
                  .ancestor(of: stop, matching: find.byType(DecoratedBox))
                  .first,
      );
      expect(box.position, DecorationPosition.foreground);
      return box.decoration as BoxDecoration;
    }

    List<Rect> rects() => [for (final stop in stops) tester.getRect(stop)];
    final resting = rects();
    for (final stop in stops) {
      expect(ring(stop).border, isNull, reason: 'unfocused paints no ring');
    }
    for (final stop in stops) {
      rig.focus(stop);
      await tester.pump();
      expect(rects(), resting, reason: 'focus moves no control');
      final border = ring(stop).border! as Border;
      expect(border.top.color, Color(rig.tokens.colors.focus));
      expect(border.top.width, rig.tokens.space1 / 2);
      for (final other in stops.where((o) => o != stop)) {
        expect(ring(other).border, isNull, reason: 'one ring at a time');
      }
    }
  });

  testWidgets('photos_library_still_enter_and_space_activate_focused_control', (
    tester,
  ) async {
    final rig = await _Rig.open(tester);
    expect(rig.client.requests, [_id(1)]);
    rig.focus(rig.next);
    await tester.pump();
    await rig.press(LogicalKeyboardKey.enter);
    expect(rig.client.requests.last, _id(2), reason: 'Enter on Next');
    rig.focus(rig.previous);
    await tester.pump();
    await rig.press(LogicalKeyboardKey.space);
    expect(rig.client.requests.last, _id(1), reason: 'Space on Previous');
    rig.focus(rig.back);
    await tester.pump();
    await rig.press(LogicalKeyboardKey.enter, moves: false);
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
  });

  testWidgets(
    'photos_library_still_edge_moves_focus_only_when_vanishing_control_was_focused',
    (tester) async {
      var rig = await _Rig.open(tester, at: 0);
      expect(rig.previous, findsNothing);
      rig.focus(rig.next);
      await tester.pump();
      await rig.press(LogicalKeyboardKey.enter);
      expect(rig.focused(rig.next), isTrue, reason: 'Next survives at p1');
      await rig.press(LogicalKeyboardKey.enter);
      expect(rig.next, findsNothing, reason: 'p2 is the last');
      expect(rig.focused(rig.previous), isTrue, reason: 'the survivor');
      await rig.press(LogicalKeyboardKey.enter);
      expect(rig.focused(rig.previous), isTrue, reason: 'both exist at p1');
      rig.focus(rig.image);
      await tester.pump();
      expect(rig.move(PhotosLibraryStillDirection.next), isTrue);
      await tester.pump();
      expect(rig.next, findsNothing);
      expect(rig.focused(rig.image), isTrue, reason: 'Next was not focused');

      rig = await _Rig.open(tester);
      rig.focus(rig.next);
      await tester.pump();
      await rig.remove(2);
      expect(rig.next, findsNothing, reason: 'sibling removal, count updated');
      expect(
        rig.focused(rig.previous),
        isTrue,
        reason: 'Next vanished focused',
      );
      await rig.remove(0);
      expect(
        rig.previous,
        findsNothing,
        reason: 'a lone still has no controls',
      );
      expect(
        rig.focused(rig.image),
        isTrue,
        reason: 'no control or label left',
      );
    },
  );

  testWidgets('photos_library_still_image_exposes_no_inert_swipe_actions', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final rig = await _Rig.open(tester);
    for (final node in rig.semanticNodes()) {
      final data = node.getSemanticsData();
      expect(data.hasAction(SemanticsAction.scrollLeft), isFalse);
      expect(data.hasAction(SemanticsAction.scrollRight), isFalse);
    }
    await rig.swipe(const Offset(-300, 0));
    expect(find.text('Photo 3 of 3'), findsOneWidget, reason: 'touch swipe');
    semantics.dispose();
  });

  testWidgets('photos_library_still_buttons_expose_working_tap_actions', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final rig = await _Rig.open(tester, at: 0);
    expect(rig.offers('Previous photo'), isFalse, reason: 'absent, not dim');
    await rig.semanticTap(rig.next);
    await settle(tester, done: () => rig.client.requests.length == 2);
    expect(find.text('Photo 2 of 3'), findsOneWidget);
    await rig.semanticTap(rig.next);
    await settle(tester, done: () => rig.client.requests.length == 3);
    expect(find.text('Photo 3 of 3'), findsOneWidget);
    expect(rig.offers('Next photo'), isFalse, reason: 'absent, not dim');
    await rig.semanticTap(rig.previous);
    await settle(tester, done: () => rig.client.requests.length == 4);
    expect(find.text('Photo 2 of 3'), findsOneWidget);
    await rig.semanticTap(rig.back);
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    semantics.dispose();
  });

  testWidgets('photos_library_still_swipe_never_moves_focus', (tester) async {
    final rig = await _Rig.open(tester, count: 5, at: 2);
    for (final held in [rig.back, rig.image, rig.previous, rig.next]) {
      rig.focus(held);
      await tester.pump();
      await rig.swipe(const Offset(-300, 0));
      expect(rig.focused(held), isTrue, reason: 'swipe to next');
      await rig.swipe(const Offset(300, 0));
      expect(rig.focused(held), isTrue, reason: 'swipe to previous');
    }
  });

  testWidgets(
    'photos_library_still_swipe_to_edge_applies_survivor_rule_when_focused_control_vanishes',
    (tester) async {
      final rig = await _Rig.open(tester, at: 1);
      rig.focus(rig.next);
      await tester.pump();
      await rig.swipe(const Offset(-300, 0));
      expect(rig.next, findsNothing);
      expect(rig.focused(rig.previous), isTrue);
      await rig.swipe(const Offset(300, 0));
      await rig.swipe(const Offset(300, 0));
      expect(rig.previous, findsNothing);
      expect(rig.focused(rig.next), isTrue, reason: 'Previous had no focus');
    },
  );

  testWidgets(
    'photos_library_still_system_back_and_escape_equal_back_control',
    (tester) async {
      final outcomes = <String, List<Object?>>{};
      for (final (name, close) in <(String, Future<void> Function(_Rig))>[
        ('control', (rig) => tester.tap(rig.back)),
        ('system', (rig) => tester.binding.handlePopRoute()),
        ('escape', (rig) => tester.sendKeyEvent(LogicalKeyboardKey.escape)),
      ]) {
        final rig = await _Rig.open(tester);
        final scroll = tester.state<ScrollableState>(verticalScrollable.first);
        final offset = scroll.position.pixels;
        await close(rig);
        await tester.pump();
        await tester.pump(const Duration(seconds: 1));
        await tester.pump();
        outcomes[name] = [
          find.byType(PhotosLibraryStillPreview).evaluate().isEmpty,
          rig.observer.pops,
          rig.client.requests.length,
          rig.driver.debugStillOrder(),
          scroll.position.pixels == offset,
        ];
      }
      expect(outcomes['control'], [true, 1, 1, null, true]);
      expect(outcomes['system'], outcomes['control']);
      expect(outcomes['escape'], outcomes['control']);

      final rig = await _Rig.open(tester);
      final cover = FocusNode(debugLabel: 'cover');
      addTearDown(cover.dispose);
      unawaited(
        Navigator.of(tester.element(find.byType(PhotosLibraryStillPreview)))
            .push(
              MaterialPageRoute<void>(
                builder: (_) => Focus(
                  autofocus: true,
                  focusNode: cover,
                  child: const Text('cover'),
                ),
              ),
            ),
      );
      for (var frame = 0; frame < 8; frame++) {
        await tester.pump(const Duration(milliseconds: 100));
        expect(cover.hasPrimaryFocus, isTrue, reason: 'frame $frame');
      }
      await rig.press(LogicalKeyboardKey.escape, moves: false);
      expect(cover.hasPrimaryFocus, isTrue, reason: 'Escape is the cover\'s');
      expect(
        find.byType(PhotosLibraryStillPreview, skipOffstage: false),
        findsOneWidget,
        reason: 'Escape did not close the covered viewer',
      );
    },
  );
}
