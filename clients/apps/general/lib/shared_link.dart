import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Where text another app shared to Hub arrives (mobile-apps task 26.1b).
abstract interface class SharedTextSource {
  /// The text shared most recently that nothing has taken yet, and forgets it; null when there
  /// is none. Taking twice never returns the same text twice.
  Future<String?> take();

  /// Fires when text was shared while the app was already running.
  Stream<void> get arrivals;
}

/// The Android share intake `MainActivity` owns (`SharedText.kt`): a plain `ACTION_SEND` of
/// `text/plain`. Other platforms have no such channel, so there is never anything to take.
final class PlatformSharedText implements SharedTextSource {
  /// Creates the intake and starts listening for shares while the app runs.
  PlatformSharedText() {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'arrived' && !_arrivals.isClosed) _arrivals.add(null);
    });
  }

  static const _channel = MethodChannel('dev.stube.general/shared_text');
  final _arrivals = StreamController<void>.broadcast();

  @override
  Stream<void> get arrivals => _arrivals.stream;

  @override
  Future<String?> take() async {
    try {
      return await _channel.invokeMethod<String>('take');
    } on Object {
      // No channel on this platform, or the engine is going away: nothing was shared.
      return null;
    }
  }
}

/// The one shared text the app holds, in memory, until the signed-in screen takes it.
///
/// A newer text replaces an older one that was not taken, [take] forgets what it returns, and
/// [clear] drops it. Nothing is written anywhere and nothing is logged.
final class SharedLinkInbox extends ChangeNotifier {
  String? _text;
  int _generation = 0;

  /// Accepts a platform reply only while its original session is still active.
  Future<void> receive(SharedTextSource source) async {
    final generation = _generation;
    final text = await source.take();
    if (text != null && generation == _generation) offer(text);
  }

  @override
  void dispose() {
    clear();
    super.dispose();
  }

  /// Whether a text is waiting.
  bool get hasPending => _text != null;

  /// Holds [text] for the screen that will show it.
  void offer(String text) {
    _text = text;
    notifyListeners();
  }

  /// The waiting text, now forgotten; null when none.
  String? take() {
    final text = _text;
    _text = null;
    return text;
  }

  /// Drops both waiting text and outstanding platform reads.
  void clear() {
    _generation++;
    _text = null;
  }
}
