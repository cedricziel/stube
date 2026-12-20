import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

/// Whether the Imports entry is offered right now, as ONE listenable that outlives the holders
/// behind it (photos-share-import 4.4c).
///
/// The app replaces the holder of the import queue when the session's binding moves (a resume,
/// another household). A screen that subscribed to the old holder's offer would keep hearing
/// that one: the new holder's offer would never reach it. The screens subscribe here instead,
/// once, and [follow] moves this to the current holder's offer: the old subscription is cancelled
/// before the new one is made, and nothing happens when asked to follow what it already follows.
/// With no holder [value] is false.
///
/// [value] is read live from the followed offer, so a widget that builds right after a swap
/// never sees an older answer; listeners are told when it changed (after the frame when the
/// swap happens during a build).
final class ImportsOffer extends ChangeNotifier
    implements ValueListenable<bool> {
  ValueListenable<bool>? _source;
  bool _told = false;
  bool _disposed = false;

  @override
  bool get value => _source?.value ?? false;

  /// Follows [source] from now on (null: none), after letting go of the one followed before.
  void follow(ValueListenable<bool>? source) {
    if (_disposed || identical(source, _source)) return;
    _source?.removeListener(_relay);
    _source = source;
    source?.addListener(_relay);
    _relay();
  }

  void _relay() {
    final now = value;
    if (now == _told) return;
    _told = now;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (!_disposed) notifyListeners();
      });
    } else {
      notifyListeners();
    }
  }

  @override
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _source?.removeListener(_relay);
    _source = null;
    super.dispose();
  }
}
