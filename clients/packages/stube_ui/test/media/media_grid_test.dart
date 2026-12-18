import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

// A ThumbHash of a grey picture, as the photos API would send it.
const hash = '1QcSHQRnh493V4dIh4eXh1h4kJUI';
// A 1x1 transparent PNG, so a tile has a thumbnail whose frame never arrives synchronously.
final png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
);

Widget app(Widget child) => MaterialApp(theme: StubeTheme.light(), home: child);

List<StubeMediaSection> months(int count, int perMonth) => <StubeMediaSection>[
  for (var month = 0; month < count; month++)
    StubeMediaSection(
      title: 'Month $month',
      items: <StubeMediaItem>[
        for (var i = 0; i < perMonth; i++)
          StubeMediaItem(id: 'p$month-$i', caption: 'Photo $month-$i'),
      ],
    ),
];

Finder tileOf(String id) => find.byWidgetPredicate(
  (widget) => widget is StubeMediaTile && widget.item.id == id,
);

void main() {
  testWidgets('grid_builds_only_visible_tiles', (tester) async {
    await tester.pumpWidget(app(StubeMediaGrid(sections: months(6, 60))));

    // 360 tiles exist; the grid builds the ones near the viewport.
    expect(find.byType(StubeMediaTile).evaluate().length, lessThan(40));
    expect(find.text('Month 0'), findsOneWidget);
  });

  testWidgets('pinch_changes_column_count', (tester) async {
    await tester.pumpWidget(app(StubeMediaGrid(sections: months(1, 30))));

    final before = tester.getSize(find.byType(StubeMediaTile).first).width;
    // Pinching in (fingers together) zooms out: more columns, narrower tiles.
    final centre = tester.getCenter(find.byType(StubeMediaGrid));
    final first = await tester.createGesture();
    final second = await tester.createGesture();
    await first.down(centre - const Offset(80, 0));
    await second.down(centre + const Offset(80, 0));
    await tester.pump();
    await first.moveTo(centre - const Offset(20, 0));
    await tester.pump();
    await second.moveTo(centre + const Offset(20, 0));
    await tester.pump();
    await first.up();
    await second.up();
    await tester.pumpAndSettle();

    final after = tester.getSize(find.byType(StubeMediaTile).first).width;
    expect(after, lessThan(before), reason: 'zooming out shows more columns');
  });

  testWidgets('selection_announces_selected_state', (tester) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          selectionMode: true,
          selected: const <String>{'p0-1'},
          sections: months(1, 3),
        ),
      ),
    );

    expect(
      tester.getSemantics(tileOf('p0-1')),
      isSemantics(
        label: 'Photo 0-1',
        hasSelectedState: true,
        isSelected: true,
        isButton: true,
      ),
    );
    expect(
      tester.getSemantics(tileOf('p0-0')),
      isSemantics(hasSelectedState: true, isSelected: false),
    );
    semantics.dispose();
  });

  testWidgets('per_item_open_eligibility_disables_video_but_not_selection', (
    tester,
  ) async {
    final opened = <String>[];
    final selected = <String>[];
    final sections = <StubeMediaSection>[
      const StubeMediaSection(
        title: '',
        items: <StubeMediaItem>[
          StubeMediaItem(id: 'still', caption: 'Still'),
          StubeMediaItem(id: 'video', caption: 'Video', video: true),
        ],
      ),
    ];
    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          sections: sections,
          onOpen: (item) => opened.add(item.id),
          canOpen: (item) => !item.video,
        ),
      ),
    );

    await tester.tap(tileOf('video'));
    await tester.tap(tileOf('still'));
    expect(opened, ['still']);
    expect(
      tester.getSemantics(tileOf('video')),
      isSemantics(label: 'Video, video', isButton: false),
    );

    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          sections: sections,
          selectionMode: true,
          onTap: (item) => selected.add(item.id),
          onOpen: (item) => opened.add(item.id),
          canOpen: (item) => !item.video,
        ),
      ),
    );
    await tester.tap(tileOf('video'));
    expect(selected, ['video']);
    expect(opened, ['still']);
  });

  testWidgets(
    'a_failed_item_that_cannot_open_has_its_own_retry_and_stays_non_button',
    (tester) async {
      final handle = tester.ensureSemantics();
      final retried = <String>[];
      final opened = <String>[];
      await tester.pumpWidget(
        app(
          StubeMediaGrid(
            sections: const <StubeMediaSection>[
              StubeMediaSection(
                title: '',
                items: <StubeMediaItem>[
                  StubeMediaItem(id: 'still', caption: 'Still', failed: true),
                  StubeMediaItem(
                    id: 'clip',
                    caption: 'Clip',
                    video: true,
                    failed: true,
                  ),
                  StubeMediaItem(id: 'fine', caption: 'Fine', video: true),
                ],
              ),
            ],
            onOpen: (item) => opened.add(item.id),
            onRetry: (item) => retried.add(item.id),
            canOpen: (item) => !item.video,
          ),
        ),
      );

      final retry = find.bySemanticsLabel(RegExp('^Retry thumbnail'));
      expect(
        retry,
        findsOneWidget,
        reason: 'only the failed one that cannot open',
      );
      expect(
        tester.getSemantics(tileOf('clip')).flagsCollection.isButton,
        isFalse,
      );
      expect(
        tester.getSemantics(retry),
        isSemantics(
          label: "Retry thumbnail, Clip, couldn't load, video",
          isButton: true,
          hasTapAction: true,
        ),
      );
      expect(tester.getSize(retry).shortestSide, greaterThanOrEqualTo(44));

      await tester.tap(retry);
      expect(retried, ['clip']);
      expect(opened, isEmpty, reason: 'the tile itself does not open');
      await tester.tap(tileOf('still'));
      expect(opened, [
        'still',
      ], reason: 'an item that opens retries by opening');
      handle.dispose();
    },
  );

  testWidgets('open_eligibility_defaults_to_all_items', (tester) async {
    final opened = <String>[];
    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          sections: months(1, 1),
          onOpen: (item) => opened.add(item.id),
        ),
      ),
    );
    await tester.tap(tileOf('p0-0'));
    expect(opened, ['p0-0']);
  });

  testWidgets('tiles_meet_tap_target_guideline', (tester) async {
    tester.view.physicalSize = const Size(360, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app(StubeMediaGrid(sections: months(1, 9))));

    for (final element in find.byType(StubeMediaTile).evaluate()) {
      final size = tester.getSize(find.byWidget(element.widget));
      expect(size.width, greaterThanOrEqualTo(48));
      expect(size.height, greaterThanOrEqualTo(48));
    }
  });

  testWidgets('thumbhash_placeholder_shown_until_thumb_loads', (tester) async {
    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          sections: <StubeMediaSection>[
            StubeMediaSection(
              title: 'Month',
              items: <StubeMediaItem>[
                const StubeMediaItem(
                  id: 'a',
                  caption: 'Hashed',
                  thumbhash: hash,
                ),
                StubeMediaItem(
                  id: 'b',
                  caption: 'Thumbed',
                  thumb: MemoryImage(png),
                ),
              ],
            ),
          ],
        ),
      ),
    );

    // Both start on a placeholder: one from its ThumbHash, one while the frame decodes.
    expect(
      find.descendant(of: tileOf('a'), matching: find.byType(ColoredBox)),
      findsOneWidget,
    );
    expect(
      find.descendant(of: tileOf('b'), matching: find.byType(ColoredBox)),
      findsOneWidget,
    );

    // Decode the thumbnail outside the widget's own async frame, then rebuild.
    await tester.runAsync(() async {
      await precacheImage(
        MemoryImage(png),
        tester.element(find.byType(StubeMediaGrid)),
      );
    });
    await tester.pump();

    // The decoded thumbnail replaces the placeholder; the hash-only tile keeps its colour.
    expect(
      find.descendant(of: tileOf('b'), matching: find.byType(ColoredBox)),
      findsNothing,
    );
    expect(
      find.descendant(of: tileOf('a'), matching: find.byType(ColoredBox)),
      findsOneWidget,
    );
  });

  testWidgets('grid_reports_each_built_tile_to_item_shown', (tester) async {
    final shown = <String>[];
    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          sections: months(6, 60),
          onItemShown: (i) => shown.add(i.id),
        ),
      ),
    );
    await tester.pump();

    expect(shown, contains('p0-0'));
    expect(
      shown.length,
      greaterThanOrEqualTo(find.byType(StubeMediaTile).evaluate().length),
    );
    expect(
      shown,
      isNot(contains('p5-59')),
      reason: 'a tile that was never built',
    );
  });

  testWidgets('failed_item_shows_a_warning_and_says_it_could_not_load', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await tester.pumpWidget(
      app(
        StubeMediaGrid(
          sections: <StubeMediaSection>[
            StubeMediaSection(
              title: '',
              items: <StubeMediaItem>[
                const StubeMediaItem(id: 'a', caption: 'Beach', failed: true),
                const StubeMediaItem(id: 'b', caption: 'Hill'),
              ],
            ),
          ],
        ),
      ),
    );

    expect(
      find.descendant(of: tileOf('a'), matching: find.byType(StubeIcon)),
      findsOneWidget,
    );
    expect(
      find.descendant(of: tileOf('b'), matching: find.byType(StubeIcon)),
      findsNothing,
    );
    expect(find.bySemanticsLabel("Beach, couldn't load"), findsOneWidget);
    expect(find.bySemanticsLabel('Hill'), findsOneWidget);
    handle.dispose();
  });
}
