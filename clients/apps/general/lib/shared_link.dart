import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'private_link.dart';

/// Where text another app shared to Hub, or a `dev.stube.general:/open?url=` link another tool
/// built, arrives (mobile-apps tasks 26.1b and 26.1c).
abstract interface class SharedTextSource {
  /// The text shared most recently that nothing has taken yet, and forgets it; null when there
  /// is none. Taking twice never returns the same text twice.
  Future<String?> take();

  /// Fires when text was shared while the app was already running.
  Stream<void> get arrivals;
}

/// The Android intake `MainActivity` owns (`SharedText.kt`): a plain `ACTION_SEND` of
/// `text/plain` and the app's own `ACTION_VIEW` link. Other platforms have no such channel, so there is never anything to take.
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

/// Returns a single address surrounded by words for local validation only.
/// Callers still check the server and destination before offering review.
String? addressInMessage(String message) {
  if (message.length > PrivateLink.maxUrlLength ||
      message.toLowerCase().contains('${PrivateLink.scheme}:') ||
      '://'.allMatches(message).length != 1) {
    return null;
  }
  final words = message.trim().split(RegExp(r'\s+'));
  if (words.length < 2) return null;
  return words.firstWhere((word) => word.contains('://'));
}

/// The text the person is shown to review for what the intake delivered, or null to drop it.
///
/// A plain shared text is the text itself. Text that starts with the app's own scheme is the link
/// `dev.stube.general:/open?url=<web URL>` and is read by [PrivateLink.webUrl], the one strict
/// reader iOS uses too. Anything else that starts that way, or spells the scheme in capitals, is
/// dropped, never shortened or repaired, because the caller of an exported activity is not known.
/// The result is only shown: whether it is a link Hub may open is the check behind **Open**.
String? textToReview(String delivered) {
  if (PrivateLink.startsLikeWrapper(delivered)) {
    return PrivateLink.webUrl(delivered);
  }
  return delivered.toLowerCase().startsWith('${PrivateLink.scheme}:')
      ? null
      : delivered;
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

  /// Holds what [delivered] asks the person to review (see [textToReview]) for the screen that
  /// will show it. A delivery that is refused is dropped, and with it any older text waiting.
  void offer(String delivered) {
    final text = textToReview(delivered);
    _text = text;
    if (text != null) notifyListeners();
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
