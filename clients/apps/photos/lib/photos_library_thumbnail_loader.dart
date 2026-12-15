import 'dart:async';
import 'dart:collection';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

/// Opens a thumbnail byte stream; `PhotosLibraryClient.getAssetThumbnail`.
///
/// The loader cancels [transfer] to stop the call and holds the request's slot
/// until `transfer.released` completes.
typedef PhotosThumbnailFetch = Future<Stream<List<int>>> Function({
  required String assetId,
  required String thumbV,
  required ThumbnailTransfer transfer,
});

/// Why a thumbnail has no image.
sealed class PhotosThumbnailFailure {
  const PhotosThumbnailFailure(this.problem);

  /// The server's problem; null for a transport error.
  final StubeProblem? problem;
}

/// The asset is forbidden or gone: the caller removes it and evicts it. Never
/// retried.
final class PhotosThumbnailRemoved extends PhotosThumbnailFailure {
  /// Creates the failure.
  const PhotosThumbnailRemoved(super.problem);
}

/// The tile stays and can be retried on request, not before [retryAt].
final class PhotosThumbnailRetryable extends PhotosThumbnailFailure {
  /// Creates the failure.
  const PhotosThumbnailRetryable(super.problem, {this.retryAt});

  /// The earliest time to retry, from Retry-After.
  final DateTime? retryAt;
}

/// The session is no longer authenticated: a Library-level matter with no
/// per-asset retry.
final class PhotosThumbnailReauthenticate extends PhotosThumbnailFailure {
  /// Creates the failure.
  const PhotosThumbnailReauthenticate(super.problem);
}

class _Job {
  _Job(this.item, this.generation);

  final PhotosTimelineBucketItem item;
  final int generation;
  final transfer = ThumbnailTransfer();
  bool cancelled = false;
  StreamSubscription<List<int>>? subscription;
  final finished = Completer<void>();

  void cancel() {
    cancelled = true;
    transfer.cancel();
    final cancelling = subscription?.cancel();
    if (cancelling == null) return;
    unawaited(cancelling.catchError((Object _) {}).whenComplete(_finish));
  }

  void _finish() {
    if (!finished.isCompleted) finished.complete();
  }
}

class _Entry {
  _Entry(this.thumbV, this.job);

  final String thumbV;
  _Job? job;
  MemoryImage? image;
  PhotosThumbnailFailure? failure;
}

/// Loads Library thumbnails into memory, at most [maxInFlight] at a time.
///
/// Demand repeats freely; work is keyed by account, asset and thumbnail
/// version. A [reset] starts a new generation whose results can never be
/// mixed with the old one's. Bytes live in memory only.
class PhotosLibraryThumbnailLoader extends ChangeNotifier {
  /// Creates a loader for [accountKey] that opens streams with [fetch].
  PhotosLibraryThumbnailLoader({
    required this._accountKey,
    required this._fetch,
    this.maxInFlight = 6,
    DateTime Function()? now,
  }) : _now = now ?? DateTime.now;

  /// The most requests alive at once, counting those still draining a cancel.
  final int maxInFlight;
  final DateTime Function() _now;

  /// The account whose thumbnails this generation holds. Entries are keyed by
  /// asset id; it changes only through [reset], which clears them, so
  /// (account, asset, thumbV) stays unique.
  String get accountKey => _accountKey;
  String _accountKey;
  PhotosThumbnailFetch _fetch;
  final _entries = <String, _Entry>{};
  final _queue = Queue<_Job>();
  int _generation = 0;
  int _inFlight = 0;
  bool _disposed = false;

  /// Live requests, including cancelled ones whose cancel has not finished.
  int get inFlight => _inFlight;

  /// Asks for [item]'s thumbnail; repeated demand starts nothing new.
  void demand(PhotosTimelineBucketItem item) {
    if (_disposed) return;
    final entry = _entries[item.id];
    if (entry != null && entry.thumbV == item.thumbV) return;
    _drop(item.id);
    _enqueue(item);
  }

  /// The loaded image for [item]'s current thumbnail version, if any.
  ImageProvider? imageFor(PhotosTimelineBucketItem item) {
    final entry = _entries[item.id];
    return entry != null && entry.thumbV == item.thumbV ? entry.image : null;
  }

  /// Why [item] has no image, if a request failed.
  PhotosThumbnailFailure? failureFor(PhotosTimelineBucketItem item) {
    final entry = _entries[item.id];
    return entry != null && entry.thumbV == item.thumbV ? entry.failure : null;
  }

  /// Requests [item] again after a retryable failure, not before its retryAt.
  void retry(PhotosTimelineBucketItem item) {
    if (_disposed) return;
    final entry = _entries[item.id];
    final failure = entry?.failure;
    if (entry == null ||
        entry.thumbV != item.thumbV ||
        failure is! PhotosThumbnailRetryable) {
      return;
    }
    final retryAt = failure.retryAt;
    if (retryAt != null && _now().isBefore(retryAt)) return;
    _drop(item.id);
    _enqueue(item);
    notifyListeners();
  }

  /// Forgets [assetId]: its image, failure and queued or active work.
  void evict(String assetId) {
    if (_drop(assetId)) _notify();
  }

  /// Clears every image and invalidates queued or in-flight results.
  void clear() {
    if (_disposed) return;
    _cancelAll();
    _generation++;
    _entries.clear();
    _queue.clear();
    _notify();
  }

  /// Starts a new generation for a new session or refresh generation.
  void reset({
    required String accountKey,
    required PhotosThumbnailFetch fetch,
  }) {
    if (_disposed) return;
    _cancelAll();
    _generation++;
    _accountKey = accountKey;
    _fetch = fetch;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _cancelAll();
    super.dispose();
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  void _cancelAll() {
    for (final entry in _entries.values) {
      entry.job?.cancel();
      _evictImage(entry.image);
    }
    _entries.clear();
    _queue.clear();
  }

  bool _drop(String assetId) {
    final entry = _entries.remove(assetId);
    entry?.job?.cancel();
    _evictImage(entry?.image);
    return entry != null;
  }

  /// Takes a decoded image the loader handed out out of the shared image cache.
  void _evictImage(MemoryImage? image) {
    if (image != null) unawaited(image.evict().catchError((Object _) => false));
  }

  void _enqueue(PhotosTimelineBucketItem item) {
    final job = _Job(item, _generation);
    _entries[item.id] = _Entry(item.thumbV, job);
    _queue.add(job);
    _pump();
  }

  void _pump() {
    while (!_disposed && _inFlight < maxInFlight && _queue.isNotEmpty) {
      final job = _queue.removeFirst();
      if (!job.cancelled) unawaited(_run(job));
    }
  }

  bool _stale(_Job job) =>
      _disposed || job.cancelled || job.generation != _generation;

  Future<void> _run(_Job job) async {
    _inFlight++;
    final bytes = BytesBuilder(copy: false);
    Object? error;
    try {
      final stream = await _fetch(
        assetId: job.item.id,
        thumbV: job.item.thumbV,
        transfer: job.transfer,
      );
      if (job.cancelled) {
        await stream.listen(null).cancel();
      } else {
        job.subscription = stream.listen(
          bytes.add,
          onError: (Object e) {
            error = e;
            job._finish();
          },
          onDone: job._finish,
          cancelOnError: true,
        );
        await job.finished.future;
      }
    } on Object catch (e) {
      error = e;
    }
    // The slot is the transport's, not the stream's: hold it until the SDK
    // reports that nothing of this call remains open.
    await job.transfer.released;
    _inFlight--;
    if (!_stale(job)) _settle(job, bytes, error);
    _pump();
  }

  void _settle(_Job job, BytesBuilder bytes, Object? error) {
    final id = job.item.id;
    final entry = _entries[id];
    if (entry == null || entry.job != job) return;
    entry.job = null;
    if (error is StateError ||
        error is http.RequestAbortedException ||
        error is OwnerAlbumThumbnailRequestDeferred) {
      _entries.remove(id);
      return;
    }
    if (error != null) {
      entry.failure = _classify(error);
      if (entry.failure is PhotosThumbnailRemoved) _evictImage(entry.image);
    } else if (bytes.isEmpty) {
      entry.failure = const PhotosThumbnailRetryable(null);
    } else {
      entry.image = MemoryImage(bytes.takeBytes());
    }
    _notify();
  }

  PhotosThumbnailFailure _classify(Object error) {
    if (error is! StubeProblem) return const PhotosThumbnailRetryable(null);
    return switch (error.type) {
      'urn:stube:problem:unauthenticated' => PhotosThumbnailReauthenticate(
        error,
      ),
      'urn:stube:problem:forbidden' ||
      'urn:stube:problem:not-found' => PhotosThumbnailRemoved(error),
      _ => PhotosThumbnailRetryable(
        error,
        retryAt: error.retryAfter == null
            ? null
            : _now().add(error.retryAfter!),
      ),
    };
  }
}
