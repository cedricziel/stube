import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_search_retry_after.dart';

void main() {
  test('retry_after_is_clamped_into_zero_through_the_cap', () {
    expect(clampRetryAfter(null), isNull);
    expect(clampRetryAfter(Duration.zero), Duration.zero);
    expect(clampRetryAfter(const Duration(seconds: -5)), Duration.zero);
    expect(
      clampRetryAfter(const Duration(seconds: 30)),
      const Duration(seconds: 30),
    );
    expect(
      clampRetryAfter(photosSearchRetryAfterCap),
      photosSearchRetryAfterCap,
    );
    expect(
      clampRetryAfter(photosSearchRetryAfterCap + const Duration(seconds: 1)),
      photosSearchRetryAfterCap,
    );
    expect(
      clampRetryAfter(const Duration(days: 36500000)),
      photosSearchRetryAfterCap,
    );
    expect(
      clampRetryAfter(const Duration(microseconds: -1 << 62)),
      Duration.zero,
    );
  });

  test('a_clamped_wait_can_always_be_added_to_a_clock', () {
    final now = DateTime.utc(2030);
    for (final asked in [
      const Duration(microseconds: 1 << 62),
      const Duration(days: 36500000),
      const Duration(microseconds: -1 << 62),
    ]) {
      expect(() => now.add(clampRetryAfter(asked)!), returnsNormally);
    }
  });
}
