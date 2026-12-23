// What the row of a share paused at the album step offers (design A25): Add anyway, Choose another
// album and Skip the album, each after the words the person needs, and each reaching the engine once.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_album_decision.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

final class _Unreadable implements AlbumList {
  _Unreadable(this.error);

  final Object error;

  @override
  Future<List<AlbumListing>> list() async => throw error;
}

final class AlbumSource extends ScriptedSource implements ImportAlbumSource {
  AlbumSource(super.reading);

  AlbumHold? albumState = const AlbumHold(albumId: 'album-1', audience: true);
  DestinationOffer? offer = DestinationOffer.of(const [
    AlbumListing(id: 'album-1', role: 'owner', name: 'Holiday'),
    AlbumListing(id: 'album-2', role: 'owner', name: 'Family'),
  ]);

  @override
  Future<AlbumHold?> albumHold(String batchId) {
    holdReads++;
    return readHold?.call() ?? Future.value(albumState);
  }

  /// Holds the answer of [ownAlbums] until it completes.
  Completer<void>? offerGate;

  /// Runs when a decision is made, before it answers: what the engine did meanwhile.
  void Function()? beforeAnswer;

  @override
  Future<DestinationOffer?> ownAlbums() async {
    await offerGate?.future;
    return offer;
  }

  /// What the three decisions answer; `fails` throws instead.
  bool answer = true;
  bool fails = false;
  int holdReads = 0;
  Future<AlbumHold?> Function()? readHold;

  Future<bool> _decided(String call) async {
    calls.add(call);
    if (fails) throw StateError('no');
    beforeAnswer?.call();
    return answer;
  }

  @override
  Future<bool> addAnyway(String batchId, AlbumListing shown) =>
      _decided('addAnyway:${shown.id}:${shown.role}:${shown.shared}');

  @override
  Future<bool> chooseAlbum(String batchId, AlbumListing album) =>
      _decided('chooseAlbum:${album.id}:${album.shared}');

  @override
  Future<bool> skipAlbum(String batchId) => _decided('skipAlbum');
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

  testWidgets('skip_the_album_says_what_stays_in_the_album', (tester) async {
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(skip);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('already in the album stay there'),
      findsOneWidget,
    );
  });

  testWidgets('what_a_refused_decision_says_stays_after_the_hold_is_gone', (
    tester,
  ) async {
    final source = paused()..answer = false;
    addTearDown(source.close);
    source.beforeAnswer = () {
      // The share went on while the person was asked: no hold is left, and it is not paused.
      source.albumState = null;
      source.reading = at(ImportPhase.sending);
      source.changes.add(source.reading!);
    };
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(skip);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Skip the album'));
    await tester.pumpAndSettle();

    expect([addAnyway, choose, skip].map(tester.any), everyElement(isFalse));
    expect(
      find.text('This share is not waiting for a decision any more.'),
      findsOneWidget,
      reason: 'the buttons went, the words must not',
    );
  });

  testWidgets('add_anyway_shows_it_is_working_and_cancel_waits', (
    tester,
  ) async {
    final source = paused()..offerGate = Completer<void>();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pump();

    expect(find.byType(StubeLoading), findsOneWidget);
    expect(
      tester
          .widget<TextButton>(find.byKey(const ValueKey('import-cancel')))
          .onPressed,
      isNull,
      reason: 'a Cancel that is ignored must not look pressable',
    );

    source.offerGate!.complete();
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsOneWidget);
    await tester.tap(inDialog('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byType(StubeLoading), findsNothing);
    expect(
      tester
          .widget<TextButton>(find.byKey(const ValueKey('import-cancel')))
          .onPressed,
      isNotNull,
    );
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

  testWidgets(
    'add_anyway_without_a_connection_does_not_say_the_album_is_gone',
    (tester) async {
      final source = paused();
      source.offer = await DestinationOffer.read(
        _Unreadable(const RemoteFailure()),
      );
      addTearDown(source.close);
      await tester.pumpWidget(host(source));
      await tester.pump();

      await tester.tap(addAnyway);
      await tester.pumpAndSettle();

      expect(
        find.textContaining("Albums can't be listed right now"),
        findsOneWidget,
      );
      expect(find.textContaining("isn't available any more"), findsNothing);
      expect(find.textContaining('skip the album'), findsNothing);
    },
  );

  testWidgets('add_anyway_for_a_denied_list_says_so', (tester) async {
    final source = paused();
    source.offer = await DestinationOffer.read(
      _Unreadable(const RemoteAccessDenied()),
    );
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pumpAndSettle();

    expect(
      find.textContaining("Albums can't be listed for this account"),
      findsOneWidget,
    );
  });

  testWidgets('add_anyway_names_the_album', (tester) async {
    final source = paused();
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pumpAndSettle();

    expect(find.textContaining('Holiday'), findsOneWidget);
  });

  testWidgets('a_refused_add_anyway_says_the_album_changed', (tester) async {
    final source = paused()..answer = false;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(addAnyway);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Add anyway'));
    await tester.pumpAndSettle();

    expect(find.textContaining('The album changed'), findsOneWidget);
    expect(find.textContaining('Try again'), findsNothing);
    expect([addAnyway, choose, skip].map(tester.any), everyElement(isTrue));
  });

  testWidgets('a_failed_decision_says_so_and_can_be_tried_again', (
    tester,
  ) async {
    final source = paused()..fails = true;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(skip);
    await tester.pumpAndSettle();
    await tester.tap(inDialog('Skip the album'));
    await tester.pumpAndSettle();
    tester.takeException();

    expect(find.text("Couldn't do that. Try again."), findsOneWidget);
    expect(tester.widget<TextButton>(skip).onPressed, isNotNull);
  });

  testWidgets('choose_another_album_with_no_other_album_says_so', (
    tester,
  ) async {
    final source = paused();
    source.offer = DestinationOffer.of(const [
      AlbumListing(id: 'album-1', role: 'owner', name: 'Holiday'),
    ]);
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();

    await tester.tap(choose);
    await tester.pumpAndSettle();

    expect(find.textContaining('no other album'), findsOneWidget);
    expect(
      tester.widget<TextButton>(inDialog('Use this album')).onPressed,
      isNull,
    );
  });

  testWidgets('an_older_read_of_the_hold_never_overwrites_a_newer_one', (
    tester,
  ) async {
    final source = paused();
    final first = Completer<AlbumHold?>();
    source.readHold = () => first.future;
    addTearDown(source.close);
    await tester.pumpWidget(host(source));
    await tester.pump();
    // A newer reading arrives and its read answers at once: no hold any more.
    source.readHold = () => Future.value(null);
    source.changes.add(
      at(ImportPhase.paused, pausedFor: 'album_changed', settled: 1),
    );
    await tester.pump();
    expect(choose, findsNothing);

    first.complete(const AlbumHold(albumId: 'album-1', audience: true));
    await tester.pumpAndSettle();

    expect(choose, findsNothing, reason: 'the old answer is dropped');
  });

  for (final (reason, words) in [
    (
      'album_changed',
      "The album changed since you chose it, or can't be added to.",
    ),
    ('audience_unconfirmed', 'Confirm who can see the album.'),
    ('audience_changed', 'Who can see the album may have changed.'),
  ]) {
    testWidgets('the_row_says_why_for_$reason', (tester) async {
      final source = AlbumSource(at(ImportPhase.paused, pausedFor: reason));
      addTearDown(source.close);
      await tester.pumpWidget(host(source));
      await tester.pump();

      expect(find.textContaining(words), findsOneWidget);
      expect(find.textContaining('Resume to try again'), findsNothing);
    });
  }
}
