import 'dart:async';

import '../backup/backup_policy.dart';
import 'import_composition.dart' show ImportSessionStamp;
import 'send_gate.dart';

/// The synchronous [SendConditionsReader] the import queue's claim asks, made
/// from the phone's asynchronous device reading.
///
/// The claim that lets a request go reads the conditions inside a transaction,
/// so it cannot await the platform. This keeps the last reading and answers
/// from it only while it is fresh, and fresh is measured from the moment the
/// read was ASKED for, never from when it answered: a read that was held for
/// a long time and then says "Wi-Fi" describes the phone as it was when it
/// was asked, so it is as old as that. A reading older than [maxAge], one from
/// the future (the clock went backwards), one that failed, or none yet is "no
/// network", so a stale "Wi-Fi" never lets an upload go. A newer read
/// supersedes an older one: an older answer that arrives late is dropped.
///
/// The session and household come from the app's own binding ([stamp]) at the
/// moment of the claim, never from the reading, and a binding that is gone
/// says no session, which sends nothing.
final class SendConditionsCache {
  /// A cache over [read], asked again every [refreshEvery] once [start]ed.
  /// [clock] is a monotonic reading of elapsed time (a stopwatch when null).
  SendConditionsCache({
    required this._read,
    required this._stamp,
    Duration Function()? clock,
    this.maxAge = const Duration(seconds: 20),
    this.refreshEvery = const Duration(seconds: 5),
  }) : _clock = clock ?? _stopwatchClock();

  static Duration Function() _stopwatchClock() {
    final watch = Stopwatch()..start();
    return () => watch.elapsed;
  }

  final Future<DeviceConditions> Function() _read;
  final ImportSessionStamp? Function() _stamp;
  final Duration Function() _clock;

  /// How old a reading may be, from the moment it was asked for.
  final Duration maxAge;

  /// How often the running cache reads the phone again.
  final Duration refreshEvery;

  NetworkState? _network;
  Duration? _askedAt;
  int _asked = 0;
  int _applied = 0;
  Timer? _timer;
  bool _stopped = false;
  bool _ticking = false;

  /// The conditions now: the last fresh reading, else no network.
  SendConditions call() {
    final stamp = _stamp();
    final asked = _askedAt;
    var fresh = false;
    if (!_stopped && _network != null && asked != null) {
      final age = _clock() - asked;
      fresh = !age.isNegative && age <= maxAge;
    }
    return SendConditions(
      network: fresh ? _network! : const NetworkState(link: NetworkLink.none),
      session: stamp?.scope,
      household: stamp?.household,
    );
  }

  /// Reads the phone once. Each call asks anew and the latest ask wins: an
  /// answer of an earlier ask that comes after a later one was answered is
  /// dropped. A failed read forgets the last answer, so the next claim sees no
  /// network.
  Future<void> refresh() async {
    if (_stopped) return;
    final askedAt = _clock();
    final ask = ++_asked;
    NetworkState? answer;
    try {
      answer = (await _read()).network;
    } on Object {
      answer = null;
    }
    if (_stopped || ask < _applied) return;
    _applied = ask;
    _network = answer;
    _askedAt = answer == null ? null : askedAt;
  }

  /// Reads the phone every [refreshEvery] until [stop].
  void start() {
    if (_stopped || _timer != null) return;
    _timer = Timer.periodic(refreshEvery, (_) => _tick());
  }

  // One periodic read at a time: a tick that finds the previous read still out is skipped, so a
  // phone that does not answer cannot pile reads up. The read's own timeout ends a hung one, and
  // until it does the reading ages out, which is no network.
  void _tick() {
    if (_ticking || _stopped) return;
    _ticking = true;
    unawaited(refresh().whenComplete(() => _ticking = false));
  }

  /// Ends the cache for good: no timer, and every answer is no network.
  void stop() {
    _stopped = true;
    _timer?.cancel();
    _timer = null;
    _network = null;
    _askedAt = null;
  }
}
