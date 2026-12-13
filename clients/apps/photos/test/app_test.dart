import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  testWidgets('app_opens_on_find_your_stube_in_the_stube_theme', (
    tester,
  ) async {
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

    expect(find.text('Find your Stube'), findsOneWidget);
    final theme = Theme.of(tester.element(find.text('Find your Stube')));
    expect(theme.extension<StubeTokens>(), isNotNull);
  });
}
