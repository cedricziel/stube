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
}
