import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host.dart';

void main() {
  Future<void> show(
    WidgetTester tester,
    VoidCallback onRetry, [
    StubeLanguage language = StubeLanguage.english,
  ]) => tester.pumpWidget(
    host(
      StubeLanguageScope(
        language: language,
        child: StubeTranslated(child: StubeStaleNotice(onRetry: onRetry)),
      ),
    ),
  );

  testWidgets('says that what is shown may be old and asks again', (
    tester,
  ) async {
    var asked = 0;
    await show(tester, () => asked++);

    expect(
      find.text('Couldn’t refresh. This may be out of date.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Retry'));
    expect(asked, 1);
  });

  testWidgets('says it in German', (tester) async {
    await show(tester, () {}, StubeLanguage.german);

    expect(
      find.text('Nicht aktualisiert. Der Stand ist vielleicht veraltet.'),
      findsOneWidget,
    );
    expect(find.text('Noch einmal versuchen'), findsOneWidget);
  });
}
