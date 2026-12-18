import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

/// Whether the Library offers Search now (photos-online-search 7.1).
///
/// True only after the Library's bucket list read succeeded in this session and the current
/// snapshot confirms `photos/asset` for [identity]; never from `offered`, `lastKnown` or a
/// pending or failed round. It reads the coordinator's snapshot only, so it can send nothing.
final class PhotosSearchOffer extends ChangeNotifier
    implements ValueListenable<bool> {
  /// Follows [snapshots] and [libraryRead]; [snapshot] is the coordinator's current answer.
  PhotosSearchOffer({
    required this._identity,
    required this._snapshot,
    required Stream<DiscoverySnapshot> snapshots,
    required this._libraryRead,
  }) {
    _value = _compute();
    _subscription = snapshots.listen((_) => _update());
    _libraryRead.addListener(_update);
  }

  final DiscoveryIdentity _identity;
  final DiscoverySnapshot Function() _snapshot;
  final ValueListenable<bool> _libraryRead;
  late final StreamSubscription<DiscoverySnapshot> _subscription;
  late bool _value;

  @override
  bool get value => _value;

  bool _compute() =>
      _libraryRead.value && photosSearchSupported(_snapshot(), _identity);

  void _update() {
    final next = _compute();
    if (next == _value) return;
    _value = next;
    notifyListeners();
  }

  @override
  void dispose() {
    unawaited(_subscription.cancel());
    _libraryRead.removeListener(_update);
    super.dispose();
  }
}
