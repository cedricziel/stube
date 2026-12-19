import 'dart:async';

import 'package:stube_module/webview_handoff.dart';

/// A webview cookie store that counts its clears and can be made to fail or stall.
class FakeCookieStore implements WebviewCookieStore {
  /// How many times [clear] was called, failed calls included.
  int clears = 0;

  /// How many of the next calls fail before one succeeds.
  int failures = 0;

  /// Whether every call stalls and never answers.
  bool stalls = false;

  /// Holds the next call until this completes.
  Completer<void>? hold;

  @override
  Future<void> clear() async {
    clears++;
    if (stalls) await Completer<void>().future;
    final gate = hold;
    if (gate != null) {
      hold = null;
      await gate.future;
    }
    if (failures > 0) {
      failures--;
      throw StateError('cookie store unavailable');
    }
  }
}
