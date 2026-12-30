import 'dart:async';
import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_mobile_data.dart';
import 'package:photos/import/remote_access.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_sheet.dart';
import 'package:photos/texts/share_words_de.dart';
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

ShareAccount _acct(
  String account, {
  String server = 'https://s1.example',
  String household = 'h1',
  String? label,
  String serverName = 'photos.example',
  String householdName = 'Home',
}) => ShareAccount(
  identity: ShareIdentity(
    scope: AccountScope(server: server, account: account),
    household: household,
  ),
  label: label ?? account,
  serverName: serverName,
  householdName: householdName,
);

const _anna = ShareAccount(
  identity: ShareIdentity(
    scope: AccountScope(server: 'https://s1.example', account: 'anna'),
    household: 'h1',
  ),
  label: 'Anna',
  serverName: 'photos.example',
  householdName: 'Home',
);
const _ben = ShareAccount(
  identity: ShareIdentity(
    scope: AccountScope(server: 'https://s1.example', account: 'ben'),
    household: 'h1',
  ),
  label: 'Ben',
  serverName: 'other.example',
  householdName: 'Work',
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
  late Map<ShareIdentity, _Albums> albums;

  setUp(() {
    confirmed = [];
    dismissed = 0;
    albums = {
      _anna.identity: _Albums(() => _now([_trip])),
      _ben.identity: _Albums(() => _now([_cats])),
    };
  });

  Widget sheet({
    List<ShareAccount> accounts = const [_anna],
    List<ShareItem>? items,
    List<String> leftOut = const [],
    List<String> unreadable = const [],
    List<String> tooSlow = const [],
    List<String> noSpace = const [],
    List<String> overSize = const [],
    int overCap = 0,
    bool networkAllowed = true,
    FutureOr<void> Function()? onDismiss,
    ShareIdentity? initial,
    bool busy = false,
    ShareProblem? problem,
    Key? key,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: ShareConfirmationSheet(
        key: key,
        accounts: accounts,
        albumsFor: (account) => albums[account.identity]!,
        items: items ?? [_item('a.jpg'), _item('b.jpg'), _item('c.mp4')],
        leftOut: leftOut,
        unreadable: unreadable,
        tooSlow: tooSlow,
        noSpace: noSpace,
        overSize: overSize,
        overCap: overCap,
        networkAllowed: networkAllowed,
        initial: initial,
        busy: busy,
        problem: problem,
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

  // The sign-in state says what to do and makes no claim about local copies,
  // their deletion or any request.
  void expectSignInOnly() {
    expect(find.text('Sign in to Stube Photos first.'), findsOneWidget);
    expect(
      find.textContaining(RegExp('copied|sent|deleted', caseSensitive: false)),
      findsNothing,
    );
  }

  final confirm = find.byKey(const ValueKey('share-confirm'));
  final dismiss = find.byKey(const ValueKey('share-dismiss'));
  final ack = find.byKey(const ValueKey('share-ack'));
  final cellular = find.byKey(const ValueKey('share-cellular'));
  Finder album(String id) => find.byKey(ValueKey('share-album-$id'));
  Finder account(ShareAccount a) => find.byKey(ValueKey(a.identity));
  bool enabled(WidgetTester tester, Finder button) =>
      tester.widget<ButtonStyleButton>(button).onPressed != null;

  group('the sheet', () {
    testWidgets('sheet_names_account_server_and_household', (tester) async {
      await show(tester, sheet());

      expect(find.text('Anna'), findsOneWidget);
      expect(find.textContaining('photos.example'), findsOneWidget);
      expect(find.textContaining('Home'), findsOneWidget);
      expect(find.text('photos.example · Household Home'), findsOneWidget);
      final named = tester.getBottomLeft(find.text('Anna')).dy;
      expect(named, lessThan(tester.getTopLeft(confirm).dy));
      expect(find.byType(StubeSheet), findsOneWidget);
      expect(find.textContaining('3 items, '), findsOneWidget);
    });

    testWidgets('sheet_without_a_household_name_says_current_household', (
      tester,
    ) async {
      const unnamed = ShareAccount(
        identity: ShareIdentity(
          scope: AccountScope(server: 'https://s1.example', account: 'anna'),
          household: 'h1',
        ),
        label: 'Anna',
        serverName: 'photos.example',
        householdName: null,
      );
      await show(tester, sheet(accounts: const [unnamed]));

      expect(find.text('photos.example · Current household'), findsOneWidget);
      expect(find.textContaining('Household Current'), findsNothing);
    });

    testWidgets('second_account_selects_its_own_album_list', (tester) async {
      await show(tester, sheet(accounts: const [_anna, _ben]));
      expect(album('a-trip'), findsOneWidget);

      await tester.tap(account(_ben));
      await tester.pump();

      expect(albums[_ben.identity]!.calls, 1);
      expect(album('a-cats'), findsOneWidget);
      expect(album('a-trip'), findsNothing);
      await tester.tap(album('a-cats'));
      await tester.pump();
      await tester.tap(ack);
      await tester.pump();
      await tester.tap(confirm);
      expect(confirmed.single.identity, _ben.identity);
      expect(confirmed.single.destination.albumId, 'a-cats');
    });

    testWidgets('sheet_with_no_account_says_sign_in_and_stages_nothing', (
      tester,
    ) async {
      await show(tester, sheet(accounts: const [], items: const []));

      expectSignInOnly();
      expect(confirm, findsNothing);
      expect(find.byType(StubeProgressRow), findsNothing);
      expect(albums[_anna.identity]!.calls + albums[_ben.identity]!.calls, 0);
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
      expect(
        albums[_anna.identity]!.calls,
        1,
        reason: 'only the list read, no add',
      );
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

    testWidgets('items_over_the_cap_are_counted_before_add_in_singular', (
      tester,
    ) async {
      await show(tester, sheet(items: [_item('a.jpg')], overCap: 1));

      expect(
        find.text(
          '1 more item is over the limit for one share and was left out.',
        ),
        findsOneWidget,
      );
      expect(enabled(tester, confirm), isTrue);
    });

    testWidgets('items_over_the_cap_are_counted_before_add_in_plural', (
      tester,
    ) async {
      await show(tester, sheet(items: [_item('a.jpg')], overCap: 7));

      expect(
        find.text(
          '7 more items are over the limit for one share and were left out.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('no_items_over_the_cap_shows_no_notice', (tester) async {
      await show(tester, sheet(items: [_item('a.jpg')]));

      expect(find.textContaining('over the limit'), findsNothing);
    });

    testWidgets(
      'the_cap_count_and_the_unsupported_names_are_separate_notices',
      (tester) async {
        await show(
          tester,
          sheet(
            items: [_item('a.jpg')],
            leftOut: const ['notes.txt'],
            overCap: 2,
          ),
        );

        expect(
          find.text(
            '1 item is not a photo or video and was left out: notes.txt',
          ),
          findsOneWidget,
        );
        expect(
          find.text(
            '2 more items are over the limit for one share and were left out.',
          ),
          findsOneWidget,
        );
      },
    );

    testWidgets('the_notices_of_what_was_left_out_come_before_a_long_list', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(800, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        sheet(
          items: [for (var i = 0; i < 100; i++) _item('p$i.jpg')],
          leftOut: const ['x.pdf'],
          unreadable: const ['broken.jpg'],
          noSpace: const ['huge.mov'],
          overSize: const ['big.mov'],
          overCap: 5,
        ),
      );
      await tester.pump();

      final first = tester.getTopLeft(find.text('Add to')).dy;
      for (final text in [
        '5 more items are over the limit for one share and were left out.',
        '1 item could not be read and was left out: broken.jpg',
        'Not enough space on this phone for 1 item: huge.mov',
        '1 item is over the size limit for one share and was left out: big.mov',
        '1 item is not a photo or video and was left out: x.pdf',
      ]) {
        final at = tester.getTopLeft(find.text(text)).dy;
        expect(at, lessThan(first), reason: '$text comes before the list');
        expect(
          at,
          lessThan(900),
          reason: '$text is on screen with no scrolling',
        );
      }
    });

    testWidgets('items_a_provider_was_too_slow_for_say_so_before_the_list', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(800, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        sheet(
          items: [for (var i = 0; i < 100; i++) _item('p$i.jpg')],
          tooSlow: const ['cloud.mov', 'Unnamed item'],
        ),
      );
      await tester.pump();

      final notice = find.text(
        '2 items took too long to open and were left out: cloud.mov, Unnamed item',
      );
      expect(notice, findsOneWidget);
      expect(
        tester.getTopLeft(notice).dy,
        lessThan(tester.getTopLeft(find.text('Add to')).dy),
      );
      await tester.pumpWidget(sheet(tooSlow: const ['cloud.mov']));
      await tester.pump();
      expect(
        find.text('1 item took too long to open and was left out: cloud.mov'),
        findsOneWidget,
      );
    });

    testWidgets('a_long_list_of_names_is_cut_after_five', (tester) async {
      await show(
        tester,
        sheet(
          items: [_item('a.jpg')],
          unreadable: [for (var i = 1; i <= 8; i++) 'n$i.jpg'],
        ),
      );

      expect(
        find.text(
          '8 items could not be read and were left out: '
          'n1.jpg, n2.jpg, n3.jpg, n4.jpg, n5.jpg and 3 more',
        ),
        findsOneWidget,
      );
    });

    testWidgets('items_that_could_not_be_staged_are_said_apart', (
      tester,
    ) async {
      await show(
        tester,
        sheet(
          items: [_item('a.jpg')],
          unreadable: const ['broken.jpg'],
          noSpace: const ['huge.mov', 'long.mov'],
          overSize: const ['big.mov'],
        ),
      );

      expect(
        find.text('1 item could not be read and was left out: broken.jpg'),
        findsOneWidget,
      );
      expect(
        find.text(
          'Not enough space on this phone for 2 items: huge.mov, long.mov',
        ),
        findsOneWidget,
      );
      expect(
        find.text(
          '1 item is over the size limit for one share and was left out: big.mov',
        ),
        findsOneWidget,
      );
    });

    testWidgets('mixed_share_names_the_items_left_out', (tester) async {
      await show(
        tester,
        sheet(
          items: [_item('a.jpg'), _item('b.jpg')],
          leftOut: const ['notes.txt'],
        ),
      );

      expect(
        find.text('1 item is not a photo or video and was left out: notes.txt'),
        findsOneWidget,
      );
    });

    testWidgets('the_sheet_says_a_size_the_way_the_mobile_data_button_does', (
      tester,
    ) async {
      // 274.6 KiB: the number the sheet used to show where the button said 281 kB.
      await show(tester, sheet(items: [_item('a.jpg', size: 281190)]));

      expect(find.text('1 item, 281 kB'), findsOneWidget);
      expect(
        MobileDataWords.button(
          const ImportProgress(
            batchId: 'b',
            phase: ImportPhase.paused,
            total: 1,
            settled: 0,
            bytesTotal: 281190,
          ),
        ),
        'Use mobile data for this share (281 kB)',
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

      expect(find.text('2 items, 3.2 GB'), findsOneWidget);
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

      expect(find.textContaining('3 items, '), findsOneWidget);
      expect(cellular, findsNothing);
      await tester.tap(confirm);
      expect(confirmed.single.cellular, isFalse);
    });
  });

  group('how a choice reads', () {
    testWidgets('the_chosen_place_has_a_check_mark', (tester) async {
      await show(tester, sheet());
      Finder check(Finder row) => find.descendant(
        of: row,
        matching: find.byKey(const ValueKey('share-chosen')),
      );
      final library = find.byKey(const ValueKey('share-private'));
      expect(check(library), findsOneWidget);
      expect(check(album('a-trip')), findsNothing);

      await tester.tap(album('a-trip'));
      await tester.pumpAndSettle();
      expect(check(library), findsNothing);
      expect(check(album('a-trip')), findsOneWidget);
    });

    testWidgets('the_name_of_a_choice_is_bold_and_its_note_is_not', (
      tester,
    ) async {
      await show(tester, sheet());
      FontWeight weight(String words) => tester
          .renderObject<RenderParagraph>(find.text(words))
          .text
          .style!
          .fontWeight!;
      expect(
        weight('Library only').value,
        greaterThan(weight('Added to your library, in no album.').value),
      );
    });
  });

  group('in German', () {
    // The app has the scope above its navigator; the sheet marks itself.
    Widget german(StubeLanguage language, Widget child) =>
        StubeLanguageScope(language: language, child: child);

    testWidgets('a_size_is_written_with_a_comma', (tester) async {
      await show(
        tester,
        german(
          StubeLanguage.german,
          sheet(items: [_item('a.jpg', size: 57700000)]),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('1 Objekt, 57,7 MB'), findsOneWidget);
    });

    test('what_was_left_out_reads_as_german', () {
      const du = GermanShareWords(formal: false);
      expect(
        du.overSize(1, 'a.mov'),
        '1 Objekt ist zu groß, um es auf einmal zu teilen, und wurde '
        'ausgelassen: a.mov',
      );
      expect(
        du.overSize(2, 'a.mov, b.mov'),
        '2 Objekte sind zu groß, um sie auf einmal zu teilen, und wurden '
        'ausgelassen: a.mov, b.mov',
      );
      expect(
        du.overCap(1),
        '1 weiteres Objekt wurde ausgelassen, weil es für ein Mal zu viele sind.',
      );
      expect(
        du.overCap(3),
        '3 weitere Objekte wurden ausgelassen, weil es für ein Mal zu viele sind.',
      );
      expect(
        du.refusal(Ineligible.choiceStale),
        contains('Wähle dieses Konto'),
      );
      expect(
        const GermanShareWords(formal: true).refusal(Ineligible.choiceStale),
        contains('Wählen Sie dieses Konto'),
      );
    });

    for (final (language, ask) in [
      (StubeLanguage.german, 'Wähle'),
      (StubeLanguage.germanFormal, 'Wählen Sie'),
    ]) {
      testWidgets('the_sheet_has_no_english_left ${language.tag}', (
        tester,
      ) async {
        tester.view.physicalSize = const Size(800, 2400);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          german(
            language,
            sheet(
              items: [_item('a.jpg'), _item('b.jpg')],
              leftOut: const ['notes.txt'],
              unreadable: const ['x.jpg'],
              tooSlow: const ['y.mov', 'z.mov'],
              noSpace: const ['big.mov'],
              overSize: const ['huge.mov'],
              overCap: 2,
              networkAllowed: false,
            ),
          ),
        );
        await tester.pumpAndSettle();
        await tester.tap(album('a-trip'));
        await tester.pumpAndSettle();

        expect(find.text('Zu Stube Photos hinzufügen'), findsOneWidget);
        expect(find.text('Hinzufügen zu'), findsOneWidget);
        expect(find.text('Nur in die Mediathek'), findsOneWidget);
        expect(find.text('2 Objekte, 20 B'), findsOneWidget);
        expect(find.text('Hinzufügen'), findsOneWidget);
        expect(find.text('Abbrechen'), findsOneWidget);
        final words = tester
            .widgetList<Text>(find.byType(Text))
            .map((text) => text.data ?? '')
            .join('\n');
        expect(
          words,
          isNot(
            matches(
              RegExp(
                r'\b(Add|Cancel|album|item|items|left out|library|Household|'
                r'mobile data|I understand|shared)\b',
              ),
            ),
          ),
          reason: words,
        );
      });

      testWidgets('fits_a_small_phone_at_large_text ${language.tag}', (
        tester,
      ) async {
        tester.view.physicalSize = const Size(320, 700);
        tester.view.devicePixelRatio = 1;
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await tester.pumpWidget(german(language, sheet()));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        await tester.tap(confirm);
        expect(confirmed, hasLength(1));
      });

      testWidgets('asks_for_the_account ${language.tag}', (tester) async {
        await show(
          tester,
          german(language, sheet(accounts: const [_anna, _ben])),
        );
        await show(tester, german(language, sheet(accounts: const [_ben])));
        expect(find.textContaining(ask), findsOneWidget);
      });
    }
  });

  group('what is shared', () {
    const mib = 1024 * 1024;

    testWidgets('the_items_are_one_line_with_their_count_and_size', (
      tester,
    ) async {
      await show(
        tester,
        sheet(
          items: [
            _item('a.jpg', size: mib),
            _item('b.jpg', size: mib),
          ],
        ),
      );
      expect(find.text('2 items, 2.1 MB'), findsOneWidget);
      expect(find.text('a.jpg'), findsNothing);
      expect(find.text('Ready'), findsNothing);
      expect(find.byType(StubeProgressRow), findsNothing);
      expect(find.byKey(const ValueKey('share-pictures')), findsNothing);
    });

    testWidgets('the_choice_of_where_to_add_comes_first', (tester) async {
      await show(tester, sheet(items: [_item('a.jpg')]));
      final where = tester.getTopLeft(find.text('Add to')).dy;
      expect(where, lessThan(tester.getTopLeft(find.text('Library only')).dy));
      expect(
        tester.getTopLeft(find.text('Trip')).dy,
        lessThan(tester.getTopLeft(find.text('1 item, 10 B')).dy),
      );
    });

    testWidgets('one_progress_bar_shows_while_something_is_still_copying', (
      tester,
    ) async {
      const partial = ShareItem(id: 'p', name: 'p.mp4', size: 10, copied: 4);
      await show(tester, sheet(items: [_item('a.jpg'), partial]));
      final row = tester.widget<StubeProgressRow>(
        find.byType(StubeProgressRow),
      );
      expect((row.label, row.done, row.total), ('Preparing', 14, 20));
      expect(find.text('p.mp4'), findsNothing);
    });

    testWidgets('a_strip_of_small_pictures_shows_where_there_are_any', (
      tester,
    ) async {
      final items = [
        ShareItem(
          id: 'a',
          name: 'a.jpg',
          size: 10,
          copied: 10,
          picture: File('/nowhere/a.jpg'),
        ),
        for (var i = 0; i < 8; i++) _item('v$i.mp4'),
      ];
      await show(tester, sheet(items: items));
      expect(find.byKey(const ValueKey('share-pictures')), findsOneWidget);
      expect(find.byType(Image), findsOneWidget);
      expect(find.text('+3'), findsOneWidget);
    });
  });

  group('staging and room', () {
    testWidgets('add_waits_until_every_item_is_staged', (tester) async {
      const partial = ShareItem(id: 'p', name: 'p.mp4', size: 10, copied: 4);
      await show(tester, sheet(items: [_item('a.jpg'), partial]));
      expect(enabled(tester, confirm), isFalse);
      await tester.tap(confirm, warnIfMissed: false);
      expect(confirmed, isEmpty);

      await tester.pumpWidget(sheet(items: [_item('a.jpg'), _item('p.mp4')]));
      await tester.pump();
      expect(enabled(tester, confirm), isTrue);
      await tester.tap(confirm);
      expect(confirmed.length, 1);
    });

    testWidgets(
      'add_and_cancel_stay_reachable_with_a_long_list_on_a_small_screen',
      (tester) async {
        tester.view.physicalSize = const Size(360, 480);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          sheet(items: [for (var i = 0; i < 40; i++) _item('IMG_$i.jpg')]),
        );
        await tester.pump();

        for (final button in [confirm, dismiss]) {
          expect(tester.getBottomLeft(button).dy, lessThanOrEqualTo(480));
          expect(tester.getTopLeft(button).dy, greaterThanOrEqualTo(0));
        }
        await tester.tap(confirm);
        expect(confirmed.length, 1);
      },
    );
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
      expect(result.identity, _anna.identity);
    });

    testWidgets('a denied list offers no album and still confirms', (
      tester,
    ) async {
      albums[_anna.identity] = _Albums(() => throw const RemoteAccessDenied());
      await show(tester, sheet());

      expect(album('a-trip'), findsNothing);
      expect(find.text("Albums can't be listed for this account."), findsOne);
      await tester.tap(confirm);
      expect(confirmed.single.destination, isA<PrivateDestination>());
    });

    testWidgets('an_unexpected_error_reads_as_unavailable_and_still_confirms', (
      tester,
    ) async {
      albums[_anna.identity] = _Albums(() => throw StateError('boom'));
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
      albums[_anna.identity] = _Albums(
        () => _now(const [_trip, AlbumListing(id: 'v', role: 'viewer')]),
      );
      await show(tester, sheet());

      expect(album('a-trip'), findsOneWidget);
      expect(album('v'), findsNothing);
    });

    testWidgets('choosing another album asks for the acknowledgement again', (
      tester,
    ) async {
      albums[_anna.identity] = _Albums(() => _now([_trip, _cats]));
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
      albums[_anna.identity] = _Albums(() => slow.future);
      await show(tester, sheet(accounts: const [_anna, _ben]));

      await tester.tap(account(_ben));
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
      albums[_ben.identity] = _Albums(
        () => Completer<List<AlbumListing>>().future,
      );
      await show(tester, sheet(accounts: const [_anna, _ben]));
      expect(album('a-trip'), findsOneWidget);

      await tester.tap(account(_ben));
      await tester.pump();

      expect(album('a-trip'), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
    });

    testWidgets('an_old_list_never_fills_a_list_still_loading', (tester) async {
      final slowAnna = Completer<List<AlbumListing>>();
      final slowBen = Completer<List<AlbumListing>>();
      albums[_anna.identity] = _Albums(() => slowAnna.future);
      albums[_ben.identity] = _Albums(() => slowBen.future);
      await show(tester, sheet(accounts: const [_anna, _ben]));

      await tester.tap(account(_ben));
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
      albums[_anna.identity] = _Albums(() => slow.future);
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

      await tester.tap(account(_ben));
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
      await tester.tap(account(_ben));
      await tester.pump();
      await tester.tap(account(_anna));
      await tester.pump();

      expect(ack, findsNothing);
      await tester.tap(album('a-trip'));
      await tester.pump();
      expect(tester.widget<CheckboxListTile>(ack).value, isFalse);
      expect(enabled(tester, confirm), isFalse);
    });
  });

  group('identity', () {
    // The same account id on another server, and the same account and server
    // in another household, are other destinations: labels never tell them apart.
    final onS1 = _acct('anna', label: 'Anna');
    final onS2 = _acct('anna', label: 'Anna', server: 'https://s2.example');
    final inH2 = _acct('anna', label: 'Anna', household: 'h2');

    for (final (name, other) in [
      ('the_same_account_id_on_two_servers', onS2),
      ('the_same_account_in_two_households', inH2),
    ]) {
      testWidgets('${name}_are_two_destinations', (tester) async {
        albums[onS1.identity] = _Albums(() => _now([_trip]));
        albums[other.identity] = _Albums(() => _now([_cats]));
        await show(tester, sheet(accounts: [onS1, other]));
        expect(album('a-trip'), findsOneWidget);

        await tester.tap(account(other));
        await tester.pump();

        expect(albums[other.identity]!.calls, 1);
        expect(album('a-cats'), findsOneWidget);
        expect(album('a-trip'), findsNothing);
        await tester.tap(album('a-cats'));
        await tester.pump();
        await tester.tap(ack);
        await tester.pump();
        await tester.tap(confirm);
        final id = confirmed.single.identity;
        expect(id, other.identity);
        expect(id, isNot(onS1.identity));
        expect(id.scope.server, other.identity.scope.server);
        expect(id.scope.account, 'anna');
        expect(id.household, other.identity.household);
      });

      testWidgets('${name}_reset_and_ignore_the_others_delayed_list', (
        tester,
      ) async {
        final slow = Completer<List<AlbumListing>>();
        albums[onS1.identity] = _Albums(() => slow.future);
        albums[other.identity] = _Albums(() => _now([_cats]));
        await show(
          tester,
          sheet(accounts: [other, onS1], networkAllowed: false),
        );
        await tester.tap(album('a-cats'));
        await tester.pump();
        await tester.tap(ack);
        await tester.tap(cellular);
        await tester.pump();

        await tester.tap(account(onS1));
        await tester.pump();
        expect(ack, findsNothing);
        expect(tester.widget<SwitchListTile>(cellular).value, isFalse);
        await tester.tap(account(other));
        await tester.pump();
        slow.complete([_trip]);
        await tester.pump();

        expect(album('a-trip'), findsNothing);
        expect(album('a-cats'), findsOneWidget);
        expect(enabled(tester, confirm), isTrue, reason: 'private again');
        expect(ack, findsNothing);
      });
    }

    testWidgets('the_first_selection_is_an_identity_not_a_label', (
      tester,
    ) async {
      albums[onS1.identity] = _Albums(() => _now([_trip]));
      albums[onS2.identity] = _Albums(() => _now([_cats]));
      await show(tester, sheet(accounts: [onS1, onS2], initial: onS2.identity));

      expect(albums[onS1.identity]!.calls, 0);
      expect(album('a-cats'), findsOneWidget);
      await tester.tap(confirm);
      expect(confirmed.single.identity, onS2.identity);
    });
  });

  group('accounts changing under an open sheet', () {
    final anna2 = _acct('anna', label: 'Anna', household: 'h2');

    Future<void> chosenAndAcknowledged(WidgetTester tester) async {
      await show(
        tester,
        sheet(accounts: const [_anna, _ben], networkAllowed: false),
      );
      await tester.tap(album('a-trip'));
      await tester.pump();
      await tester.tap(ack);
      await tester.tap(cellular);
      await tester.pump();
    }

    Future<void> chooseAgain(WidgetTester tester, ShareAccount a) async {
      await tester.tap(account(a));
      await tester.pump();
      expect(ack, findsNothing);
      expect(tester.widget<SwitchListTile>(cellular).value, isFalse);
      await tester.tap(confirm);
      expect(confirmed.single.identity, a.identity);
      expect(confirmed.single.destination, isA<PrivateDestination>());
      expect(confirmed.single.cellular, isFalse);
    }

    testWidgets('signing_out_removes_the_account_and_never_comes_back', (
      tester,
    ) async {
      await chosenAndAcknowledged(tester);

      // The items are still staged when the account goes away.
      await tester.pumpWidget(sheet(accounts: const [], networkAllowed: false));
      await tester.pump();
      expectSignInOnly();
      expect(confirm, findsNothing);
      expect(album('a-trip'), findsNothing);

      // The same account signing in again is a new choice, not the old one.
      await tester.pumpWidget(
        sheet(accounts: const [_anna, _ben], networkAllowed: false),
      );
      await tester.pump();
      expect(enabled(tester, confirm), isFalse);
      expect(album('a-trip'), findsNothing);
      expect(find.text('Choose the account to add these to.'), findsOne);
      expect(albums[_anna.identity]!.calls, 1, reason: 'no new read');
      await chooseAgain(tester, _anna);
    });

    testWidgets('a_replaced_account_is_not_silently_followed', (tester) async {
      await chosenAndAcknowledged(tester);

      await tester.pumpWidget(
        sheet(accounts: const [_ben], networkAllowed: false),
      );
      await tester.pump();

      expect(enabled(tester, confirm), isFalse);
      expect(album('a-trip'), findsNothing);
      expect(album('a-cats'), findsNothing);
      expect(albums[_ben.identity]!.calls, 0);
      await chooseAgain(tester, _ben);
    });

    testWidgets('a_household_change_for_the_same_account_asks_again', (
      tester,
    ) async {
      albums[anna2.identity] = _Albums(() => _now([_cats]));
      await chosenAndAcknowledged(tester);

      await tester.pumpWidget(
        sheet(accounts: [anna2, _ben], networkAllowed: false),
      );
      await tester.pump();

      expect(enabled(tester, confirm), isFalse);
      expect(album('a-trip'), findsNothing);
      expect(albums[anna2.identity]!.calls, 0);
      await chooseAgain(tester, anna2);
    });

    testWidgets('an_answer_that_arrives_after_the_update_is_dropped', (
      tester,
    ) async {
      final slow = Completer<List<AlbumListing>>();
      albums[_anna.identity] = _Albums(() => slow.future);
      await show(tester, sheet(accounts: const [_anna, _ben]));

      await tester.pumpWidget(sheet(accounts: const [_ben]));
      await tester.pump();
      slow.complete([_trip]);
      await tester.pump();

      expect(album('a-trip'), findsNothing);
      await tester.tap(account(_ben));
      await tester.pump();
      expect(album('a-cats'), findsOneWidget);
      expect(album('a-trip'), findsNothing);
    });

    testWidgets('a_progress_rebuild_keeps_the_choice_the_ack_and_mobile_data', (
      tester,
    ) async {
      const partial = ShareItem(id: 'p', name: 'p.mp4', size: 10, copied: 4);
      await show(
        tester,
        sheet(
          accounts: const [_anna, _ben],
          items: const [partial],
          networkAllowed: false,
        ),
      );
      await tester.tap(album('a-trip'));
      await tester.pump();
      await tester.tap(ack);
      await tester.tap(cellular);
      await tester.pump();
      expect(enabled(tester, confirm), isFalse);

      // More bytes staged, the accounts re-listed in another order.
      await tester.pumpWidget(
        sheet(
          accounts: const [_ben, _anna],
          items: [_item('p.mp4')],
          networkAllowed: false,
        ),
      );
      await tester.pump();

      expect(albums[_anna.identity]!.calls, 1, reason: 'not read again');
      expect(enabled(tester, confirm), isTrue);
      await tester.tap(confirm);
      final result = confirmed.single;
      expect(result.identity, _anna.identity);
      expect(result.destination.albumId, 'a-trip');
      expect(result.ack!.albumId, 'a-trip');
      expect(result.cellular, isTrue);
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
                    albumsFor: (a) => albums[a.identity]!,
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

  group('what the owner says about a decision', () {
    testWidgets('busy_shows_adding_and_keeps_add_closed', (tester) async {
      await show(tester, sheet(busy: true));

      expect(find.text('Adding'), findsOneWidget);
      expect(enabled(tester, confirm), isFalse);
    });

    testWidgets('a_new_problem_shows_its_words_and_frees_add_for_another_try', (
      tester,
    ) async {
      await show(tester, sheet());
      await tester.tap(album('a-trip'));
      await tester.pump();
      await tester.tap(ack);
      await tester.pump();
      await tester.tap(confirm);
      await tester.pump();
      expect(confirmed, hasLength(1));
      await tester.tap(confirm);
      await tester.pump();
      expect(
        confirmed,
        hasLength(1),
        reason: 'one Add until the owner answers',
      );

      await tester.pumpWidget(
        sheet(
          problem: const ShareProblem(
            'That choice can\'t be used.',
            revision: 1,
          ),
        ),
      );
      await tester.pump();

      expect(find.text('That choice can\'t be used.'), findsOneWidget);
      expect(enabled(tester, confirm), isTrue);
      expect(
        tester.widget<CheckboxListTile>(ack).value,
        isTrue,
        reason: 'what the person chose stays',
      );
      await tester.tap(confirm);
      await tester.pump();
      expect(confirmed, hasLength(2));
      expect(confirmed.last.destination.albumId, 'a-trip');
    });

    testWidgets('a_failure_frees_the_sheet_by_its_revision_not_by_the_object', (
      tester,
    ) async {
      await show(tester, sheet());
      await tester.tap(confirm);
      await tester.pump();
      expect(confirmed, hasLength(1));

      await tester.pumpWidget(sheet(problem: ShareProblem('x', revision: 1)));
      await tester.pump();
      await tester.tap(confirm);
      await tester.pump();
      expect(confirmed, hasLength(2));

      // Another object, the same failure: nothing is freed.
      await tester.pumpWidget(sheet(problem: ShareProblem('x', revision: 1)));
      await tester.pump();
      await tester.tap(confirm);
      await tester.pump();
      expect(confirmed, hasLength(2));

      // The same words, a new failure.
      await tester.pumpWidget(
        sheet(problem: const ShareProblem('x', revision: 2)),
      );
      await tester.pump();
      await tester.tap(confirm);
      await tester.pump();
      expect(confirmed, hasLength(3));
    });

    testWidgets(
      'a_problem_that_ends_the_share_keeps_add_closed_and_cancel_open',
      (tester) async {
        await show(tester, sheet());
        await tester.tap(confirm);
        await tester.pump();

        await tester.pumpWidget(
          sheet(
            problem: const ShareProblem('Gone.', retry: false, revision: 1),
          ),
        );
        await tester.pump();

        expect(find.text('Gone.'), findsOneWidget);
        expect(enabled(tester, confirm), isFalse);
        await tester.tap(dismiss);
        await tester.pump();
        expect(dismissed, 1);
      },
    );

    testWidgets('the_words_are_read_out_and_fit_at_twice_the_text_size', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await show(
        tester,
        sheet(problem: const ShareProblem('Check it.', revision: 1)),
      );
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pump();

      expect(tester.takeException(), isNull);
      expect(
        tester
            .getSemantics(find.text('Check it.'))
            .flagsCollection
            .isLiveRegion,
        isTrue,
      );
      handle.dispose();
    });
  });
}
