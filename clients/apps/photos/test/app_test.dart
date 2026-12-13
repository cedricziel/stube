import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('app_opens_on_find_your_stube_in_the_stube_theme', (
    tester,
  ) async {
    await tester.pumpWidget(
      StubeApp(httpClient: MockClient((_) async => http.Response('', 404))),
    );

    expect(find.text('Find your Stube'), findsOneWidget);
    final theme = Theme.of(tester.element(find.text('Find your Stube')));
    expect(theme.extension<StubeTokens>(), isNotNull);
  });
}
