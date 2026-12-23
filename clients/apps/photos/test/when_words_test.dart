import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/when_words.dart';

void main() {
  final now = DateTime(2026, 12, 23, 15, 30);

  Future<String> say(
    WidgetTester tester,
    DateTime at, {
    bool hour24 = false,
  }) async {
    late String out;
    await tester.pumpWidget(
      MediaQuery(
        data: MediaQueryData(alwaysUse24HourFormat: hour24),
        child: MaterialApp(
          home: Builder(
            builder: (context) {
              out = whenWords(context, at, now);
              return const SizedBox();
            },
          ),
        ),
      ),
    );
    return out;
  }

  testWidgets('a_moment_ago_and_minutes_ago', (tester) async {
    expect(await say(tester, now), 'just now');
    expect(
      await say(tester, now.subtract(const Duration(minutes: 5))),
      '5 min ago',
    );
  });

  testWidgets('today_and_yesterday_say_the_time_of_the_day', (tester) async {
    expect(
      await say(tester, DateTime(2026, 12, 23, 14, 5)),
      'today at 2:05 PM',
    );
    expect(
      await say(tester, DateTime(2026, 12, 22, 14, 5)),
      'yesterday at 2:05 PM',
    );
  });

  testWidgets('earlier_says_the_date_and_the_time', (tester) async {
    expect(
      await say(tester, DateTime(2026, 12, 1, 9, 5)),
      'Tue, Dec 1 at 9:05 AM',
    );
  });

  testWidgets('the_time_follows_the_phone_s_24_hour_setting', (tester) async {
    expect(
      await say(tester, DateTime(2026, 12, 23, 14, 5), hour24: true),
      'today at 14:05',
    );
    expect(
      await say(tester, DateTime(2026, 12, 1, 9, 5), hour24: true),
      'Tue, Dec 1 at 09:05',
    );
  });

  testWidgets('a_date_of_another_year_says_the_year', (tester) async {
    expect(
      await say(tester, DateTime(2025, 12, 1, 9, 5)),
      'Mon, Dec 1, 2025 at 9:05 AM',
    );
  });

  test('days_are_counted_on_the_calendar_not_in_hours', () {
    // A local day of 23 hours (the spring clock change) is still one day: only the calendar date
    // counts. The function reads the dates alone, so these hold in any time zone.
    expect(
      calendarDaysBetween(
        DateTime(2026, 3, 30, 14, 5),
        DateTime(2026, 3, 29, 14, 5),
      ),
      1,
    );
    expect(
      calendarDaysBetween(
        DateTime(2026, 3, 30, 0, 5),
        DateTime(2026, 3, 29, 23, 55),
      ),
      1,
    );
    expect(calendarDaysBetween(DateTime(2026, 3, 1), DateTime(2026, 2, 28)), 1);
    expect(
      calendarDaysBetween(
        DateTime(2026, 12, 23, 23, 59),
        DateTime(2026, 12, 23, 0, 1),
      ),
      0,
    );
    expect(
      calendarDaysBetween(DateTime(2026, 1, 1), DateTime(2025, 12, 1)),
      31,
    );
  });
}
