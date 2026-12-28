import 'dart:async';

import 'package:photos/device_word.dart';

/// The test view is as large as a small tablet, so every test reads as a phone unless it says
/// otherwise.
Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  debugTablet = false;
  await testMain();
}
