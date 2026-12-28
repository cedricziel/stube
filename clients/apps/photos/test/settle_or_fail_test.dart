import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'support/app_fixture.dart';

void main() {
  testWidgets('a chain of real file work does not cost a frame per step', (
    tester,
  ) async {
    var finished = false;
    final start = tester.binding.clock.now();
    // Started in the test's zone, as a backup run is: each step resumes only when the test yields.
    Future<void> chain() async {
      for (var step = 0; step < 160; step++) {
        await File('pubspec.yaml').exists();
      }
      finished = true;
    }

    unawaited(chain());
    await settleOrFail(tester, done: () => finished, what: 'the chain');

    expect(
      tester.binding.clock.now().difference(start),
      lessThan(const Duration(seconds: 3)),
    );
  });
}
