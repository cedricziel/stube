import 'dart:async';

import 'foreground_import.dart';
import 'share_run_hold.dart';

/// Asks the phone to go on with unfinished shares should Photos be closed
/// (photos-share-import 7.4): asked while a share runs or waits for something that ends by itself,
/// so that it is there already when the app is swiped away or its process ended.
final class ShareWorkSchedule {
  /// Follows the engine's [progress] and [readings]. [usesMobileData] says whether any of the named
  /// shares was allowed mobile data; [ask] makes the request.
  ShareWorkSchedule({
    required Stream<ImportProgress> progress,
    required this._readings,
    required this._usesMobileData,
    required this._ask,
  }) {
    _sub = progress.listen((_) => _look());
    _look();
  }

  final List<ImportProgress> Function() _readings;
  final Future<bool> Function(Set<String> batches) _usesMobileData;
  final Future<void> Function({required bool anyNetwork}) _ask;
  late final StreamSubscription<ImportProgress> _sub;

  /// What was last asked for; null while nothing is unfinished.
  bool? _asked;
  Future<void> _asking = Future.value();

  void _look() {
    _asking = _asking.then((_) async {
      final unfinished = {
        for (final p in _readings())
          if (shareGoes(p) || p.goesOnByItself) p.batchId,
      };
      if (unfinished.isEmpty) {
        _asked = null;
        return;
      }
      try {
        final anyNetwork = await _usesMobileData(unfinished);
        if (anyNetwork == _asked) return;
        await _ask(anyNetwork: anyNetwork);
        _asked = anyNetwork;
      } on Object {
        // A queue that closed meanwhile, or a phone that refuses: the next reading asks again.
      }
    });
  }

  /// Whether a share of this engine runs, or waits for something that ends by itself.
  bool get unfinished =>
      _readings().any((p) => shareGoes(p) || p.goesOnByItself);

  /// Follows the engine no more. What was asked for stays asked for.
  void dispose() => unawaited(_sub.cancel());
}
