import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  testWidgets('photos_app_uses_supported_device_locale_for_dates', (
    tester,
  ) async {
    tester.platformDispatcher.localesTestValue = const [Locale('fr', 'FR')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await _launchPhotosApp(tester);

    // The welcome is in English throughout, Material's texts included.
    expect(
      Localizations.localeOf(tester.element(find.text('Stube Photos'))),
      const Locale('en'),
    );
    final context = tester.element(find.byType(AppRoot));
    expect(Localizations.localeOf(context), const Locale('fr', 'FR'));
    final localizations = MaterialLocalizations.of(context);
    expect(localizations.formatMonthYear(DateTime(2026, 4)), 'avril 2026');
    expect(
      localizations.formatFullDate(DateTime(2026, 4, 10)),
      'vendredi 10 avril 2026',
    );
    expect(Directionality.of(context), TextDirection.ltr);
    expect(Theme.of(context).extension<StubeTokens>(), isNotNull);
  });

  testWidgets(
    'photos_app_falls_back_to_english_for_unsupported_device_locale',
    (tester) async {
      tester.platformDispatcher.localesTestValue = const [Locale('ar', 'EG')];
      addTearDown(tester.platformDispatcher.clearLocalesTestValue);
      await _launchPhotosApp(tester);

      final context = tester.element(find.text('Stube Photos'));
      expect(Localizations.localeOf(context), const Locale('en', 'US'));
      final localizations = MaterialLocalizations.of(context);
      expect(localizations.formatMonthYear(DateTime(2026, 4)), 'April 2026');
      expect(
        localizations.formatFullDate(DateTime(2026, 4, 10)),
        'Friday, April 10, 2026',
      );
      expect(Directionality.of(context), TextDirection.ltr);
    },
  );
}

Future<void> _launchPhotosApp(WidgetTester tester) async {
  final phone = (await tester.runAsync(Phone.create))!;
  addTearDown(phone.dispose);
  await tester.pumpWidget(
    StubeApp(
      httpClient: MockClient((_) async => http.Response('', 404)),
      openStorage: phone.open,
      secrets: phone.secrets,
    ),
  );
  // The start does real file I/O, which the test clock does not drive.
  for (var i = 0; i < 80; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump(const Duration(milliseconds: 50));
    if (find.byType(StubeLoading).evaluate().isEmpty) break;
  }
  expect(find.text('Connect to your Stube'), findsOneWidget);
}
