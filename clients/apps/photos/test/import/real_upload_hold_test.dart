// A held upload answer must not outlive its test (review of the cold-start resume): a test that
// fails while the hold is installed leaves nothing waiting for the next one.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

import 'real_upload_support.dart';

void main() {
  final patch = Uri.parse('https://files.example.org/api/v1/uploads/u1');
  bool isPatch(Seen r) => r.method == 'PATCH';

  test('releasing a held answer twice is harmless', () async {
    final server = MiniUploadServer();
    final release = server.hold(isPatch);
    final answer = server.client.patch(patch);
    await server.held!.future;

    release();
    release();

    expect((await answer).statusCode, isNonZero);
  });

  test(
    'a hold made for a test is released by its teardown, registered at once',
    () async {
      final server = MiniUploadServer();
      final teardowns = <dynamic Function()>[];

      final release = server.holdForTheTest(
        isPatch,
        registerTearDown: teardowns.add,
      );

      expect(
        teardowns,
        hasLength(1),
        reason: 'registered before anything is awaited',
      );
      final answer = server.client.patch(patch);
      await server.held!.future;
      var answered = false;
      unawaited(answer.whenComplete(() => answered = true));
      await pumpEventQueue();
      expect(answered, isFalse, reason: 'held until released');

      // The test failed here and never called release: the teardown lets the answer go.
      await teardowns.single();
      await answer;
      expect(answered, isTrue);

      // A test that releases it itself, and then the teardown runs: still harmless.
      release();
      await teardowns.single();
    },
  );
}
