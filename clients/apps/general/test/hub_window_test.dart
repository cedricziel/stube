import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/household_search_page.dart';
import 'package:general/modules/hosted_module_page.dart';
import 'package:general/modules_index.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart' show settle;
import 'support/hub_window.dart';

void main() {
  late HubWindow hub;
  setUp(() => (hub = HubWindow()).setUp());
  tearDown(() => hub.tearDown());

  final bar = find.byType(AppBar);
  final rail = find.byType(NavigationRail);
  Finder inBar(Finder matching) => find.descendant(of: bar, matching: matching);

  for (final (dark, language, names, search) in [
    (
      false,
      StubeLanguage.german,
      {
        'files': 'Dateien',
        'photos': 'Fotos',
        'music': 'Musik',
        'notes': 'Notizen',
        'tasks': 'Aufgaben',
        'settings': 'Einstellungen',
      },
      'Im Haushalt suchen',
    ),
    (
      true,
      StubeLanguage.english,
      {
        'files': 'Files',
        'photos': 'Photos',
        'music': 'Music',
        'notes': 'Notes',
        'tasks': 'Tasks',
        'settings': 'Settings',
      },
      'Search household',
    ),
  ]) {
    group(language.name, () {
      testWidgets('a_wide_window_keeps_the_rail_and_names_each_page', (
        tester,
      ) async {
        await hub.open(tester, dark: dark, language: language);
        final place = tester.getRect(rail);
        expect(place.top, 0);
        expect(place.bottom, macSize.height);

        for (final MapEntry(key: id, value: name) in names.entries) {
          await hub.show(tester, id);
          expect(tester.getRect(rail), place, reason: id);
          expect(inBar(find.text(name)), findsOneWidget, reason: id);
        }
      });

      testWidgets('a_page_that_names_itself_is_not_named_twice', (
        tester,
      ) async {
        await hub.open(tester, dark: dark, language: language);
        // The page of Contacts has its name as a heading.
        await hub.show(tester, 'contacts');
        expect(bar, findsNothing);

        // Calendar has no page here, so its name stands above the way to the browser.
        await hub.show(tester, 'calendar');
        expect(inBar(find.byType(Text)), findsNothing);
      });

      testWidgets('one_search_per_page_in_a_wide_window', (tester) async {
        await hub.open(tester, dark: dark, language: language);
        for (final id in ['files', 'notes', 'music', 'contacts', 'photos']) {
          await hub.show(tester, id);
          expect(find.byTooltip(search), findsNothing, reason: id);
        }
        for (final id in ['calendar', 'tasks']) {
          await hub.show(tester, id);
          expect(find.byTooltip(search), findsOneWidget, reason: id);
        }
        await hub.show(tester, 'settings');
        expect(find.byTooltip(search), findsNothing);
        await tester.tap(find.text(search));
        await tester.pumpAndSettle();
        expect(find.byType(HouseholdSearchPage), findsOneWidget);
      });

      testWidgets('a_phone_keeps_its_bars', (tester) async {
        await hub.open(tester, size: phoneSize, dark: dark, language: language);
        for (final id in names.keys) {
          await hub.show(tester, id);
          // The Photos tab's one search is the Library's own, for photos.
          expect(
            find.byTooltip(search),
            id == 'photos' ? findsNothing : findsOneWidget,
            reason: id,
          );
          expect(
            inBar(find.byType(Text)),
            id == 'settings' ? findsOneWidget : findsNothing,
            reason: id,
          );
        }
      });
    });
  }

  testWidgets('the_bar_follows_an_app_whose_page_comes_and_goes', (
    tester,
  ) async {
    await hub.open(tester);
    await hub.show(tester, 'music');
    final mount = tester
        .widget<HostedModulePage>(find.byType(HostedModulePage))
        .mount;
    final search = find.byTooltip('Search household');
    Future<void> restart({required bool withPage}) async {
      hub.offersPage('music', offers: withPage);
      unawaited(mount.restart());
      await settle(tester);
      expect(mount.opensInBrowser, !withPage);
    }

    for (var round = 0; round < 2; round++) {
      expect(inBar(find.text('Music')), findsOneWidget);
      expect(search, findsNothing);

      await restart(withPage: false);
      expect(inBar(find.byType(Text)), findsNothing);
      expect(search, findsOneWidget);

      await restart(withPage: true);
    }
  });

  testWidgets('a_web_page_stays_when_the_window_changes', (tester) async {
    await hub.open(tester);
    await hub.show(tester, 'files');
    final page = find.byKey(const ValueKey('fake-webview'));
    final before = tester.element(page);
    final made = hub.platform.controllers.length;
    for (final size in [phoneSize, macSize]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      expect(tester.element(page), same(before));
    }
    expect(hub.platform.controllers, hasLength(made));
  });

  /// The part of the window beside the rail, and the readable column in its middle.
  Rect page(WidgetTester tester) => Rect.fromLTRB(
    tester.getRect(rail).right + 1,
    0,
    macSize.width,
    macSize.height,
  );
  Rect column(WidgetTester tester) => Rect.fromCenter(
    center: page(tester).center,
    width: 720,
    height: macSize.height,
  );
  Finder labelled(Type button, String words) =>
      find.ancestor(of: find.text(words), matching: find.byType(button));

  for (final (dark, language, words) in [
    (
      false,
      StubeLanguage.german,
      (
        add: 'Hinzufügen',
        newList: 'Neue Liste',
        editList: 'Liste bearbeiten',
        reload: 'Neu laden',
        again: 'Noch einmal versuchen',
        browser: 'Im Browser öffnen',
        signOut: 'Abmelden',
        greeting: 'Guten Morgen, Alex',
        apps: 'Apps',
        search: 'Im Haushalt suchen',
      ),
    ),
    (
      true,
      StubeLanguage.english,
      (
        add: 'Add',
        newList: 'New list',
        editList: 'Edit list',
        reload: 'Refresh',
        again: 'Try again',
        browser: 'Open in browser',
        signOut: 'Sign out',
        greeting: 'Good morning, Alex',
        apps: 'Modules',
        search: 'Search household',
      ),
    ),
  ]) {
    group('${language.name} pages', () {
      testWidgets('home_is_in_the_middle', (tester) async {
        await hub.open(tester, dark: dark, language: language);
        expect(
          tester.getTopLeft(find.text(words.greeting)).dx,
          moreOrLessEquals(column(tester).left, epsilon: 1),
        );
      });

      testWidgets('tasks_has_a_readable_width', (tester) async {
        await hub.open(tester, dark: dark, language: language);
        await hub.show(tester, 'tasks');
        final middle = column(tester);
        final field = tester.getRect(find.byType(TextField));
        expect(field.left, moreOrLessEquals(middle.left, epsilon: 1));
        expect(field.right, moreOrLessEquals(middle.right, epsilon: 1));

        final add = tester.getRect(labelled(FilledButton, words.add));
        expect(add.width, lessThan(200));
        expect(add.left, field.left);
        final actions = [
          for (final word in [words.newList, words.editList, words.reload])
            tester.getRect(labelled(TextButton, word)),
        ];
        expect(actions[1].left - actions[0].right, lessThan(24));
        expect(actions[2].left - actions[1].right, lessThan(24));

        // The wheel works beside the column too.
        expect(tester.getRect(find.byType(ListView)).width, page(tester).width);
      });

      for (final size in [phoneSize, macSize]) {
        testWidgets(
          'search_and_apps_have_a_readable_width_at_${size.width.round()}',
          (tester) async {
            await hub.open(tester, size: size, dark: dark, language: language);
            // Both are pages above the whole window.
            void readable(Type page) {
              final list = find.descendant(
                of: find.byType(page),
                matching: find.byType(ListView),
              );
              final width = tester.getSize(list).width;
              expect(width, size.width, reason: 'the wheel works beside it');
              final field = tester.getRect(
                find.descendant(of: list, matching: find.byType(TextField)),
              );
              expect(field.width, lessThanOrEqualTo(720));
              expect(field.width, greaterThan(size == macSize ? 680 : 320));
              expect(
                field.center.dx,
                moreOrLessEquals(size.width / 2, epsilon: 1),
              );
            }

            await hub.show(tester, 'settings');
            await tester.tap(find.text(words.apps));
            await tester.pumpAndSettle();
            readable(ModulesIndex);
            Navigator.of(tester.element(find.byType(ModulesIndex))).pop();
            await tester.pumpAndSettle();

            await hub.show(tester, 'tasks');
            await tester.tap(find.byTooltip(words.search));
            await tester.pumpAndSettle();
            readable(HouseholdSearchPage);
          },
        );
      }

      testWidgets('a_status_page_has_buttons_of_their_own_width', (
        tester,
      ) async {
        hub.refusesPages = true;
        await hub.open(tester, dark: dark, language: language);
        await hub.show(tester, 'files');
        for (final button in [
          labelled(FilledButton, words.again),
          labelled(TextButton, words.browser),
        ]) {
          final place = tester.getRect(button);
          expect(place.width, lessThan(240));
          expect(place.height, greaterThanOrEqualTo(48));
          expect(
            place.center.dx,
            moreOrLessEquals(page(tester).center.dx, epsilon: 1),
          );
        }
      });

      testWidgets('an_app_for_the_browser_has_a_button_of_its_own_width', (
        tester,
      ) async {
        await hub.open(tester, dark: dark, language: language);
        await hub.show(tester, 'calendar');
        final open = tester.getRect(labelled(FilledButton, words.browser));
        expect(open.width, lessThan(240));
      });

      for (final size in [phoneSize, macSize]) {
        testWidgets(
          'settings_rows_line_up_at_${size.width.round()}',
          (tester) => onMac(() async {
            await hub.open(tester, size: size, dark: dark, language: language);
            await hub.show(tester, 'settings');
            final rows = tester.widgetList<ListTile>(
              find.byType(ListTile, skipOffstage: false),
            );
            expect(rows, hasLength(11));
            final starts = {
              for (final row in rows)
                tester.getTopLeft(find.byWidget(row.title!)).dx,
            };
            expect(starts, hasLength(1), reason: 'every title starts there');
            final icons = [
              for (final row in rows) (row.leading! as StubeIcon).name,
            ];
            expect(icons.toSet(), hasLength(rows.length));

            final last = find.byType(StubeLicensesTile);
            await tester.drag(
              find
                  .ancestor(
                    of: find.byType(ListTile).first,
                    matching: find.byType(SingleChildScrollView),
                  )
                  .first,
              const Offset(0, -3000),
            );
            await tester.pumpAndSettle();
            expect(last.hitTestable(), findsOneWidget);
            expect(
              tester.getRect(last).bottom,
              lessThanOrEqualTo(
                tester.getRect(labelled(OutlinedButton, words.signOut)).top,
              ),
            );
          }),
        );
      }

      testWidgets('only_the_word_backups_is_a_heading', (tester) async {
        await hub.open(tester, dark: dark, language: language);
        await hub.show(tester, 'settings');
        final heading = tester.getSemantics(find.text('Backups'));
        expect(heading.label, 'Backups');
        expect(heading.flagsCollection.isHeader, isTrue);
        // The hour depends on the time zone of the computer.
        final status = tester.getSemantics(
          find.textContaining(RegExp(r'\d:\d\d')).first,
        );
        expect(status.flagsCollection.isHeader, isFalse);
      });

      testWidgets('a_phone_keeps_its_wide_buttons', (tester) async {
        hub.refusesPages = true;
        await hub.open(tester, size: phoneSize, dark: dark, language: language);
        await hub.show(tester, 'tasks');
        expect(
          tester.getSize(labelled(FilledButton, words.add)).width,
          phoneSize.width - 32,
        );
        await hub.show(tester, 'files');
        expect(
          tester.getSize(labelled(FilledButton, words.again)).width,
          phoneSize.width - 48,
        );
      });
    });
  }
}
