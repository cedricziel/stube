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
///
/// A person can search by pressing Enter ([submit], at once, and loud about failures) or by
/// typing ([typing], after a pause, and quiet about a wait the server asks for). A typed query
/// replaces the one in flight on the wire, and the results of the previous query stay, marked as
/// updating through [pendingQuery], until the typed query's answer replaces them.
class PhotosSearchController extends ChangeNotifier {
  /// Creates the controller over [client], which must read [generation] as its search generation.
  ///
  /// [typingDelay] is the pause after the last keystroke before a typed query is sent.
  PhotosSearchController({
    required this.client,
    DateTime Function()? now,
    this.typingDelay = typingPause,
    this.signInEnded,
  }) : _now = now ?? DateTime.now;

  /// Whether the sign-in is over, asked when a request is refused: then no
  /// result stays.
  final bool Function()? signInEnded;

  /// The pause after the last keystroke before a typed query is sent.
  static const typingPause = Duration(milliseconds: 200);

  /// The fewest characters a typed query has; under it the results go at once and nothing is sent.
  static const typedMinChars = 2;

  /// The wait before the latest typed text is sent again after a `429` without a usable
  /// `Retry-After`.
  static const quietRetryAfter = Duration(seconds: 2);

  /// The most waits for the server that stay quiet in a row; the next one is shown.
  static const maxQuietWaits = 3;

  /// See [typingPause].
  final Duration typingDelay;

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

  /// Counts requests and clears: a request whose count changed is dropped, and on the wire
  /// closed, even when the results it was for stayed on screen.
  int _requests = 0;
  var _abort = Completer<void>();

  /// The typed query asked for while the results of [_query] stay on screen; null when none.
  String? _pending;

  /// The latest typed text, trimmed, waiting for the pause or for the server's wait.
  var _typed = '';
  Timer? _typingTimer;
  Timer? _resumeTimer;

  /// Until when the server asked typed searches to wait, and what it said.
  DateTime? _pausedUntil;
  PhotosSearchFailure? _pausedFailure;
  var _quietWaits = 0;

  /// The first page in flight, if one is; cleared when its answer is used.
  ({int generation, int requests})? _inFlight;

  bool get _requestInFlight {
    final flying = _inFlight;
    return flying != null && !_stale(flying);
  }

  /// Whether the request in flight was asked for with Enter, so its failure is shown.
  var _loud = true;

  /// Whether Photos is known to be on for the household: an answer that said so, never the
  /// opposite. A Retry, Enter and a loss of confirmation ask again.
  var _photosEnabled = false;

  /// Whether photos were still being read at the last search; null until the server said it.
  bool? _reading;

  /// Whether photos are still being read, so that the results can miss some.
  bool get stillReading => _reading ?? false;

  /// What a call made now belongs to; a call whose value changed is dropped.
  ///
  /// It changes when the results on screen change: a new search that clears them, the typed
  /// answer that replaces them, a clear. A typed query while results stay on screen does not
  /// change it until its answer arrives.
  int get generation => _generation;

  /// The typed query whose answer will replace the results on screen; null unless they are
  /// updating.
  String? get pendingQuery => _pending;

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
      _phase == PhotosSearchPhase.loading ||
      _loadingMore ||
      _probeRetrying ||
      _pending != null;

  var _probeRetrying = false;

  /// Submits [raw] as a new query, at once: trimmed and never empty; a different query still in
  /// flight is replaced, and the same one is left to finish. Whatever the old query showed is
  /// dropped first, so no result of it survives the submit.
  ///
  /// A failure of this query is shown, a server's wait included.
  void submit(String raw) {
    final trimmed = raw.trim();
    if (_disposed || trimmed.isEmpty) return;
    _stopTyping();
    // The query that is loading right now, typed or submitted, asked for again: the request in
    // flight is the answer, so nothing is bumped, cleared or announced and it is not restarted;
    // from now on its failure is shown.
    if ((_requestInFlight || _probeRetrying) &&
        trimmed == (_pending ?? _query)) {
      _loud = true;
      return;
    }
    final wait = _pauseRemaining();
    final held = _pausedFailure;
    if (wait != null && held != null) {
      // Typed searches were waiting for the server: pressing Enter shows why, and sends nothing
      // before it is over.
      _bump();
      _query = trimmed;
      _pending = null;
      _retained = '';
      _reset();
      _fail(
        PhotosSearchFailure(
          PhotosSearchFailureKind.rateLimited,
          held.cause,
          retryAfter: wait,
        ),
      );
      notifyListeners();
      return;
    }
    // A held request sends nothing and cancels nothing; any other query replaces a request still
    // in flight, not queued: its generation is over, so whatever it returns is dropped by the
    // client and by this controller.
    if (_isHeld(PhotosSearchHolds.first(trimmed))) return;
    _bump();
    _query = trimmed;
    _pending = null;
    _retained = '';
    _reset();
    _photosEnabled = false;
    _loud = true;
    _phase = PhotosSearchPhase.loading;
    notifyListeners();
    unawaited(_first(trimmed));
  }

  /// Reports an edit of the search field: the text is searched [typingDelay] after the last edit,
  /// when it is at least [typedMinChars] characters and not the query already shown or loading.
  ///
  /// The results of the previous query stay, marked through [pendingQuery], until this query's
  /// answer replaces them. Under [typedMinChars] characters, or with the field cleared, the
  /// results go at once and nothing is sent. A query that was replaced is closed on the wire.
  /// Texts typed on the way are never kept anywhere.
  void typing(String raw) {
    if (_disposed) return;
    final text = raw.trim();
    if (text.runes.length < typedMinChars) {
      _stopTyping();
      _dropShown();
      return;
    }
    // Unchanged text, such as a keyboard that repeats its last state, sends nothing and leaves
    // a wait for the server running.
    if (text == (_pending ?? _query) &&
        _phase != PhotosSearchPhase.idle &&
        (_typed.isEmpty || _typed == text)) {
      _typed = text;
      return;
    }
    _typed = text;
    _typingTimer?.cancel();
    _resumeTimer?.cancel();
    _typingTimer = Timer(typingDelay, _sendTyped);
  }

  void _sendTyped() {
    _typingTimer = null;
    _resumeTimer = null;
    final text = _typed;
    if (_disposed || text.isEmpty) return;
    final wait = _pauseRemaining();
    if (wait != null) {
      // The server asked for time: the results stay, and the latest text goes after it.
      _resumeTimer = Timer(wait, _sendTyped);
      return;
    }
    // The text already shown, or on its way, is not asked again; one that waited for the server
    // is on no way at all.
    final waiting =
        !_requestInFlight &&
        (_phase == PhotosSearchPhase.loading || _pending != null);
    if (text == (_pending ?? _query) &&
        _phase != PhotosSearchPhase.idle &&
        !waiting) {
      return;
    }
    if (_phase == PhotosSearchPhase.results && _hits.isNotEmpty) {
      // The results stay; only the request in flight is replaced, on the wire too.
      _requests++;
      _abortInFlight();
      _pending = text;
      _nextCursor = null;
      _loadingMore = false;
      _pageFailure = null;
      _invalidCursor = false;
    } else {
      _bump();
      _query = text;
      _pending = null;
      _retained = '';
      _reset();
      _phase = PhotosSearchPhase.loading;
    }
    _loud = false;
    notifyListeners();
    unawaited(_first(text, typed: true));
  }

  /// The field was cleared or went under [typedMinChars]: results, loading and the query go at
  /// once. A wait the server asked for stays.
  void _dropShown() {
    final shown = _phase != PhotosSearchPhase.idle || _pending != null;
    _typed = '';
    _quietWaits = 0;
    if (!shown) return;
    _bump();
    _query = '';
    _pending = null;
    _retained = '';
    _reset();
    _phase = PhotosSearchPhase.idle;
    notifyListeners();
  }

  void _stopTyping() {
    _typed = '';
    _typingTimer?.cancel();
    _typingTimer = null;
    _resumeTimer?.cancel();
    _resumeTimer = null;
  }

  /// How much longer typed searches wait for the server; null when they do not.
  Duration? _pauseRemaining() {
    final until = _pausedUntil;
    if (until == null) return null;
    final left = until.difference(_now());
    if (left <= Duration.zero) {
      _pausedUntil = null;
      return null;
    }
    return left;
  }

  /// Closes the request in flight on the wire and gives the next one its own trigger.
  void _abortInFlight() {
    if (!_abort.isCompleted) _abort.complete();
    _abort = Completer<void>();
  }

  /// Everything shown is over: a new generation for the results, a new request count.
  void _bump() {
    _generation++;
    _requests++;
    _abortInFlight();
  }

  /// Repeats the one request that failed: the first page, the probe of an empty first page or the
  /// next page, whichever it was. A failure that cannot be retried repeats nothing.
  void retry() {
    if (_disposed || busy || _pauseRemaining() != null) return;
    _photosEnabled = false;
    _loud = true;
    if (_refused) {
      // The results stay until the answer replaces them. What the field says now is asked.
      final query = _typed.isEmpty ? _query : _typed;
      if (_isHeld(PhotosSearchHolds.first(query))) return;
      _requests++;
      _abortInFlight();
      _pending = query;
      _nextCursor = null;
      notifyListeners();
      unawaited(_first(query));
    } else if (_probePage?.retryProbe != null && _failure != null) {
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
      unawaited(_first(_query));
    }
  }

  /// Asks for the next page, once, when there is one and the last request did not fail.
  void loadMore() {
    if (_disposed ||
        busy ||
        _phase != PhotosSearchPhase.results ||
        _nextCursor == null ||
        _refused ||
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
    final shown = _pending ?? _query;
    if (shown.isNotEmpty) _retained = shown;
    _stopTyping();
    _photosEnabled = false;
    _bump();
    _query = '';
    _pending = null;
    _reset();
    _phase = PhotosSearchPhase.idle;
    notifyListeners();
  }

  /// A result's image says the session must sign in again: the results stay, as for a later
  /// page that answers 401, and the account is not signed out.
  ///
  /// [generation] is the one the image belonged to; an image of an older search says nothing about
  /// the results shown now and is ignored.
  void requireReauthentication(int generation) {
    if (_disposed ||
        generation != _generation ||
        _phase != PhotosSearchPhase.results) {
      return;
    }
    if (_mayKeep) {
      if (_refused) return;
      _requests++;
      _abortInFlight();
      _keepRefused();
    } else {
      _bump();
      _pending = null;
      _reset();
      _fail(
        PhotosSearchFailure(
          PhotosSearchFailureKind.reauthenticationRequired,
          StateError('a thumbnail was refused as unauthenticated'),
        ),
      );
    }
    notifyListeners();
  }

  bool get _mayKeep => _hits.isNotEmpty && !(signInEnded?.call() ?? false);

  /// Whether the server refused the sign-in, which has not ended, while these
  /// results stay on screen.
  bool get refused => _refused;

  var _refused = false;

  void _keepRefused() {
    _refused = true;
    _pending = null;
    _loadingMore = false;
    _pageFailure = null;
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
    _stopTyping();
    _pausedUntil = null;
    _pausedFailure = null;
    _quietWaits = 0;
    _photosEnabled = false;
    _bump();
    _query = '';
    _pending = null;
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
    _refused = false;
  }

  /// The first page of [query]. A [typed] query that fails with a wait from the server stays
  /// quiet: what is on screen stays, and the latest typed text is sent again after the wait.
  Future<void> _first(String query, {bool typed = false}) async {
    final token = _token;
    _inFlight = token;
    try {
      final page = await client.search(
        query: query,
        probeHeldFor: () =>
            _holds.remaining(PhotosSearchHolds.probe(query), _now()),
        abortTrigger: _abort.future,
        photosKnownEnabled: typed && _photosEnabled,
      );
      if (_stale(token)) return;
      _inFlight = null;
      _settleQuery(query);
      _pausedUntil = null;
      _quietWaits = 0;
      _refused = false;
      _hits.addAll(page.hits);
      _nextCursor = page.nextCursor;
      if (page.hits.isNotEmpty) {
        _photosEnabled = true;
        _phase = PhotosSearchPhase.results;
      } else if (page.probeFailure case final probe?) {
        _probePage = page;
        _holdProbe(probe);
        _fail(probe);
      } else {
        _photosEnabled = page.emptiness == PhotosSearchEmptiness.noMatches;
        _phase = page.emptiness == PhotosSearchEmptiness.disabled
            ? PhotosSearchPhase.disabled
            : PhotosSearchPhase.noMatches;
      }
      unawaited(_askReading());
    } on PhotosSearchFailure catch (failure) {
      if (_stale(token)) return;
      _inFlight = null;
      _holdFor(failure, PhotosSearchHolds.first(query));
      if (_waitQuietly(failure, query, typed: typed)) return;
      if (_mayKeep &&
          (failure.kind == PhotosSearchFailureKind.reauthenticationRequired ||
              _refused && failure.kind != PhotosSearchFailureKind.denied)) {
        _keepRefused();
        _settled();
        return;
      }
      _settleQuery(query);
      _fail(failure);
    } on Object catch (error, stack) {
      if (_stale(token)) return;
      _inFlight = null;
      _settleQuery(query);
      if (_cannotSend(error)) {
        _phase = PhotosSearchPhase.idle;
      } else {
        _fail(_unexpected(error, stack));
      }
    }
    _settled();
  }

  /// Asks whether photos are still being read, after each search until the server says that they
  /// are not: the first reading does not start again. The results are complete without the
  /// answer, so a failure shows nothing and the next search asks again.
  Future<void> _askReading() async {
    if (_reading == false) return;
    final bool reading;
    try {
      reading = await client.stillReading();
    } on Object {
      return;
    }
    if (_disposed || reading == _reading) return;
    _reading = reading;
    notifyListeners();
  }

  /// A typed query the server asked to wait for: nothing is shown, the results stay, and the
  /// latest typed text goes after the wait. False when the failure is for the person to see.
  bool _waitQuietly(
    PhotosSearchFailure failure,
    String query, {
    required bool typed,
  }) {
    if (!typed ||
        _loud ||
        failure.kind != PhotosSearchFailureKind.rateLimited ||
        _quietWaits >= maxQuietWaits ||
        _typed.isEmpty) {
      return false;
    }
    final cause = failure.cause;
    final asked =
        clampRetryAfter(
          failure.retryAfter ??
              (cause is StubeProblem ? cause.retryAfter : null),
        ) ??
        Duration.zero;
    final wait = asked > Duration.zero ? asked : quietRetryAfter;
    _quietWaits++;
    _pausedUntil = _now().add(wait);
    _pausedFailure = failure;
    _resumeTimer?.cancel();
    _resumeTimer = Timer(wait, _sendTyped);
    // The request is over; what the person sees stays as it was, and a text typed meanwhile
    // replaces the wait. The text sent after it is the latest one.
    _settled();
    return true;
  }

  /// An answer or a failure for [query] is final: the results of the previous query are gone and
  /// [query] is the one on screen.
  void _settleQuery(String query) {
    if (_pending != null) {
      _hits.clear();
      _bump();
      _pending = null;
    }
    _query = query;
  }

  Future<void> _retryProbe() async {
    final token = _token;
    final retry = _probePage!.retryProbe!;
    _probeRetrying = true;
    _phase = PhotosSearchPhase.loading;
    _failure = null;
    notifyListeners();
    try {
      final emptiness = await retry();
      if (_stale(token)) return;
      _probePage = null;
      _photosEnabled = emptiness == PhotosSearchEmptiness.noMatches;
      _phase = emptiness == PhotosSearchEmptiness.disabled
          ? PhotosSearchPhase.disabled
          : PhotosSearchPhase.noMatches;
    } on PhotosSearchFailure catch (failure) {
      if (_stale(token)) return;
      _holdProbe(failure);
      _fail(failure);
    } on Object catch (error, stack) {
      if (_stale(token)) return;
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
    final token = _token;
    final cursor = _nextCursor!;
    _loadingMore = true;
    _pageFailure = null;
    notifyListeners();
    try {
      final page = await client.search(
        query: _query,
        cursor: cursor,
        abortTrigger: _abort.future,
      );
      if (_stale(token)) return;
      _hits.addAll(page.hits);
      _nextCursor = page.nextCursor;
    } on PhotosSearchFailure catch (failure) {
      if (_stale(token)) return;
      if (failure.kind == PhotosSearchFailureKind.invalidCursor) {
        _invalidCursor = true;
        _nextCursor = null;
      } else if (failure.kind ==
              PhotosSearchFailureKind.reauthenticationRequired &&
          _mayKeep) {
        _keepRefused();
      } else if (failure.kind == PhotosSearchFailureKind.denied ||
          failure.kind == PhotosSearchFailureKind.reauthenticationRequired) {
        // Access is gone for the whole search, not for one page: nothing stays that the server may
        // no longer show, and whatever is still in flight for it is dropped.
        _bump();
        _reset();
        _fail(failure);
      } else {
        _holdFor(failure, PhotosSearchHolds.page(_query, cursor));
        _pageFailure = failure;
      }
    } on Object catch (error, stack) {
      if (_stale(token)) return;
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

  ({int generation, int requests}) get _token =>
      (generation: _generation, requests: _requests);

  bool _stale(({int generation, int requests}) token) =>
      _disposed ||
      token.generation != _generation ||
      token.requests != _requests;

  void _settled() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _stopTyping();
    _holds.clear();
    _bump();
    super.dispose();
  }
}
