import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

import 'package:stube_photos/stube_photos.dart';

/// What applying a trigger's result to the gate did.
enum PhotosSearchGateOutcome {
  /// The result was from an older trigger or from before a bind or unbind: nothing was read.
  ignored,

  /// The latest trigger's round no longer applies: the gate is as it was and nothing recovers.
  discarded,

  /// A hold stopped the trigger: "cannot confirm" with the held time.
  held,

  /// The round failed, or could not be classified: "cannot confirm" with Retry.
  failed,

  /// The round confirmed and `photos/asset` is listed: the state recovers.
  recovered,

  /// The round confirmed and `photos/asset` is not listed: the disabled state, no Retry.
  unlisted,
}

/// One trigger's place in the gate: the order it was started in and the binding it belongs to.
final class PhotosSearchTrigger {
  const PhotosSearchTrigger._(this.sequence, this.epoch);

  /// The trigger's number; the gate acts only on the latest.
  final int sequence;

  /// The count of binds and unbinds the gate had seen when the trigger started.
  final int epoch;
}

/// The app's search-availability gate for one bound identity: "cannot confirm", the time a hold
/// ends and the trigger sequence. It keeps no query, results, images or page state, so nothing
/// private survives a screen.
///
/// It never compares discovery generations. Each `bind`, each `unbind` and each idle `snapshots`
/// event calls [reset], which makes every earlier trigger stale; a result is applied only for the
/// latest trigger of the current epoch.
class PhotosSearchGate extends ChangeNotifier {
  var _epoch = 0;
  var _sequence = 0;
  var _cannotConfirm = false;
  DateTime? _heldUntil;

  /// Whether the latest applied result left the identity unconfirmed.
  bool get cannotConfirm => _cannotConfirm;

  /// When the hold, or the failed round's `Retry-After`, ends; null when there is none, which a
  /// result without a usable `Retry-After` always leaves.
  DateTime? get heldUntil => _heldUntil;

  /// The sequence of the latest trigger started.
  int get sequence => _sequence;

  /// Starts the gate over: a bind, an unbind or the coordinator's own idle result.
  void reset() {
    _epoch++;
    _sequence = 0;
    final changed = _cannotConfirm || _heldUntil != null;
    _cannotConfirm = false;
    _heldUntil = null;
    if (changed) notifyListeners();
  }

  /// Starts a trigger. The sequence advances here, before the refresh is asked for, so a result
  /// can never belong to a sequence that did not exist yet.
  PhotosSearchTrigger begin() => PhotosSearchTrigger._(++_sequence, _epoch);

  /// Whether [trigger] is still the latest of the current binding.
  bool isCurrent(PhotosSearchTrigger trigger) =>
      trigger.epoch == _epoch && trigger.sequence == _sequence;

  /// Applies the result of [trigger]. [listed] is whether the snapshot, read now, lists
  /// `photos/asset` for the identity the trigger ran for.
  PhotosSearchGateOutcome apply(
    PhotosSearchTrigger trigger,
    DiscoveryResult result, {
    required bool listed,
  }) {
    if (!isCurrent(trigger)) return PhotosSearchGateOutcome.ignored;
    if (result.discarded) return PhotosSearchGateOutcome.discarded;
    if (result.held) {
      _set(cannotConfirm: true, heldUntil: result.heldUntil);
      return PhotosSearchGateOutcome.held;
    }
    if (result.confirms) {
      _set(cannotConfirm: false, heldUntil: null);
      return listed
          ? PhotosSearchGateOutcome.recovered
          : PhotosSearchGateOutcome.unlisted;
    }
    // A failed round, a round still pending or one this change cannot classify: the time is the
    // snapshot's `retryAt`, null without a usable Retry-After.
    _set(cannotConfirm: true, heldUntil: result.snapshot.retryAt);
    return PhotosSearchGateOutcome.failed;
  }

  void _set({required bool cannotConfirm, required DateTime? heldUntil}) {
    if (_cannotConfirm == cannotConfirm && _heldUntil == heldUntil) return;
    _cannotConfirm = cannotConfirm;
    _heldUntil = heldUntil;
    notifyListeners();
  }
}

/// The time to show for a hold that ends at [heldUntil], judged at [now]: null when there is none,
/// when it has passed, and never later than [photosSearchRetryAfterCap] from [now], so a server's
/// absurd wait cannot put a far-away time on the screen.
DateTime? photosSearchHeldUntilToShow(DateTime? heldUntil, DateTime now) {
  if (heldUntil == null || !heldUntil.isAfter(now)) return null;
  final latest = now.add(photosSearchRetryAfterCap);
  return heldUntil.isAfter(latest) ? latest : heldUntil;
}
