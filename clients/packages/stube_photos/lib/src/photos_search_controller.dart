import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

import 'photos_search_holds.dart';
import 'photos_search_retry_after.dart';

/// Where one search stands, for the screen to draw.
enum PhotosSearchPhase {
  /// Nothing was submitted.
  idle,

  /// The first page of a submitted query is loading.
  loading,

  /// At least one hit is shown.
  results,

  /// The first page was empty and the household's Photos is on.
  noMatches,

  /// The first page was empty and the household's Photos is missing or off.
  disabled,

  /// The server refused access; nothing can be retried.
  denied,

  /// The account must sign in again; the session is not ended.
  reauthenticate,

  /// The first page failed in a way a retry can fix.
  failed,
}

/// One screen's search: the query, the pages loaded for it and the failure of the request that
/// last failed, held in memory only.
///
/// At most one search request is in flight. A failure belongs to the request that raised it: its
/// retry, its wait and its text live here and are replaced by the next submit, never kept by
/// the screen.
class PhotosSearchController extends ChangeNotifier {
  /// Creates the controller over [client], which must read [generation] as its search generation.
  PhotosSearchController({required this.client, DateTime Function()? now})
    : _now = now ?? DateTime.now;

  /// The account-bound client; its `searchGeneration` is [generation].
  final PhotosSearchClient client;

  final DateTime Function() _now;

  final _holds = PhotosSearchHolds();

  /// How many Retry-After waits are remembered, for the tests.
  @visibleForTesting
  int get holdCount => _holds.length;

  int _generation = 0;
  var _phase = PhotosSearchPhase.idle;
  var _query = '';
  final _hits = <PhotosSearchHit>[];
  String? _nextCursor;
  PhotosSearchFailure? _failure;
  PhotosSearchFailure? _pageFailure;
  PhotosSearchPage? _probePage;
  var _loadingMore = false;
  var _invalidCursor = false;
  var _disposed = false;

  /// What a call made now belongs to; a call whose value changed is dropped.
  int get generation => _generation;

  /// The phase to draw.
  PhotosSearchPhase get phase => _phase;

  /// The trimmed query the results belong to; empty while idle.
  String get query => _query;

  /// The hits loaded so far, in the server's order.
  List<PhotosSearchHit> get hits => List.unmodifiable(_hits);

  /// Whether another page can be asked for.
  bool get hasMore => _nextCursor != null;

  /// Whether a next page is loading.
  bool get loadingMore => _loadingMore;

  /// Why the first page failed, for [PhotosSearchPhase.denied], [PhotosSearchPhase.reauthenticate]
  /// and [PhotosSearchPhase.failed].
  PhotosSearchFailure? get failure => _failure;

  /// Why the page after the loaded ones failed; the loaded pages stay.
  PhotosSearchFailure? get pageFailure => _pageFailure;

  /// Whether the server refused the cursor: the results stay, and only a new search helps.
  bool get invalidCursor => _invalidCursor;

  /// Whether a request of this controller is in flight.
  bool get busy =>
      _phase == PhotosSearchPhase.loading || _loadingMore || _probeRetrying;

  var _probeRetrying = false;

  /// Submits [raw] as a new query: trimmed and never empty; a different query still in flight is
  /// replaced, and the same one is left to finish.
  ///
  /// Whatever the old query showed is dropped first, so no result of it survives the submit.
  void submit(String raw) {
    final trimmed = raw.trim();
    if (_disposed || trimmed.isEmpty) return;
    // The query that is loading right now, asked for again: the request in flight is the answer,
    // so nothing is bumped, cleared or announced and it is not restarted.
    if (_phase == PhotosSearchPhase.loading && trimmed == _query) return;
    // A held request sends nothing and cancels nothing; any other query replaces a request still
    // in flight, not queued: its generation is over, so whatever it returns is dropped by the
    // client and by this controller.
    if (_isHeld(PhotosSearchHolds.first(trimmed))) return;
    _generation++;
    _query = trimmed;
    _retained = '';
    _reset();
    _phase = PhotosSearchPhase.loading;
    notifyListeners();
    unawaited(_first());
  }

  /// Repeats the one request that failed: the first page, the probe of an empty first page or the
  /// next page, whichever it was. A failure that cannot be retried repeats nothing.
  void retry() {
    if (_disposed || busy) return;
    if (_probePage?.retryProbe != null && _failure != null) {
      if (_isHeld(PhotosSearchHolds.probe(_query))) return;
      unawaited(_retryProbe());
    } else if (_pageFailure?.retryable ?? false) {
      if (_isHeld(PhotosSearchHolds.page(_query, _nextCursor!))) return;
      unawaited(_page());
    } else if (_phase == PhotosSearchPhase.failed && _failure!.retryable) {
      if (_isHeld(PhotosSearchHolds.first(_query))) return;
      _phase = PhotosSearchPhase.loading;
      _failure = null;
      notifyListeners();
      unawaited(_first());
    }
  }

  /// Asks for the next page, once, when there is one and the last request did not fail.
  void loadMore() {
    if (_disposed ||
        busy ||
        _phase != PhotosSearchPhase.results ||
        _nextCursor == null ||
        _pageFailure != null ||
        _invalidCursor) {
      return;
    }
    if (_isHeld(PhotosSearchHolds.page(_query, _nextCursor!))) return;
    unawaited(_page());
  }

  /// The query whose results [clearResults] dropped, until the next submit, rerun or [clear].
  String get retainedQuery => _retained;

  var _retained = '';

  /// Drops the results, the paging and everything in flight, and remembers the query so it can be
  /// [rerun] once the server confirms again. Nothing of the old results survives.
  void clearResults() {
    if (_disposed) return;
    if (_query.isNotEmpty) _retained = _query;
    _generation++;
    _query = '';
    _reset();
    _phase = PhotosSearchPhase.idle;
    notifyListeners();
  }

  /// A result's image says the session must sign in again: every result goes at once, as for a
  /// search that answers 401, and the account is not signed out.
  ///
  /// [generation] is the one the image belonged to; an image of an older search says nothing about
  /// the results shown now and is ignored.
  void requireReauthentication(int generation) {
    if (_disposed ||
        generation != _generation ||
        _phase != PhotosSearchPhase.results) {
      return;
    }
    _generation++;
    _hits.clear();
    _nextCursor = null;
    _loadingMore = false;
    _pageFailure = null;
    _fail(
      PhotosSearchFailure(
        PhotosSearchFailureKind.reauthenticationRequired,
        StateError('a thumbnail was refused as unauthenticated'),
      ),
    );
    notifyListeners();
  }

  /// Asks the retained query again from the first page, once.
  void rerun() {
    final retained = _retained;
    if (_disposed || retained.isEmpty) return;
    submit(retained);
  }

  /// Drops the results and the query, and everything in flight with them.
  void clear() {
    if (_disposed) return;
    _holds.clear();
    _generation++;
    _query = '';
    _retained = '';
    _reset();
    _phase = PhotosSearchPhase.idle;
    notifyListeners();
  }

  bool _isHeld(PhotosSearchHoldKey key) => _holds.isHeld(key, _now());

  /// Remembers a Retry-After of [failure] for the request [key] that got it, clamped so no wait
  /// outlives [photosSearchRetryAfterCap]; a failure without one holds nothing.
  void _holdFor(PhotosSearchFailure failure, PhotosSearchHoldKey key) {
    final cause = failure.cause;
    _holds.hold(
      key,
      failure.retryAfter ?? (cause is StubeProblem ? cause.retryAfter : null),
      _now(),
    );
  }

  /// Holds the probe of [_query] for the wait its failure asked, unless it already waits: a
  /// probe that was not sent because it waits has no new wait, and the old one never moves.
  void _holdProbe(PhotosSearchFailure failure) {
    final key = PhotosSearchHolds.probe(_query);
    if (_isHeld(key)) return;
    _holdFor(failure, key);
  }

  void _reset() {
    _hits.clear();
    _nextCursor = null;
    _failure = null;
    _pageFailure = null;
    _probePage = null;
    _loadingMore = false;
    _probeRetrying = false;
    _invalidCursor = false;
  }

  Future<void> _first() async {
    final generation = _generation;
    try {
      final query = _query;
      final page = await client.search(
        query: query,
        probeHeldFor: () =>
            _holds.remaining(PhotosSearchHolds.probe(query), _now()),
      );
      if (_stale(generation)) return;
      _hits.addAll(page.hits);
      _nextCursor = page.nextCursor;
      if (page.hits.isNotEmpty) {
        _phase = PhotosSearchPhase.results;
      } else if (page.probeFailure case final probe?) {
        _probePage = page;
        _holdProbe(probe);
        _fail(probe);
      } else {
        _phase = page.emptiness == PhotosSearchEmptiness.disabled
            ? PhotosSearchPhase.disabled
            : PhotosSearchPhase.noMatches;
      }
    } on PhotosSearchFailure catch (failure) {
      if (_stale(generation)) return;
      _holdFor(failure, PhotosSearchHolds.first(_query));
      _fail(failure);
    } on Object catch (error, stack) {
      if (_stale(generation)) return;
      if (_cannotSend(error)) {
        _phase = PhotosSearchPhase.idle;
      } else {
        _fail(_unexpected(error, stack));
      }
    }
    _settled();
  }

  Future<void> _retryProbe() async {
    final generation = _generation;
    final retry = _probePage!.retryProbe!;
    _probeRetrying = true;
    _phase = PhotosSearchPhase.loading;
    _failure = null;
    notifyListeners();
    try {
      final emptiness = await retry();
      if (_stale(generation)) return;
      _probePage = null;
      _phase = emptiness == PhotosSearchEmptiness.disabled
          ? PhotosSearchPhase.disabled
          : PhotosSearchPhase.noMatches;
    } on PhotosSearchFailure catch (failure) {
      if (_stale(generation)) return;
      _holdProbe(failure);
      _fail(failure);
    } on Object catch (error, stack) {
      if (_stale(generation)) return;
      if (_cannotSend(error)) {
        _phase = PhotosSearchPhase.idle;
      } else {
        _fail(_unexpected(error, stack));
      }
    }
    _probeRetrying = false;
    _settled();
  }

  Future<void> _page() async {
    final generation = _generation;
    final cursor = _nextCursor!;
    _loadingMore = true;
    _pageFailure = null;
    notifyListeners();
    try {
      final page = await client.search(query: _query, cursor: cursor);
      if (_stale(generation)) return;
      _hits.addAll(page.hits);
      _nextCursor = page.nextCursor;
    } on PhotosSearchFailure catch (failure) {
      if (_stale(generation)) return;
      if (failure.kind == PhotosSearchFailureKind.invalidCursor) {
        _invalidCursor = true;
        _nextCursor = null;
      } else if (failure.kind == PhotosSearchFailureKind.denied ||
          failure.kind == PhotosSearchFailureKind.reauthenticationRequired) {
        // Access is gone for the whole search, not for one page: nothing stays that the server may
        // no longer show, and whatever is still in flight for it is dropped.
        _generation++;
        _reset();
        _fail(failure);
      } else {
        _holdFor(failure, PhotosSearchHolds.page(_query, cursor));
        _pageFailure = failure;
      }
    } on Object catch (error, stack) {
      if (_stale(generation)) return;
      // Never back to "eligible": a page that could not be asked for waits for the person's Retry.
      _pageFailure = _cannotSend(error)
          ? PhotosSearchFailure(PhotosSearchFailureKind.unavailable, error)
          : _unexpected(error, stack);
    }
    _loadingMore = false;
    _settled();
  }

  /// A call that never left, or went stale: support was lost, or the session or generation
  /// changed. Any other error, a `StateError` of the transport included, is not this.
  bool _cannotSend(Object error) =>
      error is PhotosSearchUnavailable || error is PhotosSearchStale;

  /// An error that is not a request failure is a programming error: it is reported, never
  /// swallowed, and the person gets a retry for the one request instead of a stuck screen or a
  /// paging loop.
  PhotosSearchFailure _unexpected(Object error, StackTrace stack) {
    FlutterError.reportError(
      FlutterErrorDetails(
        exception: error,
        stack: stack,
        library: 'photos search',
        context: ErrorDescription('while reading a search response'),
      ),
    );
    return PhotosSearchFailure(PhotosSearchFailureKind.generic, error);
  }

  void _fail(PhotosSearchFailure failure) {
    _failure = failure;
    _phase = switch (failure.kind) {
      PhotosSearchFailureKind.denied => PhotosSearchPhase.denied,
      PhotosSearchFailureKind.reauthenticationRequired =>
        PhotosSearchPhase.reauthenticate,
      _ => PhotosSearchPhase.failed,
    };
  }

  bool _stale(int generation) => _disposed || generation != _generation;

  void _settled() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _holds.clear();
    _generation++;
    super.dispose();
  }
}
