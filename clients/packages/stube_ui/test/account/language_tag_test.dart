import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  Future<String> tag(
    WidgetTester tester,
    List<Locale> phone, [
    StubeLanguage? chosen,
  ]) async {
    tester.platformDispatcher.localesTestValue = phone;
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    late String tag;
    await tester.pumpWidget(
      StubeLanguageScope(
        language: chosen ?? StubeLanguage.ofDevice(phone),
        chosen: chosen,
        child: Builder(
          builder: (context) {
            tag = StubeLanguageScope.tagOf(context);
            return const SizedBox();
          },
        ),
      ),
    );
    return tag;
  }

  const austria = Locale('de', 'AT');
  const britain = Locale('en', 'GB');
  const france = Locale('fr', 'FR');

  testWidgets('without a choice a module gets the phone\'s full language', (
    tester,
  ) async {
    expect(await tag(tester, [austria]), 'de-AT');
    expect(await tag(tester, [france, austria]), 'de-AT');
    expect(await tag(tester, [france]), 'fr-FR');
  });

  testWidgets('a choice keeps the region where the language matches', (
    tester,
  ) async {
    expect(await tag(tester, [britain], StubeLanguage.english), 'en-GB');
    expect(await tag(tester, [britain], StubeLanguage.german), 'de');
    expect(await tag(tester, [france], StubeLanguage.english), 'en');
    expect(
      await tag(tester, [austria], StubeLanguage.germanFormal),
      'de-x-formal',
    );
  });
}
