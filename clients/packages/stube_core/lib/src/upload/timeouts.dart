import 'dart:async';

/// How the uploader makes the timers it waits on: [Timer.new] unless a test drives time by
/// hand.
typedef UploadTimerFactory = Timer Function(
  Duration duration,
  void Function() callback,
);

/// How long the uploader waits before it gives up on a request.
///
/// A request that runs past its deadline is aborted (its socket closed and its source
/// cancelled) and ends as `timedOut`, which the call recovers from with a `HEAD` under the
/// usual round bound. The defaults suit a phone on a slow link; tests pass tiny values.
final class UploadTimeouts {
  /// Deadlines; each is the default when omitted.
  ///
  /// Every duration and the rate must be positive, or this throws an [ArgumentError], also
  /// in a release build.
  UploadTimeouts({
    Duration request = const Duration(seconds: 60),
    Duration chunkBase = const Duration(seconds: 60),
    int chunkBytesPerSecond = 32 * 1024,
    Duration noProgress = const Duration(seconds: 60),
    Duration abortGrace = const Duration(seconds: 15),
    Duration probe = const Duration(seconds: 10),
    Duration store = const Duration(seconds: 10),
  }) : request = _positive('request', request),
       chunkBase = _positive('chunkBase', chunkBase),
       chunkBytesPerSecond = chunkBytesPerSecond > 0
           ? chunkBytesPerSecond
           : throw ArgumentError.value(
               chunkBytesPerSecond,
               'chunkBytesPerSecond',
               'a rate is positive',
             ),
       noProgress = _positive('noProgress', noProgress),
       abortGrace = _positive('abortGrace', abortGrace),
       probe = _positive('probe', probe),
       store = _positive('store', store);

  static Duration _positive(String name, Duration value) =>
      value > Duration.zero
      ? value
      : throw ArgumentError.value(value, name, 'a duration is positive');

  /// The deadline of the presence check, a creation and a `HEAD`.
  final Duration request;

  /// What an append may take before its bytes are counted: [chunk] adds the time they
  /// need at [chunkBytesPerSecond].
  final Duration chunkBase;

  /// The slowest rate an append is expected to keep up.
  final int chunkBytesPerSecond;

  /// How long an append may go without a byte of its body being read before it is aborted;
  /// every byte read starts the wait again, so a slow upload that keeps moving is not cut
  /// short while it is within its [chunk] deadline.
  final Duration noProgress;

  /// How long the session probe may take before the call gives up on it and returns
  /// `sessionUnavailable`.
  final Duration probe;

  /// How long one load, save or clear of the state store may take before the call stops
  /// waiting for it.
  final Duration store;

  /// How long to wait for an abort to settle before the call stops waiting for the request
  /// and ends it anyway.
  final Duration abortGrace;

  /// The deadline of an append of [bytes].
  Duration chunk(int bytes) =>
      chunkBase +
      Duration(microseconds: (bytes * 1000000 / chunkBytesPerSecond).ceil());
}
