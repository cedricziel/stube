import 'package:flutter_test/flutter_test.dart';
import 'package:general/search_line.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  const english = 'The line of the server';
  final now = DateTime(2026, 12, 31, 18);

  Future<String?> shown(
    WidgetTester tester,
    StubeLanguage language,
    Map<String, Object?>? line,
  ) async {
    String? text;
    final item = SearchItem.fromJson({
      'id': 'stube:calendar:event:1',
      'type': 'calendar/event',
      'title': 'Dentist',
      'subtitle': english,
      'line': ?line,
      'deep_link': '/calendar/event/1',
      'icon': 'calendar',
      'score': 1.0,
      'snippet': '',
      'updated_at': '2026-01-01T00:00:00Z',
    });
    await tester.pumpWidget(
      MaterialApp(
        key: UniqueKey(),
        home: StubeLanguageScope(
          language: language,
          child: StubeTranslated(
            child: Builder(
              builder: (context) {
                text = searchLine(context, item, now);
                return const SizedBox();
              },
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return text;
  }

  testWidgets('the_line_is_built_from_its_parts', (tester) async {
    for (final (line, german) in [
      ({'day': '2026-12-31', 'place': 'private'}, 'Do., 31. Dez. · Privat'),
      (
        {'day': '2027-03-23', 'time': '10:00', 'place': 'household'},
        'Di., 23. März 2027, 10:00 · Haushalt',
      ),
      (
        {
          'day': '2027-03-23',
          'time': '10:00',
          'zone': 'Asia/Tokyo',
          'place': 'named',
          'place_name': 'Private',
        },
        'Di., 23. März 2027, 10:00 Asia/Tokyo · Private',
      ),
      ({'about': 'Private', 'place': 'private'}, 'Private · Privat'),
      ({'place': 'household'}, 'Haushalt'),
    ]) {
      for (final language in [
        StubeLanguage.german,
        StubeLanguage.germanFormal,
      ]) {
        expect(await shown(tester, language, line), german);
      }
      expect(await shown(tester, StubeLanguage.english, line), english);
    }
  });

  testWidgets('an_unknown_line_stays_the_one_of_the_server', (tester) async {
    for (final line in <Map<String, Object?>?>[
      null,
      {},
      {'place': 'planet'},
      {'place': 'named'},
      {'day': 'soon', 'place': 'private'},
    ]) {
      expect(await shown(tester, StubeLanguage.german, line), english);
    }
  });
}
