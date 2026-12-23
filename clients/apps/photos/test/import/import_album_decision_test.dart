// What the row of a share paused at the album step offers (design A25): Add anyway, Choose another
// album and Skip the album, each after the words the person needs, and each reaching the engine once.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_album_decision.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

final class AlbumSource extends ScriptedSource implements ImportAlbumSource {
  AlbumSource(super.reading);

  AlbumHold? albumState = const AlbumHold(albumId: 'album-1', audience: true);
  DestinationOffer? offer = DestinationOffer.of(const [
    AlbumListing(id: 'album-1', role: 'owner', name: 'Holiday'),
    AlbumListing(id: 'album-2', role: 'owner', name: 'Family'),
  ]);

  @override
  Future<AlbumHold?> albumHold(String batchId) async => albumState;

  @override
  Future<DestinationOffer?> ownAlbums() async => offer;

  @override
  Future<bool> addAnyway(String batchId, AlbumListing shown) async {
    calls.add('addAnyway:${shown.id}:${shown.role}:${shown.shared}');
    return true;
  }

  @override
  Future<bool> chooseAlbum(String batchId, AlbumListing album) async {
    calls.add('chooseAlbum:${album.id}:${album.shared}');
    return true;
  }

  @override
  Future<bool> skipAlbum(String batchId) async {
    calls.add('skipAlbum');
    return true;
  }
}

Widget host(ImportRowSource source) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(
    body: SingleChildScrollView(
      child: ImportProgressRow(source: source, batchId: 'b1'),
    ),
  ),
);

Finder inDialog(String label) => find.descendant(
  of: find.byType(AlertDialog),
  matching: find.widgetWithText(TextButton, label),
);

final addAnyway = find.byKey(const ValueKey('import-album-add-anyway'));
final choose = find.byKey(const ValueKey('import-album-choose'));
final skip = find.byKey(const ValueKey('import-album-skip'));

AlbumSource paused({AlbumHold? hold}) {
  final source = AlbumSource(
    at(ImportPhase.paused, pausedFor: 'audience_unconfirmed'),
  );
  if (hold != null) source.albumState = hold;
  return source;
}

void main() {
  testWidgets('a_source_without_album_decisions_has_no_album_buttons', (
    tester,
  ) async {
    final source = ScriptedSource(
      at(ImportPhase.paused, pausedFor: 'audience_unconfirmed'),
    );
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect([addAnyway, choose, skip].map(tester.any), everyElement(isFalse));
  });

  testWidgets('a_share_that_is_not_paused_has_no_album_buttons', (
    tester,
  ) async {
    final source = AlbumSource(at(ImportPhase.sending));
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect([addAnyway, choose, skip].map(tester.any), everyElement(isFalse));
  });

  testWidgets('album_failure_offers_choose_another_album_and_skip_the_album', (
    tester,
  ) async {
    final source = paused(
      hold: const AlbumHold(albumId: 'album-1', audience: false),
    );
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect(choose, findsOneWidget);
    expect(skip, findsOneWidget);
    expect(
      addAnyway,
      findsNothing,
      reason: 'an album that is gone or refused is never added to anyway',
    );
  });

  testWidgets('an_audience_hold_also_offers_add_anyway', (tester) async {
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect([addAnyway, choose, skip].map(tester.any), everyElement(isTrue));
  });

  testWidgets('add_anyway_shows_the_audience_and_records_what_was_shown', (
    tester,
  ) async {
    final source = paused();
    source.offer = DestinationOffer.of(const [
      AlbumListing(id: 'album-1', role: 'owner', shared: true, name: 'Holiday'),
    ]);
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pumpAndSettle();

    expect(find.textContaining('This album is shared'), findsOneWidget);
    expect(source.calls, isEmpty, reason: 'nothing is recorded by opening it');
    await tester.tap(inDialog('Add anyway'));
    await tester.pumpAndSettle();

    expect(source.calls, ['addAnyway:album-1:owner:true']);
  });

  testWidgets('add_anyway_can_be_cancelled_and_asks_nothing_of_the_engine', (
    tester,
  ) async {
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();

    expect(source.calls, isEmpty);
  });

  testWidgets('add_anyway_for_an_album_the_list_no_longer_has_adds_nothing', (
    tester,
  ) async {
    final source = paused();
    source.offer = DestinationOffer.of(const [
      AlbumListing(id: 'album-2', role: 'owner', name: 'Family'),
    ]);
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pumpAndSettle();

    expect(find.textContaining("isn't available"), findsOneWidget);
    expect(inDialog('Add anyway'), findsNothing);
    expect(source.calls, isEmpty);
  });

  testWidgets('choose_another_album_shows_the_audience_warning_again', (
    tester,
  ) async {
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(choose);
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('share-album-album-1')),
      findsNothing,
      reason: 'the album that failed is not offered again',
    );
    await tester.tap(find.byKey(const ValueKey('share-album-album-2')));
    await tester.pumpAndSettle();

    expect(find.textContaining("can't check who can see"), findsOneWidget);
    final use = inDialog('Use this album');
    expect(tester.widget<TextButton>(use).onPressed, isNull);
    await tester.tap(find.byKey(const ValueKey('share-ack')));
    await tester.pumpAndSettle();
    await tester.tap(use);
    await tester.pumpAndSettle();

    expect(source.calls, ['chooseAlbum:album-2:false']);
  });

  testWidgets('skip_the_album_asks_first_and_says_the_photos_stay', (
    tester,
  ) async {
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(skip);
    await tester.pumpAndSettle();
    expect(find.textContaining('stay in your library'), findsOneWidget);
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();
    expect(source.calls, isEmpty);

    await tester.tap(skip);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Skip the album'));
    await tester.pumpAndSettle();

    expect(source.calls, ['skipAlbum']);
  });

  testWidgets('the_buttons_are_named_and_reachable_by_a_screen_reader', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    expect(find.bySemanticsLabel('Add anyway'), findsOneWidget);
    expect(find.bySemanticsLabel('Choose another album'), findsOneWidget);
    expect(find.bySemanticsLabel('Skip the album'), findsOneWidget);
    handle.dispose();
  });
}
