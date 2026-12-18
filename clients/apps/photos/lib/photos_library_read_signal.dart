import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

/// Whether the Library's bucket list read succeeded, for the Search offer.
///
/// It knows when it was disposed, so a write that was deferred to after the frame can tell that
/// the app has dropped it since.
final class PhotosLibraryReadSignal extends ValueNotifier<bool> {
  /// Starts with no successful read.
  PhotosLibraryReadSignal() : super(false);

  var _disposed = false;

  /// Whether [dispose] ran.
  bool get isDisposed => _disposed;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// Writes the Library's read result to the sink the app offers right now.
///
/// A write made while the framework is building this very frame waits for the frame to end,
/// because the sink's listeners rebuild. It then goes only to the sink that was offered when it
/// was made and is still the offered one, is not disposed, and only while the screen is still
/// mounted: a late write to a replaced or disposed sink or to another account's is dropped.
final class PhotosLibraryReadPublisher {
  /// A publisher for the screen that offers [sink] and is [mounted].
  PhotosLibraryReadPublisher({required this.sink, required this.mounted});

  /// The sink the app offers now, null for none.
  final ValueNotifier<bool>? Function() sink;

  /// Whether the screen is still in the tree.
  final bool Function() mounted;

  var _intent = false;

  /// Makes [value] the Library's read result.
  void publish(bool value) {
    _intent = value;
    final target = sink();
    if (target == null || target.value == value || _gone(target)) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (!mounted() || !identical(sink(), target) || _gone(target)) return;
        if (target.value != _intent) target.value = _intent;
      });
    } else {
      target.value = value;
    }
  }

  static bool _gone(ValueNotifier<bool> target) =>
      target is PhotosLibraryReadSignal && target.isDisposed;
}
