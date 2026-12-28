import 'dart:async';

import '../backup/run_keeper.dart';
import 'foreground_import.dart';

/// Keeps the app working while a share runs, so that it goes on after the person leaves it
/// (photos-share-import 7.1): the foreground service of "Back up now", held for the share.
final class ShareRunHold {
  /// Holds [keeper] while a share of the engine runs: [progress] and [readings] are the engine's.
  ShareRunHold({
    required Stream<ImportProgress> progress,
    required List<ImportProgress> Function() readings,
    required this._keeper,
  }) {
    _keeper.onLost = () => _held = false;
    for (final p in readings()) {
      _by[p.batchId] = p;
    }
    _sub = progress.listen((p) {
      _by[p.batchId] = p;
      _look();
    });
    _look();
  }

  /// How long a wait that ends by itself keeps the hold. Android does not let an app that is out
  /// of sight take it again, so a lost connection of a moment must not give it up.
  static const grace = Duration(minutes: 2);

  final RunKeeper _keeper;
  final _by = <String, ImportProgress>{};
  late final StreamSubscription<ImportProgress> _sub;

  /// The shares of this run, for one count over all of them.
  final _run = <String>{};

  /// Whether the phone was asked for this run; a refusal is not asked again until the next.
  bool _asked = false;
  bool _held = false;
  (int, int, int, int)? _shown;
  Timer? _letGo;
  bool _disposed = false;

  void _look() {
    if (_disposed) return;
    final going = _by.values.where(shareGoes);
    if (going.isNotEmpty) {
      _letGo?.cancel();
      _letGo = null;
      _run.addAll(going.map((p) => p.batchId));
      if (_asked) {
        _show();
      } else {
        _asked = true;
        unawaited(
          _keeper.hold().then((held) {
            if (!held || _disposed || !_asked) return;
            _held = true;
            _show();
          }),
        );
      }
    } else if (_asked && _by.values.any(shareGoesOnSoon)) {
      _letGo ??= Timer(grace, _release);
    } else {
      _release();
    }
  }

  void _show() {
    if (!_held) return;
    var done = 0, total = 0, bytes = 0, bytesTotal = 0;
    // A share whose size is not known yet (one that waits its turn) would make the bytes of the
    // others look like all of them.
    var sized = true;
    for (final id in _run) {
      final p = _by[id]!;
      done += p.settled;
      total += p.total;
      bytes += p.bytesDone;
      bytesTotal += p.bytesTotal;
      sized = sized && p.bytesTotal > 0;
    }
    if (!sized) bytes = bytesTotal = 0;
    final now = (done, total, bytes, bytesTotal);
    if (now == _shown) return;
    _shown = now;
    unawaited(
      _keeper.show(
        done: done,
        total: total,
        bytes: bytes,
        bytesTotal: bytesTotal > 0 ? bytesTotal : null,
      ),
    );
  }

  void _release() {
    _letGo?.cancel();
    _letGo = null;
    _run.clear();
    _shown = null;
    if (!_asked) return;
    _asked = _held = false;
    unawaited(_keeper.release());
  }

  /// Lets go and follows the engine no more.
  void dispose() {
    if (_disposed) return;
    _release();
    _disposed = true;
    unawaited(_sub.cancel());
  }
}

/// Whether a share is at work, or about to be.
bool shareGoes(ImportProgress p) => switch (p.phase) {
  ImportPhase.queued ||
  ImportPhase.preparing ||
  ImportPhase.planning ||
  ImportPhase.sending => true,
  ImportPhase.paused || ImportPhase.done || ImportPhase.cancelled => false,
};

/// Whether a share waits for something that may be over in a moment; Wi-Fi and roaming waits can
/// take days.
bool shareGoesOnSoon(ImportProgress p) =>
    p.phase == ImportPhase.paused &&
    p.goesOnByItself &&
    p.pausedFor != 'waiting_for_wifi' &&
    p.pausedFor != 'roaming';
