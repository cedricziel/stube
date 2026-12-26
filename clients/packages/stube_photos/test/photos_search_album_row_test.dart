import 'dart:async';
import 'dart:convert';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart' show ImageStreamListener;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
);

PhotosSearchAlbum _row(
  int n, {
  String? title,
  int count = 12,
  String? sharedBy,
}) => PhotosSearchAlbum(
  summary: PhotosAlbumSummary(
    count: count,
    description: '',
    id: '018f0f3e-8b2a-7c11-9a4d-${n.toRadixString(16).padLeft(12, '0')}',
    role: sharedBy == null ? 'owner' : 'viewer',
    shared: sharedBy != null,
    title: title ?? 'Album $n',
    updatedAt: DateTime.utc(2026),
  ),
  sharedBy: sharedBy,
);

Widget _app(Widget child, {ThemeData? theme, double textScale = 1}) =>
    MaterialApp(
      theme: theme ?? StubeTheme.light(),
      builder: (context, app) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: TextScaler.linear(textScale)),
        child: app!,
      ),
      home: Scaffold(body: SingleChildScrollView(child: child)),
    );

class _Failing extends ImageProvider<_Failing> {
  @override
  Future<_Failing> obtainKey(ImageConfiguration configuration) =>
      Future.value(this);

  @override
  ImageStreamCompleter loadImage(_Failing key, ImageDecoderCallback decode) =>
      OneFrameImageStreamCompleter(Future.error(StateError('refused')));
}

void main() {
  group('the cover', () {
    testWidgets('no_cover_shows_the_photo_icon', (tester) async {
      await tester.pumpWidget(_app(const PhotosAlbumCover()));

      expect(find.byType(StubeIcon), findsOneWidget);
      expect(tester.widget<StubeIcon>(find.byType(StubeIcon)).name, 'photos');
      expect(find.byType(Image), findsNothing);
      expect(tester.getSize(find.byType(PhotosAlbumCover)), const Size(56, 56));
    });

    testWidgets('a_loaded_cover_is_the_picture', (tester) async {
      await tester.pumpWidget(_app(PhotosAlbumCover(image: MemoryImage(_png))));
      await tester.pump();

      expect(find.byType(Image), findsOneWidget);
      expect(find.byType(StubeIcon), findsNothing);
    });

    testWidgets('a_refused_cover_shows_the_photo_icon', (tester) async {
      await tester.pumpWidget(_app(PhotosAlbumCover(image: _Failing())));
      await tester.pump();
      await tester.pump();

      expect(find.byType(StubeIcon), findsOneWidget);
    });

    testWidgets('the_cover_has_a_4_dp_radius_on_the_sunken_surface', (
      tester,
    ) async {
      await tester.pumpWidget(_app(const PhotosAlbumCover()));

      final clip = tester.widget<ClipRRect>(find.byType(ClipRRect));
      expect(clip.borderRadius, BorderRadius.circular(4));
      final theme = StubeTheme.light();
      final box = tester.widget<ColoredBox>(
        find.descendant(
          of: find.byType(PhotosAlbumCover),
          matching: find.byType(ColoredBox),
        ),
      );
      expect(box.color, theme.colorScheme.surfaceContainerLow);
    });
  });

  group('a row', () {
    Widget row({
      String title = 'Urlaub in Ligurien',
      int count = 12,
      String? sharedBy,
      VoidCallback? onOpen,
    }) => PhotosAlbumRow(
      title: title,
      count: count,
      sharedBy: sharedBy,
      onOpen: onOpen ?? () {},
    );

    testWidgets('a_row_reads_as_one_button', (tester) async {
      final handle = tester.ensureSemantics();
      await tester.pumpWidget(_app(row(sharedBy: 'Anna')));

      expect(
        tester.getSemantics(find.byType(PhotosAlbumRow)),
        containsSemantics(
          label: 'Urlaub in Ligurien, 12 items, shared by Anna',
          isButton: true,
          hasTapAction: true,
        ),
      );
      expect(find.bySemanticsLabel('Urlaub in Ligurien'), findsNothing);
      handle.dispose();
    });

    testWidgets('an_own_album_names_no_sharer_and_one_item_is_singular', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await tester.pumpWidget(_app(row(count: 1)));

      expect(
        tester.getSemantics(find.byType(PhotosAlbumRow)).label,
        'Urlaub in Ligurien, 1 item',
      );
      expect(find.text('1 item'), findsOneWidget);
      expect(find.textContaining('Shared by'), findsNothing);
      handle.dispose();
    });

    testWidgets('a_row_shows_title_and_below_it_count_and_sharer', (
      tester,
    ) async {
      await tester.pumpWidget(_app(row(sharedBy: 'Anna')));

      final title = tester.getTopLeft(find.text('Urlaub in Ligurien'));
      final details = tester.getTopLeft(find.text('12 items · Shared by Anna'));
      expect(details.dy, greaterThan(title.dy));
      expect(details.dx, title.dx);
    });

    testWidgets('a_row_is_never_shorter_than_56_dp_and_has_20_dp_margins', (
      tester,
    ) async {
      await tester.pumpWidget(_app(row()));

      expect(
        tester.getSize(find.byType(PhotosAlbumRow)).height,
        greaterThanOrEqualTo(56),
      );
      expect(tester.getTopLeft(find.byType(PhotosAlbumCover)).dx, 20);
      final end = tester.getTopRight(find.byType(PhotosAlbumRow)).dx;
      final text = tester.getTopRight(find.text('Urlaub in Ligurien')).dx;
      expect(end - text, greaterThanOrEqualTo(20));
    });

    testWidgets('a_tap_opens_it', (tester) async {
      var opened = 0;
      await tester.pumpWidget(_app(row(onOpen: () => opened++)));

      await tester.tap(find.byType(PhotosAlbumRow));

      expect(opened, 1);
    });

    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      testWidgets(
        'a_long_title_fits_320_dp_at_double_text_${theme.brightness.name}',
        (tester) async {
          tester.view
            ..physicalSize = const Size(640, 1600)
            ..devicePixelRatio = 2;
          addTearDown(tester.view.reset);
          await tester.pumpWidget(
            _app(
              row(
                title: 'Urlaub in Ligurien mit der ganzen Familie und allen Freunden 2026',
                sharedBy: 'Maximiliane von und zu Hohenlohe-Langenburg',
              ),
              theme: theme,
              textScale: 2,
            ),
          );

          expect(tester.takeException(), isNull);
          final title = tester.widget<Text>(
            find.text(
              'Urlaub in Ligurien mit der ganzen Familie und allen Freunden 2026',
            ),
          );
          expect(title.maxLines, 1);
          expect(title.overflow, TextOverflow.ellipsis);
          expect(
            tester.getSize(find.byType(PhotosAlbumCover)),
            const Size(56, 56),
          );
          expect(
            tester.getSize(find.byType(PhotosAlbumRow)).width,
            lessThanOrEqualTo(320),
          );
        },
      );
    }
  });

  group('the group', () {
    Widget group(
      List<PhotosSearchAlbum> rows, {
      ValueChanged<PhotosSearchAlbum>? onOpen,
    }) => PhotosSearchAlbumsGroup(
      rows: rows,
      coverOf: (_) => null,
      onOpen: onOpen ?? (_) {},
    );

    testWidgets('no_group_without_albums', (tester) async {
      await tester.pumpWidget(_app(group(const [])));

      expect(find.text('Albums'), findsNothing);
      expect(find.byType(PhotosAlbumRow), findsNothing);
    });

    testWidgets('up_to_three_rows_and_no_button_for_three_or_fewer', (
      tester,
    ) async {
      await tester.pumpWidget(_app(group([_row(1), _row(2), _row(3)])));

      expect(find.text('Albums'), findsOneWidget);
      expect(find.byType(PhotosAlbumRow), findsNWidgets(3));
      expect(find.textContaining('Show all albums'), findsNothing);
    });

    testWidgets('three_rows_then_show_all_expands_in_place', (tester) async {
      await tester.pumpWidget(
        _app(group([for (var n = 1; n <= 5; n++) _row(n)])),
      );

      expect(find.byType(PhotosAlbumRow), findsNWidgets(3));
      expect(find.text('Show all albums (5)'), findsOneWidget);

      await tester.tap(find.text('Show all albums (5)'));
      await tester.pump();

      expect(find.byType(PhotosAlbumRow), findsNWidgets(5));
      expect(find.textContaining('Show all albums'), findsNothing);
    });

    testWidgets('the_heading_is_a_heading_and_a_tap_reports_the_album', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      PhotosSearchAlbum? opened;
      await tester.pumpWidget(
        _app(group([_row(1)], onOpen: (a) => opened = a)),
      );

      expect(
        tester.getSemantics(find.text('Albums')),
        containsSemantics(label: 'Albums', isHeader: true),
      );
      await tester.tap(find.byType(PhotosAlbumRow));
      expect(opened?.title, 'Album 1');
      handle.dispose();
    });

    testWidgets(
      'a_new_set_of_rows_keeps_the_group_expanded_only_for_the_same_query',
      (tester) async {
        final five = [for (var n = 1; n <= 5; n++) _row(n)];
        await tester.pumpWidget(_app(group(five)));
        await tester.tap(find.text('Show all albums (5)'));
        await tester.pump();

        await tester.pumpWidget(
          _app(
            PhotosSearchAlbumsGroup(
              key: const ValueKey('other query'),
              rows: five,
              coverOf: (_) => null,
              onOpen: (_) {},
            ),
          ),
        );

        expect(find.byType(PhotosAlbumRow), findsNWidgets(3));
      },
    );
  });
}
