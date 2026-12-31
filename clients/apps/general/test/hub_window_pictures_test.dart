// Opt-in pictures of Hub's pages on a phone and in a wide window:
// HUB_WINDOW_EXPORT_DIR=/tmp/hub flutter test test/hub_window_pictures_test.dart
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/hub_window.dart';

void main() {
  late HubWindow hub;
  setUp(() => (hub = HubWindow()).setUp());
  tearDown(() => hub.tearDown());

  for (final size in [phoneSize, macSize]) {
    for (final (dark, language) in [
      (false, StubeLanguage.german),
      (true, StubeLanguage.english),
    ]) {
      final name =
          '${size.width.round()}-${dark ? 'evening' : 'day'}-${language.tag}';
      testWidgets(
        'pictures $name',
        (tester) => onMac(() async {
          await hub.open(tester, size: size, dark: dark, language: language);
          await hub.picture(tester, '$name-home');
          for (final id in [
            'files',
            'contacts',
            'photos',
            'calendar',
            'tasks',
            'settings',
          ]) {
            await hub.show(tester, id);
            await hub.picture(tester, '$name-$id');
          }
          await tester.scrollUntilVisible(
            find.byType(StubeLicensesTile),
            300,
            scrollable: find
                .ancestor(
                  of: find.byType(ListTile).first,
                  matching: find.byType(Scrollable),
                )
                .first,
          );
          await tester.pumpAndSettle();
          await hub.picture(tester, '$name-settings-end');
        }),
        skip: picturesTo == null,
      );

      testWidgets('picture of a page that did not open $name', (tester) async {
        hub.refusesPages = true;
        await hub.open(tester, size: size, dark: dark, language: language);
        await hub.show(tester, 'files');
        await hub.picture(tester, '$name-status');
      }, skip: picturesTo == null);
    }
  }
}
