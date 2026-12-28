import 'package:flutter_test/flutter_test.dart';
import 'package:photos/app_root.dart' show bindingRetryDelay;
import 'package:stube_core/stube_core.dart' show RefreshFailure;

void main() {
  const every = Duration(seconds: 20);
  const longest = Duration(minutes: 5);

  Duration? delay(RefreshFailure failure, int failures) => bindingRetryDelay(
    failure: failure,
    failures: failures,
    every: every,
    longest: longest,
  );

  test('no network is asked again every 20 s, however often it failed', () {
    expect(delay(RefreshFailure.unreachable, 0), every);
    expect(delay(RefreshFailure.unreachable, 9), every);
  });

  test(
    'a timeout is asked again while the server still takes the old token',
    () {
      // The server takes it for 60 s; the request itself waited 30 s (TokenManager).
      for (final failures in [1, 2, 9]) {
        final wait = delay(RefreshFailure.timedOut, failures)!;
        expect(const Duration(seconds: 30) + wait, const Duration(seconds: 35));
      }
    },
  );

  test('an answer that is no token waits longer each time up to 5 min', () {
    for (final failure in [RefreshFailure.refused, RefreshFailure.busy]) {
      expect(delay(failure, 1), const Duration(seconds: 40));
      expect(delay(failure, 2), const Duration(seconds: 80));
      expect(delay(failure, 3), const Duration(seconds: 160));
      expect(delay(failure, 4), longest);
      expect(delay(failure, 30), longest);
    }
  });

  test('a dead refresh token, or none, is not asked again', () {
    expect(delay(RefreshFailure.revoked, 1), isNull);
    expect(delay(RefreshFailure.noToken, 1), isNull);
  });
}
