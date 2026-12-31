import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/household_search_page.dart';
import 'package:general/modules/hosted_module_page.dart';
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
          expect(find.byTooltip(search), findsOneWidget, reason: id);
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
}
