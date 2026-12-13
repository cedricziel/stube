/// How long the uploader waits before it gives up on a request.
///
/// A request that runs past its deadline is aborted (its socket closed and its source
/// cancelled) and ends as `timedOut`, which the call recovers from with a `HEAD` under the
/// usual round bound. The defaults suit a phone on a slow link; tests pass tiny values.
final class UploadTimeouts {
  /// Deadlines; each is the default when omitted.
  const UploadTimeouts({
    this.request = const Duration(seconds: 60),
    this.chunkBase = const Duration(seconds: 60),
    this.chunkBytesPerSecond = 32 * 1024,
    this.noProgress = const Duration(seconds: 60),
    this.abortGrace = const Duration(seconds: 15),
  }) : assert(chunkBytesPerSecond > 0, 'a rate is positive');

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

  /// How long to wait for an abort to settle before the call stops waiting for the request
  /// and ends it anyway.
  final Duration abortGrace;

  /// The deadline of an append of [bytes].
  Duration chunk(int bytes) =>
      chunkBase +
      Duration(microseconds: (bytes * 1000000 / chunkBytesPerSecond).ceil());
}
