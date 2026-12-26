import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

const _favouriteKey = StubeMediaTile.favouriteBadgeKey;
const _durationKey = StubeMediaTile.durationBadgeKey;

Widget _app(Widget child, {ThemeData? theme, double textScale = 1}) =>
    MaterialApp(
      theme: theme ?? StubeTheme.light(),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: TextScaler.linear(textScale)),
        child: child!,
      ),
      home: Scaffold(body: child),
    );

Widget _tile(StubeMediaItem item, {VoidCallback? onOpen}) => Center(
  child: SizedBox.square(
    dimension: 138,
    child: StubeMediaTile(item: item, onOpen: onOpen),
  ),
);

Finder _heart(Finder within) => find.descendant(
  of: within,
  matching: find.byWidgetPredicate(
    (widget) => widget is StubeIcon && widget.name == 'favourite',
  ),
);

Finder _play(Finder within) => find.descendant(
  of: within,
  matching: find.byWidgetPredicate(
    (widget) => widget is StubeIcon && widget.name == 'play',
  ),
);

const _themes = <(String, bool)>[('day', false), ('evening', true)];

ThemeData _theme(bool dark) => dark ? StubeTheme.dark() : StubeTheme.light();

double _luminance(Color c) {
  double channel(double v) =>
      v <= 0.03928 ? v / 12.92 : math.pow((v + 0.055) / 1.055, 2.4).toDouble();
  return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b);
}

/// The WCAG contrast ratio of two opaque colours.
double _contrast(Color a, Color b) {
  final la = _luminance(a);
  final lb = _luminance(b);
  return (math.max(la, lb) + 0.05) / (math.min(la, lb) + 0.05);
}

void main() {
  testWidgets('heart_only_for_a_favourite', (tester) async {
    await tester.pumpWidget(
      _app(_tile(const StubeMediaItem(id: 'a', caption: 'Day'))),
    );
    expect(_heart(find.byType(StubeMediaTile)), findsNothing);

    await tester.pumpWidget(
      _app(
        _tile(const StubeMediaItem(id: 'a', caption: 'Day', favourite: true)),
      ),
    );
    expect(_heart(find.byType(StubeMediaTile)), findsOneWidget);
    expect(find.byKey(_durationKey), findsNothing);
  });

  testWidgets('duration_only_for_a_video_with_a_positive_duration', (
    tester,
  ) async {
    Future<void> show(StubeMediaItem item) async {
      await tester.pumpWidget(_app(_tile(item)));
    }

    await show(
      const StubeMediaItem(
        id: 'v',
        caption: 'Day',
        video: true,
        duration: Duration(seconds: 65),
      ),
    );
    expect(find.text('1:05'), findsOneWidget);
    expect(_play(find.byType(StubeMediaTile)), findsOneWidget);

    await show(
      const StubeMediaItem(
        id: 'p',
        caption: 'Day',
        duration: Duration(seconds: 65),
      ),
    );
    expect(find.byKey(_durationKey), findsNothing, reason: 'a photo has none');
    expect(find.text('1:05'), findsNothing);

    for (final duration in <Duration?>[
      null,
      Duration.zero,
      const Duration(seconds: -3),
    ]) {
      await show(
        StubeMediaItem(
          id: 'v',
          caption: 'Day',
          video: true,
          duration: duration,
        ),
      );
      expect(find.byKey(_durationKey), findsNothing, reason: '$duration');
      expect(
        _play(find.byType(StubeMediaTile)),
        findsOneWidget,
        reason: 'the play glyph stays without a duration',
      );
    }
  });

  testWidgets('labels_read_the_tile_once_with_date_video_duration_favourite', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    Future<SemanticsNode> node(StubeMediaItem item) async {
      await tester.pumpWidget(_app(_tile(item)));
      return tester.getSemantics(find.byType(StubeMediaTile));
    }

    var n = await node(const StubeMediaItem(id: 'a', caption: 'Fri 10 Apr'));
    expect(n.label, 'Fri 10 Apr');

    n = await node(
      const StubeMediaItem(id: 'a', caption: 'Fri 10 Apr', favourite: true),
    );
    expect(n.label, 'Fri 10 Apr, favourite');
    expect(n.childrenCount, 0, reason: 'the heart is not read apart');

    n = await node(
      const StubeMediaItem(id: 'v', caption: 'Fri 10 Apr', video: true),
    );
    expect(n.label, 'Fri 10 Apr, video', reason: 'no duration, no wording');

    n = await node(
      const StubeMediaItem(
        id: 'v',
        caption: 'Fri 10 Apr',
        video: true,
        duration: Duration(seconds: 24),
      ),
    );
    expect(n.label, 'Fri 10 Apr, video, 24 seconds');
    expect(n.childrenCount, 0, reason: 'the duration is not read apart');

    n = await node(
      const StubeMediaItem(
        id: 'v',
        caption: 'Fri 10 Apr',
        video: true,
        favourite: true,
        duration: Duration(seconds: 65),
      ),
    );
    expect(n.label, 'Fri 10 Apr, video, 1 minute 5 seconds, favourite');

    n = await node(
      const StubeMediaItem(
        id: 'p',
        caption: 'Fri 10 Apr',
        duration: Duration(seconds: 65),
      ),
    );
    expect(n.label, 'Fri 10 Apr', reason: 'a photo never speaks a duration');
    semantics.dispose();
  });

  testWidgets('badges_are_not_controls_and_taps_do_what_they_did', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    var opened = 0;
    await tester.pumpWidget(
      _app(
        _tile(
          const StubeMediaItem(id: 'p', caption: 'Day', favourite: true),
          onOpen: () => opened++,
        ),
      ),
    );
    final tile = find.byType(StubeMediaTile);
    expect(find.byKey(_favouriteKey), findsOneWidget);
    for (final control in <Type>[
      InkResponse,
      ButtonStyleButton,
      IconButton,
      Focus,
      FocusableActionDetector,
    ]) {
      expect(
        find.descendant(of: tile, matching: find.byType(control)),
        findsNothing,
        reason: '$control would make a badge a control',
      );
    }
    final data = tester.getSemantics(tile).getSemanticsData();
    expect(data.hasAction(SemanticsAction.tap), isTrue, reason: 'the tile');
    expect(tester.getSemantics(tile).childrenCount, 0);

    await tester.tap(find.byKey(_favouriteKey));
    expect(opened, 1, reason: 'the heart is part of the tile, nothing more');

    await tester.pumpWidget(
      _app(
        _tile(
          const StubeMediaItem(
            id: 'v',
            caption: 'Day',
            video: true,
            duration: Duration(seconds: 9),
          ),
        ),
      ),
    );
    await tester.tap(find.byKey(_durationKey));
    expect(
      tester
          .getSemantics(find.byType(StubeMediaTile))
          .getSemanticsData()
          .hasAction(SemanticsAction.tap),
      isFalse,
      reason: 'a video without an open callback has no tap action',
    );
    semantics.dispose();
  });

  for (final (name, dark) in _themes) {
    testWidgets('badges_are_white_on_the_picture_with_a_shadow_in_$name', (
      tester,
    ) async {
      final theme = _theme(dark);
      final colors = theme.extension<StubeTokens>()!.colors;
      await tester.pumpWidget(
        _app(
          _tile(
            const StubeMediaItem(
              id: 'v',
              caption: 'Day',
              video: true,
              favourite: true,
              duration: Duration(seconds: 65),
            ),
          ),
          theme: theme,
        ),
      );
      for (final key in <Key>[_favouriteKey, _durationKey]) {
        expect(
          find.descendant(
            of: find.byKey(key),
            matching: find.byWidgetPredicate(
              (w) => w is DecoratedBox || w is ColoredBox,
            ),
          ),
          findsNothing,
          reason: 'no box hides the picture',
        );
      }
      final onMedia = Color(colors.onMedia);
      final icon = tester.widget<StubeIcon>(_heart(find.byKey(_favouriteKey)));
      expect(icon.color, onMedia);
      expect(icon.shadow, Color(colors.media));
      final text = tester.widget<Text>(find.text('1:05'));
      expect(text.style!.color, onMedia);
      expect(text.style!.shadows, isNotEmpty);
      // Evening and Day alike: the badge never follows the page's ink.
      expect(_contrast(onMedia, Color(colors.media)), greaterThan(7));

      final tile = tester.getRect(find.byType(StubeMediaTile));
      final heart = tester.getRect(find.byKey(_favouriteKey));
      final duration = tester.getRect(find.byKey(_durationKey));
      expect(heart.center.dx, greaterThan(tile.center.dx), reason: 'right');
      expect(heart.center.dy, lessThan(tile.center.dy), reason: 'top');
      expect(duration.center.dx, greaterThan(tile.center.dx), reason: 'right');
      expect(duration.center.dy, greaterThan(tile.center.dy), reason: 'bottom');
    });
  }

  testWidgets('tiles_are_square_cornered_and_two_pixels_apart_edge_to_edge', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      _app(
        const StubeMediaGrid(
          sections: <StubeMediaSection>[
            StubeMediaSection(
              title: '',
              items: <StubeMediaItem>[
                StubeMediaItem(id: 'a', caption: 'A'),
                StubeMediaItem(id: 'b', caption: 'B'),
                StubeMediaItem(id: 'c', caption: 'C'),
              ],
            ),
          ],
          columns: 3,
        ),
      ),
    );
    final [a, b, c] = [
      for (final id in ['a', 'b', 'c'])
        tester.getRect(
          find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == id),
        ),
    ];
    expect(a.left, 0);
    expect(c.right, 390);
    expect(b.left - a.right, 2);
    for (final box in tester.widgetList<Container>(
      find.descendant(
        of: find.byType(StubeMediaTile),
        matching: find.byType(Container),
      ),
    )) {
      expect((box.decoration! as BoxDecoration).borderRadius, isNull);
    }
  });

  for (final (name, dark) in _themes) {
    for (final (width, scale) in <(double, double)>[
      (320, 2),
      (390, 1),
      (390, 2),
    ]) {
      testWidgets(
        'geometry_is_unchanged_and_badges_fit_at_${width}dp_${scale}x_text_in_$name',
        (tester) async {
          tester.view.physicalSize = Size(width, 640);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.reset);

          Future<List<Rect>> tiles(bool badges) async {
            await tester.pumpWidget(
              _app(
                StubeMediaGrid(
                  sections: <StubeMediaSection>[
                    StubeMediaSection(
                      title: '',
                      items: <StubeMediaItem>[
                        StubeMediaItem(
                          id: 'a',
                          caption: 'A',
                          favourite: badges,
                        ),
                        StubeMediaItem(
                          id: 'b',
                          caption: 'B',
                          video: true,
                          favourite: badges,
                          duration: badges
                              ? const Duration(seconds: 3723)
                              : null,
                        ),
                      ],
                    ),
                  ],
                  columns: 3,
                ),
                textScale: scale,
                theme: _theme(dark),
              ),
            );
            expect(tester.takeException(), isNull);
            return [
              for (final id in ['a', 'b'])
                tester.getRect(
                  find.byWidgetPredicate(
                    (w) => w is StubeMediaTile && w.item.id == id,
                  ),
                ),
            ];
          }

          final plain = await tiles(false);
          final badged = await tiles(true);
          expect(badged, plain, reason: 'badges never resize or move a tile');
          final video = badged[1];
          final duration = tester.getRect(find.byKey(_durationKey));
          expect(video.contains(duration.topLeft), isTrue);
          expect(
            video.contains(duration.bottomRight - const Offset(1, 1)),
            isTrue,
          );
          expect(find.text('1:02:03'), findsOneWidget);
        },
      );
    }
  }
}
