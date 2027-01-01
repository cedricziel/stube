// The warning of a chosen album sits under that album and is on screen at once, however long the
// list is, on the share sheet and when another album is chosen for a held share.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_album_decision.dart';
import 'package:photos/import/share_sheet.dart';
import 'package:stube_ui/stube_ui.dart';

import '../support/bundled_font.dart';

const _account = ShareAccount(
  identity: ShareIdentity(
    scope: AccountScope(server: 'https://home.example.org', account: 'sam'),
    household: 'h1',
  ),
  label: 'Sam',
  serverName: 'home.example.org',
  householdName: 'Home',
);

final _listed = [
  for (var n = 1; n <= 20; n++)
    AlbumListing(id: 'a-$n', role: 'contributor', shared: true, name: 'A$n'),
];

/// Twenty albums of others; the names of an audience arrive when [names] completes.
final class _Albums implements AlbumList, AlbumAudiences {
  final names = Completer<AlbumViewers?>();

  @override
  Future<List<AlbumListing>> list() async => _listed;

  @override
  Future<AlbumViewers?> audience(String albumId) => names.future;
}

final class _Source implements ImportAlbumSource {
  _Source(this.albums);

  final _Albums albums;

  @override
  Future<DestinationOffer?> ownAlbums() => DestinationOffer.read(albums);

  @override
  Object? noSuchMethod(Invocation invocation) => throw UnimplementedError();
}

void main() {
  setUpAll(loadBundledFont);

  final ack = find.byKey(const ValueKey('share-ack'));
  Finder row(int n) => find.byKey(ValueKey('share-album-a-$n'));

  Future<void> pumpApp(WidgetTester tester, double scale, Widget home) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 844);
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(MaterialApp(theme: StubeTheme.light(), home: home));
    await tester.pumpAndSettle();
  }

  Future<_Albums> sheet(WidgetTester tester, double scale) async {
    final albums = _Albums();
    await pumpApp(
      tester,
      scale,
      Scaffold(
        body: ShareConfirmationSheet(
          accounts: const [_account],
          albumsFor: (_) => albums,
          items: const [
            ShareItem(id: 'i', name: 'IMG_0001.jpg', size: 10, copied: 10),
          ],
          leftOut: const [],
          overCap: 0,
          networkAllowed: true,
          onConfirm: (_) {},
          onDismiss: () {},
          now: () => DateTime.utc(2026, 7, 5, 12),
        ),
      ),
    );
    return albums;
  }

  Future<_Albums> held(WidgetTester tester, double scale) async {
    final albums = _Albums();
    await pumpApp(
      tester,
      scale,
      Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => unawaited(
              askAnotherAlbum(
                context,
                _Source(albums),
                const AlbumHold(albumId: 'gone', audience: false),
              ),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    return albums;
  }

  for (final (screen, open) in [('the sheet', sheet), ('a held share', held)]) {
    for (final scale in [1.0, 2.0]) {
      for (final chosen in [1, 10, 20]) {
        testWidgets(
          'on $screen the box is under album $chosen and on screen at '
          '${scale}x',
          (tester) async {
            final albums = await open(tester, scale);
            await tester.ensureVisible(row(chosen));
            await tester.pumpAndSettle();
            await tester.tap(row(chosen));
            await tester.pumpAndSettle();
            // The names make the warning longer after it is shown.
            albums.names.complete(
              const AlbumViewers(['Robin', 'Kim', 'Jonas', 'Ilse', 'Lea']),
            );
            await tester.pumpAndSettle();

            expect(ack.hitTestable(), findsOneWidget);
            expect(
              tester.getTopLeft(ack).dy,
              greaterThan(tester.getBottomLeft(row(chosen)).dy),
            );
            if (chosen < 20) {
              expect(
                tester.getTopLeft(row(chosen + 1)).dy,
                greaterThanOrEqualTo(tester.getBottomLeft(ack).dy),
              );
            }
          },
        );
      }
    }
  }
}
