// Synthetic renders of the share confirmation sheet for the guide (photos-share-import 8.1): the
// production `ShareConfirmationSheet` over made-up accounts, albums and file names, in Day and in
// Evening. The checks always run; the PNGs are written only when `PHOTOS_SHARE_EXPORT_DIR` is set
// (see docs/photos-share-import.md for the command).

import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/share_sheet.dart';
import 'package:photos/texts/share_words.dart';
import 'package:stube_ui/stube_ui.dart';

import '../support/bundled_font.dart';

const _size = Size(393, 852);
const _pixelRatio = 3.0;

const _account = ShareAccount(
  identity: ShareIdentity(
    scope: AccountScope(server: 'https://home.example.org', account: 'sam'),
    household: 'h1',
  ),
  label: 'Sam',
  serverName: 'home.example.org',
  householdName: 'Home',
);

final class _Albums implements AlbumList, AlbumAudiences {
  _Albums(this.withShared);

  /// Whether one of the albums is another person's.
  final bool withShared;

  @override
  Future<List<AlbumListing>> list() async => [
    const AlbumListing(id: 'a-1', role: 'owner', name: 'Sample trip'),
    if (withShared)
      const AlbumListing(
        id: 'a-3',
        role: 'contributor',
        shared: true,
        name: 'Sample picnic',
      ),
    const AlbumListing(id: 'a-2', role: 'owner', name: 'Sample garden'),
  ];

  @override
  Future<AlbumViewers?> audience(String albumId) async =>
      const AlbumViewers(['Robin', 'Kim']);
}

ShareItem _item(String name, int size) =>
    ShareItem(id: name, name: name, size: size, copied: size);

final _items = [
  _item('IMG_0001.jpg', 3 * 1024 * 1024),
  _item('IMG_0002.jpg', 4 * 1024 * 1024),
  _item('VID_0003.mp4', 48 * 1024 * 1024),
];

/// One state of the sheet the guide shows.
final class _Scene {
  const _Scene(
    this.name, {
    this.networkAllowed = true,
    this.leftOut = const [],
    this.overCap = 0,
    this.choose,
  });

  final String name;
  final bool networkAllowed;
  final List<String> leftOut;
  final int overCap;

  /// The album tapped before the picture is taken, out of a list with a shared one.
  final String? choose;
}

const _scenes = [
  _Scene('share-sheet'),
  _Scene('share-sheet-mobile-data', networkAllowed: false),
  _Scene('share-sheet-left-out', leftOut: ['notes.pdf'], overCap: 2),
  _Scene('share-sheet-shared-album', choose: 'a-3'),
];

void main() {
  final output = Platform.environment['PHOTOS_SHARE_EXPORT_DIR'];

  setUpAll(() async {
    if (output == null) return;
    await loadBundledFont();
    final root = Platform.environment['FLUTTER_ROOT'];
    if (root == null) fail('Run this through flutter so FLUTTER_ROOT is set.');
    final icons = await File(
      '$root/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
    ).readAsBytes();
    await (FontLoader(
      'MaterialIcons',
    )..addFont(Future.value(ByteData.sublistView(icons)))).load();
  });

  for (final scene in _scenes) {
    for (final evening in [false, true]) {
      final name = '${scene.name}${evening ? '-evening' : ''}';
      testWidgets('renders $name', (tester) async {
        tester.view.physicalSize = _size * _pixelRatio;
        tester.view.devicePixelRatio = _pixelRatio;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: evening ? StubeTheme.dark() : StubeTheme.light(),
            home: RepaintBoundary(
              key: const ValueKey('share-capture'),
              child: Scaffold(
                body: ShareConfirmationSheet(
                  accounts: const [_account],
                  albumsFor: (_) => _Albums(scene.choose != null),
                  items: _items,
                  leftOut: scene.leftOut,
                  overCap: scene.overCap,
                  networkAllowed: scene.networkAllowed,
                  onConfirm: (_) {},
                  onDismiss: () {},
                  now: () => DateTime.utc(2026, 7, 5, 12),
                ),
              ),
            ),
          ),
        );
        await tester.pump();
        await tester.pump();
        if (scene.choose case final id?) {
          final row = find.byKey(ValueKey('share-album-$id'));
          await tester.ensureVisible(row);
          await tester.pump();
          await tester.tap(row);
          await tester.pump();
          await tester.ensureVisible(find.byKey(const ValueKey('share-ack')));
          // The highlight moves to the tapped row over a few frames.
          await tester.pumpAndSettle();
          expect(find.text('Shared with you'), findsOneWidget);
        }
        expect(tester.takeException(), isNull);

        // What a screen shows: the sheet's own words and the made-up names, nothing else.
        // The sheet with a chosen album is scrolled past its top.
        if (scene.choose == null) {
          expect(find.text(const EnglishShareWords().title), findsOneWidget);
          expect(find.textContaining('3 items, '), findsOneWidget);
        }
        expect(
          find.byKey(const ValueKey('share-cellular')),
          scene.networkAllowed ? findsNothing : findsOneWidget,
        );
        expect(
          find.textContaining('notes.pdf'),
          scene.leftOut.isEmpty ? findsNothing : findsWidgets,
        );

        if (output == null) return;
        await tester.runAsync(() => Directory(output).create(recursive: true));
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(const ValueKey('share-capture')),
        );
        final image = await boundary.toImage(pixelRatio: _pixelRatio);
        final data = await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.png),
        );
        expect(image.width, (_size.width * _pixelRatio).round());
        await tester.runAsync(
          () =>
              File('$output/$name.png')
                  .writeAsBytes(data!.buffer.asUint8List()),
        );
        image.dispose();
      });
    }
  }
}
