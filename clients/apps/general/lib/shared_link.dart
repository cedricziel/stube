import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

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

const _wrapperPrefix = 'dev.stube.general:';
const _wrapperHead = 'dev.stube.general:/open?url=';
const _longestLink = 2048;

/// The text the person is shown to review for what the intake delivered, or null to drop it.
///
/// A plain shared text is the text itself. Text that starts with the app's own scheme is the link
/// `dev.stube.general:/open?url=<web URL>` and is read strictly: exactly that scheme, no authority,
/// the path `/open`, one `url` parameter and nothing else (no fragment, no second parameter),
/// written only with unreserved characters and `%XX` escapes (so no `+`, no stray `%`), decoded
/// once as UTF-8 into at most 2048 characters with no space or control character. Anything else is
/// dropped, never shortened or repaired, because the caller of an exported activity is not known.
/// The result is only shown: whether it is a link Hub may open is the check behind **Open**.
String? textToReview(String delivered) {
  if (!delivered.startsWith(_wrapperPrefix)) {
    return delivered.toLowerCase().startsWith(_wrapperPrefix)
        ? null
        : delivered;
  }
  if (!delivered.startsWith(_wrapperHead)) return null;
  final encoded = delivered.substring(_wrapperHead.length);
  if (encoded.isEmpty || encoded.length > _longestLink * 3) return null;
  if (!_encodedValue.hasMatch(encoded)) return null;
  final String url;
  try {
    url = utf8.decode(_percentBytes(encoded));
  } on FormatException {
    return null;
  }
  if (url.isEmpty || url.length > _longestLink || _unsafe.hasMatch(url)) {
    return null;
  }
  return url;
}

final _encodedValue = RegExp(r'^(?:[A-Za-z0-9\-._~]|%[0-9A-Fa-f]{2})+$');
final _unsafe = RegExp(r'[\u0000-\u0020\u007f-\u009f\u2028\u2029]');

List<int> _percentBytes(String encoded) {
  final bytes = <int>[];
  for (var i = 0; i < encoded.length; i++) {
    if (encoded[i] == '%') {
      bytes.add(int.parse(encoded.substring(i + 1, i + 3), radix: 16));
      i += 2;
    } else {
      bytes.add(encoded.codeUnitAt(i));
    }
  }
  return bytes;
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
