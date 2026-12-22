import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_flow.dart';
import 'package:photos/import/share_intake.dart';

import 'import/share_intake_support.dart' show FakeBridge;

// A share held while nobody is signed in is told to the person once, and only while the app still
// shows that nobody is.
void main() {
  late FakeBridge bridge;
  late List<String> told;
  String? words;
  late ShareFlow flow;

  setUp(() {
    bridge = FakeBridge()..active = const NativeShare(shareId: 1, itemCount: 2);
    told = [];
    words = signInFirstWords;
    flow = ShareFlow(
      bridge: bridge,
      host: ShareFlowHost(
        session: () => null,
        context: () => null,
        accountOf: (_) => throw StateError('no account'),
        tell: told.add,
        showProgress: (_) {},
        signInWords: () => words,
      ),
    );
  });
  tearDown(() async {
    flow.dispose();
    await bridge.dispose();
  });

  Future<void> arrive() async {
    bridge.controller.add(ShareArrived(bridge.active!));
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }

  test('says to sign in first, once per share', () async {
    await arrive();
    await arrive();

    expect(told, [signInFirstWords]);
  });

  test(
    'says nothing when an account showed while the share was read',
    () async {
      // The answer of the platform takes time; the person opens an account meanwhile.
      bridge.onActiveShare = () async => words = null;

      await arrive();

      expect(told, isEmpty);
    },
  );

  test(
    'tells the words of the screen that shows when the share is read',
    () async {
      bridge.onActiveShare = () async => words = openOrSignInWords;

      await arrive();

      expect(told, [openOrSignInWords]);
    },
  );
}
