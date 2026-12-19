import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/remote_access.dart';
import 'package:photos/import/share_sheet.dart';
import 'package:stube_ui/stube_ui.dart';

import 'staging_support.dart';
import 'support.dart';

// Design D5, D7, D10, D11, task 3.2: the sheet that names who the share is for,
// where it goes and what it costs, before anything leaves the phone.
final class _Albums implements AlbumList {
  _Albums(this.answer);

  final Future<List<AlbumListing>> Function() answer;
  int calls = 0;

  @override
  Future<List<AlbumListing>> list() {
    calls++;
    return answer();
  }
}

const _anna = ShareAccount(
  id: 'anna',
  label: 'Anna',
  server: 'photos.example',
  household: 'Home',
);
const _ben = ShareAccount(
  id: 'ben',
  label: 'Ben',
  server: 'other.example',
  household: 'Work',
);
const _trip = AlbumListing(id: 'a-trip', role: 'owner', name: 'Trip');
const _cats = AlbumListing(id: 'a-cats', role: 'owner', name: 'Cats');
const _gib = 1024 * 1024 * 1024;

ShareItem _item(String name, {int size = 10}) =>
    ShareItem(id: name, name: name, size: size, copied: size);

Future<List<AlbumListing>> _now(List<AlbumListing> albums) async => albums;

void main() {
  late List<ShareConfirmation> confirmed;
  late int dismissed;
  late Map<String, _Albums> albums;

  setUp(() {
    confirmed = [];
    dismissed = 0;
    albums = {
      'anna': _Albums(() => _now([_trip])),
      'ben': _Albums(() => _now([_cats])),
    };
  });

  Widget sheet({
    List<ShareAccount> accounts = const [_anna],
    List<ShareItem>? items,
    List<String> leftOut = const [],
    bool networkAllowed = true,
    FutureOr<void> Function()? onDismiss,
    String? initialAccountId,
    Key? key,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: ShareConfirmationSheet(
        key: key,
        accounts: accounts,
        albumsFor: (account) => albums[account.id]!,
        items: items ?? [_item('a.jpg'), _item('b.jpg'), _item('c.mp4')],
        leftOut: leftOut,
        networkAllowed: networkAllowed,
        initialAccountId: initialAccountId,
        onConfirm: confirmed.add,
        onDismiss: onDismiss ?? () => dismissed++,
        now: () => DateTime.utc(2026, 3, 1, 12),
      ),
    ),
  );

  Future<void> show(WidgetTester tester, Widget widget) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(widget);
    await tester.pump();
  }

  final confirm = find.byKey(const ValueKey('share-confirm'));
  final dismiss = find.byKey(const ValueKey('share-dismiss'));
  final ack = find.byKey(const ValueKey('share-ack'));
  final cellular = find.byKey(const ValueKey('share-cellular'));
  Finder album(String id) => find.byKey(ValueKey('share-album-$id'));
  Finder account(String id) => find.byKey(ValueKey('share-account-$id'));
  bool enabled(WidgetTester tester, Finder button) =>
      tester.widget<ButtonStyleButton>(button).onPressed != null;

  group('the sheet', () {
    testWidgets('sheet_names_account_server_and_household', (tester) async {
      await show(tester, sheet());

      expect(find.text('Anna'), findsOneWidget);
      expect(find.textContaining('photos.example'), findsOneWidget);
      expect(find.textContaining('Home'), findsOneWidget);
      final named = tester.getBottomLeft(find.text('Anna')).dy;
      expect(named, lessThan(tester.getTopLeft(confirm).dy));
      expect(find.byType(StubeSheet), findsOneWidget);
      expect(find.byType(StubeProgressRow), findsNWidgets(3));
    });

    testWidgets('second_account_selects_its_own_album_list', (tester) async {
      await show(tester, sheet(accounts: const [_anna, _ben]));
      expect(album('a-trip'), findsOneWidget);

      await tester.tap(account('ben'));
      await tester.pump();

      expect(albums['ben']!.calls, 1);
      expect(album('a-cats'), findsOneWidget);
      expect(album('a-trip'), findsNothing);
      await tester.tap(album('a-cats'));
      await tester.pump();
      await tester.tap(ack);
      await tester.pump();
      await tester.tap(confirm);
      expect(confirmed.single.accountId, 'ben');
      expect(confirmed.single.destination.albumId, 'a-cats');
    });

    testWidgets('sheet_with_no_account_says_sign_in_and_stages_nothing', (
      tester,
    ) async {
      await show(tester, sheet(accounts: const [], items: const []));

      expect(find.textContaining('Sign in to Stube Photos first'), findsOne);
      expect(confirm, findsNothing);
      expect(find.byType(StubeProgressRow), findsNothing);
      expect(albums['anna']!.calls + albums['ben']!.calls, 0);
      await tester.tap(dismiss);
      expect((confirmed.length, dismissed), (0, 1));
    });

    testWidgets('dismissing_the_sheet_deletes_staging_and_sends_nothing', (
      tester,
    ) async {
      final world = World();
      addTearDown(world.dispose);
      final area = world.area(ada);
      await tester.runAsync(() async => stage(area, 'b1', ['1', '2']));
      expect(await tester.runAsync(area.stagedBytes), greaterThan(0));

      await show(tester, sheet(onDismiss: () async => area.deleteBatch('b1')));
      await tester.runAsync(() async {
        await tester.tap(dismiss);
        await Future<void>.delayed(const Duration(milliseconds: 100));
      });

      expect(await tester.runAsync(area.stagedBytes), 0);
      expect(confirmed, isEmpty);
      expect(albums['anna']!.calls, 1, reason: 'only the list read, no add');
    });

    testWidgets(
      'confirm_is_disabled_until_the_audience_warning_is_acknowledged',
      (tester) async {
        await show(tester, sheet());
        expect(enabled(tester, confirm), isTrue, reason: 'private by default');
        expect(ack, findsNothing);

        await tester.tap(album('a-trip'));
        await tester.pump();

        final warning = AudienceWarning.of(_trip).text;
        expect(find.text(warning), findsOneWidget);
        expect(warning.toLowerCase(), isNot(contains('is private')));
        expect(find.textContaining('This album is shared'), findsNothing);
        expect(enabled(tester, confirm), isFalse);
        await tester.tap(ack);
        await tester.pump();
        expect(enabled(tester, confirm), isTrue);
        await tester.tap(confirm);
        final result = confirmed.single;
        expect(result.destination.albumId, 'a-trip');
        expect(result.ack!.albumId, 'a-trip');
        expect(result.ack!.at, DateTime.utc(2026, 3, 1, 12));
      },
    );

    testWidgets('mixed_share_names_the_items_left_out', (tester) async {
      await show(
        tester,
        sheet(
          items: [_item('a.jpg'), _item('b.jpg')],
          leftOut: const ['notes.txt'],
        ),
      );

      expect(find.byType(StubeProgressRow), findsNWidgets(2));
      expect(
        find.text('1 item is not a photo or video and was left out: notes.txt'),
        findsOneWidget,
      );
    });

    testWidgets('sheet_shows_total_size_and_the_mobile_data_choice', (
      tester,
    ) async {
      await show(
        tester,
        sheet(
          items: [
            _item('a.mp4', size: 2 * _gib),
            _item('b.jpg', size: _gib),
          ],
          networkAllowed: false,
        ),
      );

      expect(find.text('Total size: 3.0 GiB'), findsOneWidget);
      expect(find.text('Upload over mobile data for this share'), findsOne);
      expect(tester.widget<SwitchListTile>(cellular).value, isFalse);
      await tester.tap(cellular);
      await tester.pump();
      await tester.tap(confirm);
      expect(confirmed.single.cellular, isTrue);
    });

    testWidgets('an_allowed_network_offers_no_mobile_data_choice', (
      tester,
    ) async {
      await show(tester, sheet());

      expect(find.textContaining('Total size'), findsOneWidget);
      expect(cellular, findsNothing);
      await tester.tap(confirm);
      expect(confirmed.single.cellular, isFalse);
    });
  });

  group('private by default', () {
    testWidgets('confirms into the library with no album and no ack', (
      tester,
    ) async {
      await show(tester, sheet());
      await tester.tap(confirm);

      final result = confirmed.single;
      expect(result.destination, isA<PrivateDestination>());
      expect(result.ack, isNull);
      expect(result.accountId, 'anna');
    });

    testWidgets('a denied list offers no album and still confirms', (
      tester,
    ) async {
      albums['anna'] = _Albums(() => throw const RemoteAccessDenied());
      await show(tester, sheet());

      expect(album('a-trip'), findsNothing);
      expect(find.text("Albums can't be listed for this account."), findsOne);
      await tester.tap(confirm);
      expect(confirmed.single.destination, isA<PrivateDestination>());
    });

    testWidgets('an_unexpected_error_reads_as_unavailable_and_still_confirms', (
      tester,
    ) async {
      albums['anna'] = _Albums(() => throw StateError('boom'));
      await show(tester, sheet());

      expect(find.text("Albums can't be listed right now."), findsOneWidget);
      await tester.tap(confirm);
      expect(confirmed.single.destination, isA<PrivateDestination>());
    });

    testWidgets('a_share_with_nothing_to_add_cannot_be_confirmed', (
      tester,
    ) async {
      await show(tester, sheet(items: const [], leftOut: const ['notes.txt']));

      expect(enabled(tester, confirm), isFalse);
    });

    testWidgets('only the albums the account may add to are offered', (
      tester,
    ) async {
      albums['anna'] = _Albums(
        () => _now(const [_trip, AlbumListing(id: 'v', role: 'viewer')]),
      );
      await show(tester, sheet());

      expect(album('a-trip'), findsOneWidget);
      expect(album('v'), findsNothing);
    });

    testWidgets('choosing another album asks for the acknowledgement again', (
      tester,
    ) async {
      albums['anna'] = _Albums(() => _now([_trip, _cats]));
      await show(tester, sheet());
      await tester.tap(album('a-trip'));
      await tester.pump();
      await tester.tap(ack);
      await tester.pump();

      await tester.tap(album('a-cats'));
      await tester.pump();

      expect(enabled(tester, confirm), isFalse);
      expect(tester.widget<CheckboxListTile>(ack).value, isFalse);
    });
  });

  group('an account switch', () {
    testWidgets('a_delayed_album_list_for_the_old_account_is_ignored', (
      tester,
    ) async {
      final slow = Completer<List<AlbumListing>>();
      albums['anna'] = _Albums(() => slow.future);
      await show(tester, sheet(accounts: const [_anna, _ben]));

      await tester.tap(account('ben'));
      await tester.pump();
      expect(album('a-cats'), findsOneWidget);
      slow.complete([_trip]);
      await tester.pump();

      expect(album('a-trip'), findsNothing);
      expect(album('a-cats'), findsOneWidget);
    });

    testWidgets('the_old_accounts_albums_leave_while_the_new_list_loads', (
      tester,
    ) async {
      albums['ben'] = _Albums(() => Completer<List<AlbumListing>>().future);
      await show(tester, sheet(accounts: const [_anna, _ben]));
      expect(album('a-trip'), findsOneWidget);

      await tester.tap(account('ben'));
      await tester.pump();

      expect(album('a-trip'), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
    });

    testWidgets('an_old_list_never_fills_a_list_still_loading', (tester) async {
      final slowAnna = Completer<List<AlbumListing>>();
      final slowBen = Completer<List<AlbumListing>>();
      albums['anna'] = _Albums(() => slowAnna.future);
      albums['ben'] = _Albums(() => slowBen.future);
      await show(tester, sheet(accounts: const [_anna, _ben]));

      await tester.tap(account('ben'));
      await tester.pump();
      slowAnna.complete([_trip]);
      await tester.pump();
      expect(album('a-trip'), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);

      slowBen.complete([_cats]);
      await tester.pump();
      expect(album('a-cats'), findsOneWidget);
      await tester.tap(album('a-cats'));
      await tester.pump();
      await tester.tap(ack);
      await tester.pump();
      await tester.tap(confirm);
      expect(confirmed.single.destination.albumId, 'a-cats');
    });

    testWidgets('a_late_answer_after_the_sheet_closed_does_nothing', (
      tester,
    ) async {
      final slow = Completer<List<AlbumListing>>();
      albums['anna'] = _Albums(() => slow.future);
      await show(tester, sheet());

      await tester.pumpWidget(const SizedBox());
      slow.complete([_trip]);
      await tester.pump();

      expect(tester.takeException(), isNull);
    });

    testWidgets('the_acknowledgement_and_the_mobile_data_opt_in_reset', (
      tester,
    ) async {
      await show(
        tester,
        sheet(accounts: const [_anna, _ben], networkAllowed: false),
      );
      await tester.tap(album('a-trip'));
      await tester.pump();
      await tester.tap(ack);
      await tester.tap(cellular);
      await tester.pump();
      expect(enabled(tester, confirm), isTrue);

      await tester.tap(account('ben'));
      await tester.pump();

      expect(ack, findsNothing);
      expect(tester.widget<SwitchListTile>(cellular).value, isFalse);
      await tester.tap(confirm);
      final result = confirmed.single;
      expect(result.destination, isA<PrivateDestination>());
      expect(result.ack, isNull);
      expect(result.cellular, isFalse);
    });

    testWidgets('going_back_to_the_first_account_resets_it_too', (
      tester,
    ) async {
      await show(tester, sheet(accounts: const [_anna, _ben]));
      await tester.tap(album('a-trip'));
      await tester.pump();
      await tester.tap(ack);
      await tester.tap(account('ben'));
      await tester.pump();
      await tester.tap(account('anna'));
      await tester.pump();

      expect(ack, findsNothing);
      await tester.tap(album('a-trip'));
      await tester.pump();
      expect(tester.widget<CheckboxListTile>(ack).value, isFalse);
      expect(enabled(tester, confirm), isFalse);
    });
  });

  group('one outcome', () {
    testWidgets('a_double_tap_on_confirm_confirms_once', (tester) async {
      await show(tester, sheet());
      await tester.tap(confirm);
      await tester.tap(confirm, warnIfMissed: false);
      await tester.pump();

      expect((confirmed.length, dismissed), (1, 0));
    });

    testWidgets('dismiss_then_confirm_is_only_a_dismissal', (tester) async {
      await show(tester, sheet());
      await tester.tap(dismiss);
      await tester.tap(confirm, warnIfMissed: false);
      await tester.pump();

      expect((confirmed.length, dismissed), (0, 1));
    });

    testWidgets('confirm_then_dismiss_is_only_a_confirmation', (tester) async {
      await show(tester, sheet());
      await tester.tap(confirm);
      await tester.tap(dismiss, warnIfMissed: false);
      await tester.pump();

      expect((confirmed.length, dismissed), (1, 0));
    });

    testWidgets('a_rebuild_does_not_reopen_the_outcome', (tester) async {
      const key = GlobalObjectKey('sheet');
      await show(tester, sheet(key: key));
      await tester.tap(confirm);
      await tester.pumpWidget(sheet(key: key));
      await tester.tap(confirm, warnIfMissed: false);
      await tester.tap(dismiss, warnIfMissed: false);
      await tester.pump();

      expect((confirmed.length, dismissed), (1, 0));
    });

    testWidgets('closing_the_route_dismisses_once_and_not_after_a_confirm', (
      tester,
    ) async {
      await show(
        tester,
        MaterialApp(
          theme: StubeTheme.light(),
          home: Builder(
            builder: (context) => Scaffold(
              body: TextButton(
                key: const ValueKey('open'),
                onPressed: () => showModalBottomSheet<void>(
                  context: context,
                  builder: (_) => ShareConfirmationSheet(
                    accounts: const [_anna],
                    albumsFor: (a) => albums[a.id]!,
                    items: [_item('a.jpg')],
                    networkAllowed: true,
                    onConfirm: (c) {
                      confirmed.add(c);
                      Navigator.of(context).pop();
                    },
                    onDismiss: () => dismissed++,
                  ),
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );

      await tester.tap(find.byKey(const ValueKey('open')));
      await tester.pumpAndSettle();
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expect((confirmed.length, dismissed), (0, 1));

      await tester.tap(find.byKey(const ValueKey('open')));
      await tester.pumpAndSettle();
      await tester.tap(confirm);
      await tester.pumpAndSettle();
      expect((confirmed.length, dismissed), (1, 1));
    });
  });
}
