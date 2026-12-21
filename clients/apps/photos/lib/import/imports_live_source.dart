import 'dart:async';

import 'package:flutter/foundation.dart' show ValueListenable, ValueNotifier;
import 'package:flutter/widgets.dart' show WidgetsBinding;

/// The engine-backed source of an Imports screen that may open before the engine exists.
///
/// The screen opens on the holder's read-only source. Once the writable import publishes its
/// composition, [source] holds one source that [make] built for that publication and the screen
/// switches to it, so a running batch gets its own Cancel and Resume without reopening. Every
/// source this makes is closed exactly once, when it is replaced, when the publication is taken
/// back or the binding it was made for is gone, and when the screen is left. It closes nothing it
/// did not make (the holder's source is the holder's), and after [stop] or [dispose] it makes and
/// shows nothing.
final class ImportsLiveSource<S extends Object> {
  /// Follows [published] (the import's publication, null when there is no import).
  /// [make] builds the source for the live binding, or returns null when there is none now.
  ImportsLiveSource({
    required ValueListenable<Object?>? published,
    required this._make,
    required this._close,
    this._afterFrame = _postFrame,
  }) : _published = published {
    if (published != null) {
      _sync();
      published.addListener(_sync);
    }
  }

  final ValueListenable<Object?>? _published;
  final S? Function() _make;
  final Future<void> Function(S source) _close;
  final void Function(void Function() run) _afterFrame;
  final _current = ValueNotifier<S?>(null);
  Object? _from;
  bool _following = true;
  bool _disposed = false;

  /// The source the screen shows instead of the holder's, or null for the holder's.
  ValueListenable<S?> get source => _current;

  static void _postFrame(void Function() run) {
    WidgetsBinding.instance.addPostFrameCallback((_) => run());
  }

  void _sync() {
    if (!_following) return;
    final composition = _published?.value;
    final old = _current.value;
    if (composition == null) {
      _retire(old);
      return;
    }
    if (old != null && identical(_from, composition)) return;
    final next = _make();
    if (next == null) {
      _retire(old);
      return;
    }
    _from = composition;
    _current.value = next;
    if (old != null) _afterFrame(() => unawaited(_close(old)));
  }

  void _retire(S? old) {
    _from = null;
    if (old == null) return;
    _current.value = null;
    _afterFrame(() => unawaited(_close(old)));
  }

  /// Stops following the publication: the route was retired and the screen is about to go. The
  /// source in hand stays until [dispose], which closes it.
  void stop() {
    if (!_following) return;
    _following = false;
    _published?.removeListener(_sync);
  }

  /// The screen was left: stops following and closes the source in hand, once.
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    stop();
    final old = _current.value;
    _current.value = null;
    if (old != null) unawaited(_close(old));
  }
}
