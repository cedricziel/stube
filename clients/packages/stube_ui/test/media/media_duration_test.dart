import 'package:flutter_test/flutter_test.dart';
import 'package:stube_ui/stube_ui.dart';

String? shown(int? ms) =>
    formatMediaDuration(ms == null ? null : Duration(milliseconds: ms));

String? spoken(int? ms) =>
    speakMediaDuration(ms == null ? null : Duration(milliseconds: ms));

void main() {
  test('duration_is_not_invented_when_missing_zero_or_negative', () {
    for (final ms in <int?>[null, 0, -1, -65000]) {
      expect(shown(ms), isNull, reason: '$ms');
      expect(spoken(ms), isNull, reason: '$ms');
    }
  });

  test('duration_rounds_to_the_nearest_second_with_one_second_minimum', () {
    expect(shown(1), '0:01', reason: 'a positive duration shows at least 0:01');
    expect(shown(400), '0:01');
    expect(shown(500), '0:01');
    expect(shown(1000), '0:01');
    expect(shown(24000), '0:24');
    expect(shown(24400), '0:24');
    expect(shown(24500), '0:25');
    expect(shown(59400), '0:59');
    expect(shown(59600), '1:00', reason: '59.6 s rounds up to a whole minute');
  });

  test('duration_is_m_ss_below_an_hour_and_h_mm_ss_from_one_hour', () {
    expect(shown(65000), '1:05');
    expect(shown(600000), '10:00');
    expect(shown(3599400), '59:59');
    expect(shown(3599600), '1:00:00', reason: 'rounds up into the hour');
    expect(shown(3600000), '1:00:00', reason: 'exactly one hour');
    expect(shown(3723000), '1:02:03');
    expect(shown(36000000), '10:00:00');
  });

  test('spoken_duration_uses_plain_units_and_leaves_out_zero_parts', () {
    expect(spoken(1), '1 second');
    expect(spoken(24000), '24 seconds');
    expect(spoken(59600), '1 minute');
    expect(spoken(60000), '1 minute');
    expect(spoken(65000), '1 minute 5 seconds');
    expect(spoken(125000), '2 minutes 5 seconds');
    expect(spoken(3600000), '1 hour');
    expect(spoken(3603000), '1 hour 3 seconds');
    expect(spoken(3723000), '1 hour 2 minutes 3 seconds');
    expect(spoken(7200000), '2 hours');
  });
}
