import 'dart:async';
import 'dart:collection';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'photos_library_month_loader.dart';
import 'photos_search_retry_after.dart';

/// Opens a thumbnail byte stream; `PhotosLibraryClient.getAssetThumbnail`.
///
/// The loader cancels [transfer] to stop the call and holds the request's slot
/// until `transfer.released` completes.
typedef PhotosThumbnailFetch = Future<Stream<List<int>>> Function({
  required String assetId,
  required String thumbV,
  required ThumbnailTransfer transfer,
  required bool Function() canSendRequest,
});

/// Confirms a request still belongs to the accepted account, month, body and
/// exact rendition captured when its visible tile asked for a thumbnail.
typedef PhotosThumbnailScopeGuard = bool Function(
  PhotosLibraryAcceptedMonth month,
  PhotosTimelineBucketItem item,
  int ownerGeneration,
);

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
  _Job(
    this.item,
    this.generation,
    this.scope,
    this.ownerGeneration, {
    this.refusals = 0,
  });

  /// Asset rendition that produced the failure.
  final PhotosTimelineBucketItem item;
  final int generation;
  final PhotosLibraryAcceptedMonth? scope;
  final int ownerGeneration;
  final transfer = ThumbnailTransfer();
  bool cancelled = false;
  bool started = false;

  /// How often in a row the rate limit refused this rendition before this job.
  final int refusals;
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
  _Entry(this.item, this.job, this.scope, this.ownerGeneration)
    : thumbV = item.thumbV;

  final PhotosTimelineBucketItem item;
  final String thumbV;
  final PhotosLibraryAcceptedMonth? scope;
  final int ownerGeneration;
  final Object identity = Object();
  _Job? job;
  MemoryImage? image;
  PhotosThumbnailFailure? failure;
  bool failureHandled = false;

  /// Whether a tile on screen still waits for this thumbnail.
  bool wanted = true;
}

/// A terminal thumbnail outcome owned by one accepted month response.
final class PhotosThumbnailOutcome {
  const PhotosThumbnailOutcome._(
    this.item,
    this.scope,
    this.ownerGeneration,
    this.failure,
    this._identity,
  );

  /// The asset rendition that produced the failure.
  final PhotosTimelineBucketItem item;

  /// The accepted month, or null for standalone tile-widget use.
  final PhotosLibraryAcceptedMonth? scope;

  /// Screen refresh identity that initiated this rendition request.
  final int ownerGeneration;

  /// The terminal result.
  final PhotosThumbnailFailure failure;

  final Object _identity;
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
    this.maxImages = 600,
    this.retryAfterCap,
    this.automaticReloadLimit = const Duration(minutes: 1),
    DateTime Function()? now,
  }) : _now = now ?? DateTime.now;

  /// The longest a server's `Retry-After` holds a tile, or null for no cap.
  ///
  /// The Library keeps the server's word as it is; the search screen passes
  /// [photosSearchRetryAfterCap].
  final Duration? retryAfterCap;

  /// The longest `Retry-After` of a rate-limited request the loader waits out
  /// by itself. It then sends nothing until the wait is over and reloads what
  /// is still wanted. A longer wait offers retry; null always does.
  final Duration? automaticReloadLimit;

  /// Refusals in a row after which a thumbnail offers retry.
  static const _maxRefusals = 5;

  /// The most thumbnails kept once loaded. The tiles shown longest ago lose
  /// theirs first; a tile still on screen never does.
  final int maxImages;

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
  PhotosThumbnailScopeGuard? _scopeGuard;
  Timer? _hold;
  DateTime? _holdUntil;

  /// While true, requests not sent yet wait.
  set held(bool value) {
    _held = value;
    if (!value) _pump();
  }

  bool _held = false;

  /// Live requests, including cancelled ones whose cancel has not finished.
  int get inFlight => _inFlight;

  /// Asks for [item]'s thumbnail; repeated demand starts nothing new.
  void demand(
    PhotosTimelineBucketItem item, {
    PhotosLibraryAcceptedMonth? scope,
    int ownerGeneration = 0,
  }) {
    if (_disposed) return;
    if (scope != null && !_isScopeCurrent(scope, item, ownerGeneration)) {
      return;
    }
    final entry = _entries[item.id];
    if (entry != null &&
        entry.thumbV == item.thumbV &&
        identical(entry.scope, scope) &&
        entry.ownerGeneration == ownerGeneration) {
      entry.wanted = true;
      // Shown again: it is now the last to lose its image.
      _entries.remove(item.id);
      _entries[item.id] = entry;
      return;
    }
    _drop(item.id);
    _enqueue(item, scope, ownerGeneration);
  }

  /// Says no tile on screen waits for [item] any more. A request not sent yet
  /// is dropped; one under way finishes, and a finished one stays.
  void release(
    PhotosTimelineBucketItem item, {
    PhotosLibraryAcceptedMonth? scope,
    int ownerGeneration = 0,
  }) {
    if (_disposed) return;
    final entry = _entries[item.id];
    final job = entry?.job;
    if (entry == null ||
        entry.thumbV != item.thumbV ||
        !identical(entry.scope, scope) ||
        entry.ownerGeneration != ownerGeneration) {
      return;
    }
    entry.wanted = false;
    if (job == null || job.started) return;
    _queue.remove(job);
    _drop(item.id);
  }

  /// Binds this loader to its screen's account and accepted-month ownership.
  void bindScopeGuard(PhotosThumbnailScopeGuard guard) => _scopeGuard = guard;

  /// Moves what is loaded from a replaced month body to the one that replaced
  /// it, for the renditions both hold, so that their tiles keep their picture.
  void carry(
    Map<PhotosLibraryAcceptedMonth, PhotosLibraryAcceptedMonth> replaced,
  ) {
    if (_disposed) return;
    for (final MapEntry(key: id, value: entry) in _entries.entries.toList()) {
      final scope = replaced[entry.scope];
      if (scope == null || !scope.containsRendition(id, entry.thumbV)) continue;
      // A request under way belongs to the old body: the tile asks again.
      if (entry.job != null) {
        _drop(id);
        continue;
      }
      _entries[id] = _Entry(entry.item, null, scope, entry.ownerGeneration)
        ..image = entry.image
        ..failure = entry.failure
        ..failureHandled = entry.failureHandled
        ..wanted = entry.wanted;
    }
  }

  /// Forgets the refusals that asked for a sign-in, so that their tiles ask again.
  void forgetRefusals() {
    if (_disposed) return;
    for (final MapEntry(key: id, value: entry) in _entries.entries.toList()) {
      if (entry.failure is PhotosThumbnailReauthenticate) _drop(id);
    }
    notifyListeners();
  }

  /// Cancels and evicts work outside the month loader's retained window.
  /// A denied row remains as a tombstone until its accepted body is replaced,
  /// so a tile cannot re-demand it during the parent's next rebuild.
  void retainAcceptedMonths(
    Map<PhotosLibraryAcceptedMonth, List<PhotosTimelineBucketItem>> months, {
    required int ownerGeneration,
  }) {
    if (_disposed) return;
    for (final pair in _entries.entries.toList()) {
      final id = pair.key;
      final entry = pair.value;
      final scope = entry.scope;
      if (scope == null) continue;
      if (entry.ownerGeneration != ownerGeneration) {
        _drop(id);
        continue;
      }
      final items = months[scope];
      if (items == null) {
        _drop(id);
        continue;
      }
      final retained = scope.containsRendition(id, entry.thumbV);
      if (!retained && entry.failure is! PhotosThumbnailRemoved) _drop(id);
    }
  }

  /// Failures whose original accepted month is still retained.
  Iterable<PhotosThumbnailOutcome> get outcomes => [
    for (final entry in _entries.values)
      if (entry.failure != null && !entry.failureHandled)
        PhotosThumbnailOutcome._(
          entry.item,
          entry.scope,
          entry.ownerGeneration,
          entry.failure!,
          entry.identity,
        ),
  ];

  /// Claims [outcome] so reentrant loader notifications cannot deliver it twice.
  bool markOutcomeHandled(PhotosThumbnailOutcome outcome) {
    final entry = _entries[outcome.item.id];
    if (entry == null ||
        !identical(entry.identity, outcome._identity) ||
        entry.failureHandled) {
      return false;
    }
    entry.failureHandled = true;
    return true;
  }

  /// Retires a failure whose accepted body or rendition is no longer current.
  void discardOutcome(PhotosThumbnailOutcome outcome) {
    final entry = _entries[outcome.item.id];
    if (entry == null || !identical(entry.identity, outcome._identity)) return;
    if (_drop(outcome.item.id)) _notify();
  }

  /// Evicts the decoded denied image while keeping its no-retry tombstone.
  void evictDenied(PhotosThumbnailOutcome outcome) {
    final entry = _entries[outcome.item.id];
    if (entry == null ||
        !identical(entry.identity, outcome._identity) ||
        entry.failure is! PhotosThumbnailRemoved) {
      return;
    }
    _evictImage(entry.image);
    entry.image = null;
  }

  /// The loaded image for [item]'s current thumbnail version, if any.
  ImageProvider? imageFor(
    PhotosTimelineBucketItem item, {
    PhotosLibraryAcceptedMonth? scope,
    int ownerGeneration = 0,
  }) {
    return _entryFor(
      item,
      scope: scope,
      ownerGeneration: ownerGeneration,
    )?.image;
  }

  /// Why [item] has no image, if a request failed.
  PhotosThumbnailFailure? failureFor(
    PhotosTimelineBucketItem item, {
    PhotosLibraryAcceptedMonth? scope,
    int ownerGeneration = 0,
  }) {
    return _entryFor(
      item,
      scope: scope,
      ownerGeneration: ownerGeneration,
    )?.failure;
  }

  /// Requests [item] again after a retryable failure, not before its retryAt.
  void retry(
    PhotosTimelineBucketItem item, {
    PhotosLibraryAcceptedMonth? scope,
    int ownerGeneration = 0,
  }) {
    if (_disposed) return;
    final entry = _entryFor(
      item,
      scope: scope,
      ownerGeneration: ownerGeneration,
    );
    final failure = entry?.failure;
    if (entry == null || failure is! PhotosThumbnailRetryable) {
      return;
    }
    final retryAt = failure.retryAt;
    if (retryAt != null && _now().isBefore(retryAt)) return;
    _drop(item.id);
    _enqueue(item, scope, ownerGeneration);
    notifyListeners();
  }

  _Entry? _entryFor(
    PhotosTimelineBucketItem item, {
    required PhotosLibraryAcceptedMonth? scope,
    required int ownerGeneration,
  }) {
    final entry = _entries[item.id];
    if (entry == null ||
        entry.thumbV != item.thumbV ||
        !identical(entry.scope, scope) ||
        entry.ownerGeneration != ownerGeneration ||
        (scope != null && !_isScopeCurrent(scope, item, ownerGeneration))) {
      return null;
    }
    return entry;
  }

  /// The earliest Retry-After still ahead of [now], if any thumbnail waits.
  DateTime? nextRetryAt(DateTime now) {
    DateTime? earliest;
    for (final entry in _entries.values) {
      final failure = entry.failure;
      final at = failure is PhotosThumbnailRetryable ? failure.retryAt : null;
      if (at == null || !at.isAfter(now)) continue;
      if (earliest == null || at.isBefore(earliest)) earliest = at;
    }
    return earliest;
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
    if (accountKey != _accountKey) _endHold();
    _accountKey = accountKey;
    _fetch = fetch;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _endHold();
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

  void _enqueue(
    PhotosTimelineBucketItem item,
    PhotosLibraryAcceptedMonth? scope,
    int ownerGeneration,
  ) {
    final job = _Job(item, _generation, scope, ownerGeneration);
    _entries[item.id] = _Entry(item, job, scope, ownerGeneration);
    _queue.add(job);
    _pump();
  }

  void _pump() {
    while (!_disposed &&
        !_held &&
        _hold == null &&
        _inFlight < maxInFlight &&
        _queue.isNotEmpty) {
      final job = _queue.removeFirst();
      if (!job.cancelled) unawaited(_run(job));
    }
  }

  /// Sends nothing for [wait], or for longer if an earlier refusal asked so.
  void _holdFor(Duration wait) {
    final until = _now().add(wait);
    if (_holdUntil?.isBefore(until) == false) return;
    _hold?.cancel();
    _holdUntil = until;
    _hold = Timer(wait, () {
      _endHold();
      _pump();
    });
  }

  void _endHold() {
    _hold?.cancel();
    _hold = null;
    _holdUntil = null;
  }

  bool _stale(_Job job) =>
      _disposed ||
      job.cancelled ||
      job.generation != _generation ||
      !_ownsScope(job);

  bool _isScopeCurrent(
    PhotosLibraryAcceptedMonth scope,
    PhotosTimelineBucketItem item,
    int ownerGeneration,
  ) => _scopeGuard?.call(scope, item, ownerGeneration) ?? true;

  bool _ownsScope(_Job job) =>
      job.scope == null ||
      _isScopeCurrent(job.scope!, job.item, job.ownerGeneration);

  Future<void> _run(_Job job) async {
    _inFlight++;
    job.started = true;
    final bytes = BytesBuilder(copy: false);
    Object? error;
    try {
      if (_stale(job)) {
        job.cancel();
        _forget(job);
        _inFlight--;
        _pump();
        return;
      }
      final stream = await _fetch(
        assetId: job.item.id,
        thumbV: job.item.thumbV,
        transfer: job.transfer,
        canSendRequest: () => !_stale(job),
      );
      if (_stale(job)) {
        job.cancel();
        await stream.listen(null).cancel();
      } else {
        job.subscription = stream.listen(
          (chunk) {
            if (_stale(job)) {
              job.cancel();
              return;
            }
            bytes.add(chunk);
          },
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
    if (_stale(job)) {
      _forget(job);
    } else {
      _settle(job, bytes, error);
    }
    _pump();
  }

  /// Lets a tile ask again for a job that ended without an outcome, for example because the
  /// Library was hidden when its turn came; demand would otherwise see the finished job.
  void _forget(_Job job) {
    final entry = _entries[job.item.id];
    if (entry == null || !identical(entry.job, job)) return;
    _entries.remove(job.item.id);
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
    if (error is StubeProblem && _reloadLater(job, entry, error)) return;
    if (error != null) {
      entry.failure = _classify(error);
      entry.failureHandled = false;
      if (entry.failure is PhotosThumbnailRemoved) _evictImage(entry.image);
    } else if (bytes.isEmpty) {
      entry.failure = const PhotosThumbnailRetryable(null);
      entry.failureHandled = false;
    } else {
      entry.image = MemoryImage(bytes.takeBytes());
      entry.failure = null;
      _trimImages();
    }
    _notify();
  }

  void _trimImages() {
    var over =
        _entries.values.where((entry) => entry.image != null).length -
        maxImages;
    if (over <= 0) return;
    for (final pair in _entries.entries.toList()) {
      if (pair.value.image == null || pair.value.wanted) continue;
      _drop(pair.key);
      if (--over == 0) return;
    }
  }

  /// Waits out a rate limit and queues [entry] again if a tile still wants it.
  /// The limit covers the whole app, so every other request waits too.
  bool _reloadLater(_Job job, _Entry entry, StubeProblem problem) {
    final wait = problem.retryAfter;
    final limit = automaticReloadLimit;
    if (problem.type != 'urn:stube:problem:rate-limited' ||
        wait == null ||
        limit == null ||
        wait > limit) {
      return false;
    }
    _holdFor(wait);
    if (!entry.wanted) {
      _entries.remove(job.item.id);
      return true;
    }
    if (job.refusals + 1 >= _maxRefusals) return false;
    final next = _Job(
      job.item,
      job.generation,
      job.scope,
      job.ownerGeneration,
      refusals: job.refusals + 1,
    );
    entry.job = next;
    _queue.addFirst(next);
    return true;
  }

  Duration? _retryAfter(Duration? asked) => retryAfterCap == null
      ? asked
      : clampRetryAfter(asked, cap: retryAfterCap!);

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
        retryAt: switch (_retryAfter(error.retryAfter)) {
          final wait? => _now().add(wait),
          null => null,
        },
      ),
    };
  }
}
