import 'dart:async';
import 'dart:collection';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

/// Reads the server's ordered index of complete Photos timeline months.
typedef PhotosLibraryReadBuckets = Future<PhotosTimelineBucketList> Function();

/// Reads the complete server body for one month key.
typedef PhotosLibraryReadMonth = Future<PhotosTimelineBucketContents> Function(
  String key,
);

/// Loads and retains the months in view and the nearest month on each side.
///
/// This object owns month requests and in-memory item bodies only. It does not
/// build widgets, group days, request images, or interpret authorization.
class PhotosLibraryMonthLoader extends ChangeNotifier {
  /// Creates a loader from the signed-in Library client and lifecycle guards.
  PhotosLibraryMonthLoader({
    required this.readBuckets,
    required this.readMonth,
    required this.isSessionCurrent,
    required this.refreshGeneration,
  });

  /// Maximum number of month-content requests sent at once.
  static const maxConcurrentMonthRequests = 3;

  /// Revalidates the ordered bucket index and loads the newest available month.
  ///
  /// Calls in one session and refresh generation share an index request. A
  /// newer refresh generation supersedes an older pending request.
  Future<void> loadLatest() {
    if (_disposed) return Future<void>.value();
    if (!isSessionCurrent()) {
      clear();
      return Future<void>.value();
    }
    final refresh = refreshGeneration();
    final pending = _indexRequest;
    if (pending != null &&
        pending.generation == _generation &&
        pending.refreshGeneration == refresh) {
      return pending.completer.future;
    }

    _paused = false;
    final generation = ++_generation;
    _contextGeneration = generation;
    _contextRefreshGeneration = refresh;
    _invalidateMonthAttempts();
    _completeIndexRequest();
    final request = _IndexRequest(generation, refresh);
    _indexRequest = request;
    _loadingIndex = true;
    _indexError = null;
    _notify();
    if (!_ownsIndexRequest(request) ||
        !_isCurrent(request.generation, request.refreshGeneration)) {
      _completeIndexRequest(request);
      return request.completer.future;
    }
    unawaited(_loadIndex(request));
    return request.completer.future;
  }

  /// Takes the current refresh request for what is accepted, so that it stays shown while a
  /// fresh index is read beside it. [carry] is told which body replaced which.
  void adoptRefresh({
    required void Function(
      Map<PhotosLibraryAcceptedMonth, PhotosLibraryAcceptedMonth> replaced,
    )
    carry,
  }) {
    final refresh = refreshGeneration();
    if (_disposed ||
        _indexRequest != null ||
        _contextGeneration != _generation ||
        _contextRefreshGeneration == refresh) {
      return;
    }
    _invalidateMonthAttempts();
    _contextRefreshGeneration = refresh;
    final replaced = <PhotosLibraryAcceptedMonth, PhotosLibraryAcceptedMonth>{};
    for (final MapEntry(key: key, value: previous)
        in _acceptedMonths.entries.toList()) {
      final accepted = PhotosLibraryAcceptedMonth._(
        this,
        key,
        previous.bodyGeneration,
        previous._generation,
        refresh,
        previous.serverWasEmpty,
      );
      _acceptedMonths[key] = accepted;
      final counts = _acceptedRenditionCounts.remove(previous);
      if (counts != null) _acceptedRenditionCounts[accepted] = counts;
      replaced[previous] = accepted;
    }
    carry(replaced);
    _notify();
  }

  /// Reads the index, and the bodies of the retained months whose tag changed,
  /// beside what is shown, which is not touched. Null when there is nothing to
  /// look beside; a failed read is thrown. [applyLook] shows the result.
  Future<PhotosLibraryStagedLook?> stageLook() async {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    bool current() =>
        generation != null &&
        refresh != null &&
        _indexRequest == null &&
        _isContextCurrent(generation, refresh);
    if (!current() || _indexError != null) return null;
    final buckets = _Buckets.of(await readBuckets());
    if (!current()) return null;
    final stale = _retainedIn(buckets.keys)
        .where((key) => !_stillLoaded(key, buckets))
        .toList();
    final bodies = <String, PhotosTimelineBucketContents>{};
    for (var i = 0; i < stale.length; i += maxConcurrentMonthRequests) {
      await Future.wait([
        for (final key in stale.skip(i).take(maxConcurrentMonthRequests))
          readMonth(key).then((contents) => bodies[key] = contents),
      ], eagerError: true);
      if (!current()) return null;
    }
    return PhotosLibraryStagedLook._(generation!, refresh!, buckets, bodies);
  }

  /// Shows [look] in one step. A month whose tag did not change keeps its
  /// accepted body; [carry] is told which body replaced which before anyone
  /// else hears of the change. False when [look] no longer fits what is shown,
  /// so that it has to be read again.
  bool applyLook(
    PhotosLibraryStagedLook look, {
    void Function(
      Map<PhotosLibraryAcceptedMonth, PhotosLibraryAcceptedMonth> replaced,
    )?
    carry,
  }) {
    if (_indexRequest != null ||
        !_isContextCurrent(look._generation, look._refreshGeneration)) {
      return false;
    }
    final buckets = look._buckets;
    // The person may have moved to a loaded month that changed and was not read.
    if (_retainedIn(buckets.keys).any(
      (key) =>
          _loadedMonths.containsKey(key) &&
          !_stillLoaded(key, buckets) &&
          !look._bodies.containsKey(key),
    )) {
      return false;
    }
    for (final request in _pendingByKey.values.toList()) {
      final key = request.key;
      if (!buckets.keys.contains(key) || look._bodies.containsKey(key)) {
        _retireRequest(request);
      }
    }
    _moveView(buckets.keys);
    final replaced = <PhotosLibraryAcceptedMonth, PhotosLibraryAcceptedMonth>{};
    _setIndex(buckets);
    for (final MapEntry(key: key, value: contents) in look._bodies.entries) {
      final previous = _acceptedMonths[key];
      final accepted = _accept(
        key,
        contents,
        look._generation,
        look._refreshGeneration,
      );
      if (previous != null) replaced[previous] = accepted;
    }
    _pruneRetainedData();
    carry?.call(replaced);
    _notify();
    return true;
  }

  /// Whether the loaded body is the one [buckets] names, by the body's own tag:
  /// the index's tag may be older than a body read after it.
  bool _stillLoaded(String key, _Buckets buckets) =>
      _loadedMonths.containsKey(key) &&
      !_monthErrors.containsKey(key) &&
      _bodyEtags[key] != null &&
      _bodyEtags[key] == buckets.etags[key];

  /// The months of [keys] that the current view and kept set retain.
  Iterable<String> _retainedIn(List<String> keys) {
    final view = _viewIn(keys);
    final first = view == null ? 0 : keys.indexOf(view.$1);
    final last = view == null ? -1 : keys.indexOf(view.$2);
    return [
      for (var i = 0; i < keys.length; i++)
        if (_kept.contains(keys[i]) ||
            (view != null && i >= first - 1 && i <= last + 1))
          keys[i],
    ];
  }

  /// The newest and oldest month in view once [keys] is the index.
  (String, String)? _viewIn(List<String> keys) {
    if (keys.isEmpty) return null;
    final previous = _activeMonthKey;
    if (previous == null || !keys.contains(previous)) {
      return (keys.first, keys.first);
    }
    final oldest = _oldestMonthInView;
    return oldest == null || keys.indexOf(oldest) < keys.indexOf(previous)
        ? (previous, previous)
        : (previous, oldest);
  }

  void _moveView(List<String> keys) {
    final view = _viewIn(keys);
    _activeMonthKey = view?.$1;
    _oldestMonthInView = view?.$2;
  }

  void _setIndex(_Buckets buckets) {
    _monthKeys = List.unmodifiable(buckets.keys);
    _counts
      ..clear()
      ..addAll(buckets.counts);
  }

  PhotosLibraryAcceptedMonth _accept(
    String key,
    PhotosTimelineBucketContents contents,
    int generation,
    int refresh,
  ) {
    final items = List<PhotosTimelineBucketItem>.unmodifiable(contents.items);
    final etag = photosTimelineBucketEtag(contents);
    if (etag == null) {
      _bodyEtags.remove(key);
    } else {
      _bodyEtags[key] = etag;
    }
    final previous = _acceptedMonths[key];
    if (previous != null) _acceptedRenditionCounts.remove(previous);
    _loadedMonths[key] = items;
    final accepted = PhotosLibraryAcceptedMonth._(
      this,
      key,
      _nextBodyGeneration++,
      generation,
      refresh,
      items.isEmpty,
    );
    _acceptedMonths[key] = accepted;
    _acceptedRenditionCounts[accepted] = _countRenditions(items);
    _monthErrors.remove(key);
    return accepted;
  }

  /// Says the months from [newest] down to [oldest] are in view, and requests
  /// them and the month on each side. A month whose read failed is left to an
  /// explicit [loadMonth].
  Future<void> showMonths(String newest, String oldest) {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    if (generation == null ||
        refresh == null ||
        !_isCurrent(generation, refresh)) {
      return Future<void>.value();
    }
    if (_hasUnacceptedIndex) {
      return _waitForIndexAcceptance(
        generation,
        refresh,
      ).then((_) => _showInCurrentIndex(newest, oldest, generation, refresh));
    }
    return _showInCurrentIndex(newest, oldest, generation, refresh);
  }

  Future<void> _showInCurrentIndex(
    String newest,
    String oldest,
    int generation,
    int refresh,
  ) {
    if (!_hasCapturedContext(generation, refresh) ||
        _hasUnacceptedIndex ||
        _indexError != null) {
      return Future<void>.value();
    }
    final first = _monthKeys.indexOf(newest);
    final last = _monthKeys.indexOf(oldest);
    if (first < 0 || last < first) {
      return Future<void>.error(
        ArgumentError.value('$newest..$oldest', 'months'),
      );
    }
    _activeMonthKey = newest;
    _oldestMonthInView = oldest;
    _pruneRetainedData();
    _notify();
    // Those in view go first; the neighbors wait behind them.
    return Future.wait<void>([
      for (final key in [
        ..._monthKeys.getRange(first, last + 1),
        if (first > 0) _monthKeys[first - 1],
        if (last + 1 < _monthKeys.length) _monthKeys[last + 1],
      ])
        if (!_monthErrors.containsKey(key))
          _requestMonth(key, generation, refresh),
    ]);
  }

  /// Makes [key] the only month in view and requests its body if it is not
  /// loaded.
  Future<void> activateMonth(String key) {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    if (generation == null ||
        refresh == null ||
        !_isCurrent(generation, refresh)) {
      return Future<void>.value();
    }
    if (_hasUnacceptedIndex) {
      return _activateMonthAfterIndex(key, generation, refresh);
    }
    return _activateMonthInCurrentIndex(key, generation, refresh);
  }

  Future<void> _activateMonthAfterIndex(
    String key,
    int generation,
    int refresh,
  ) async {
    await _waitForIndexAcceptance(generation, refresh);
    await _activateMonthInCurrentIndex(key, generation, refresh);
  }

  Future<void> _activateMonthInCurrentIndex(
    String key,
    int generation,
    int refresh,
  ) {
    if (!_hasCapturedContext(generation, refresh) ||
        _hasUnacceptedIndex ||
        _indexError != null) {
      return Future<void>.value();
    }
    if (!_containsMonth(key)) {
      return Future<void>.error(ArgumentError.value(key, 'key'));
    }
    _showOnly(key);
    if (!_hasCapturedContext(generation, refresh) ||
        _hasUnacceptedIndex ||
        _indexError != null ||
        !_containsMonth(key)) {
      return Future<void>.value();
    }
    return _requestMonth(key, generation, refresh);
  }

  /// Keeps these months loaded wherever the view goes, such as the month with
  /// selected or open photos.
  set keptMonths(Set<String> keys) {
    if (_disposed || setEquals(keys, _kept)) return;
    _kept = keys;
    final held = _loadedMonths.length + _monthErrors.length;
    final pending = _pendingByKey.length;
    _pruneRetainedData();
    if (held != _loadedMonths.length + _monthErrors.length ||
        pending != _pendingByKey.length) {
      _notify();
    }
  }

  /// Sends no month request until [resumeMonthReads] or [loadLatest], for a
  /// server that asked to wait. Requests not sent yet are dropped.
  void pauseMonthReads() {
    _paused = true;
    for (final request in _pendingByKey.values.toList()) {
      if (!request.dispatched) _retireRequest(request);
    }
  }

  /// While true, month requests wait in line instead of being sent.
  set held(bool value) {
    _held = value;
    if (!value) _pumpRequests();
  }

  bool _held = false;

  /// Sends month requests again, starting with the months in view.
  void resumeMonthReads() {
    if (_disposed || !_paused) return;
    _paused = false;
    final newest = _activeMonthKey;
    final oldest = _oldestMonthInView;
    if (newest != null && oldest != null) {
      unawaited(showMonths(newest, oldest));
    }
  }

  /// Requests the next older month after [key], without changing the active
  /// month when that month is already retained.
  Future<void> loadOlderThan(String key) {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    if (generation == null ||
        refresh == null ||
        !_isCurrent(generation, refresh)) {
      return Future<void>.value();
    }
    if (_hasUnacceptedIndex) {
      return _loadOlderAfterIndex(key, generation, refresh);
    }
    return _loadOlderInCurrentIndex(key, generation, refresh);
  }

  Future<void> _loadOlderAfterIndex(
    String key,
    int generation,
    int refresh,
  ) async {
    await _waitForIndexAcceptance(generation, refresh);
    await _loadOlderInCurrentIndex(key, generation, refresh);
  }

  Future<void> _loadOlderInCurrentIndex(
    String key,
    int generation,
    int refresh,
  ) {
    if (!_hasCapturedContext(generation, refresh) ||
        _hasUnacceptedIndex ||
        _indexError != null) {
      return Future<void>.value();
    }
    final index = _monthKeys.indexOf(key);
    if (index < 0 || index + 1 >= _monthKeys.length) {
      return Future<void>.value();
    }
    final olderKey = _monthKeys[index + 1];
    if (!_isRetained(olderKey)) {
      _showOnly(key);
      if (!_hasCapturedContext(generation, refresh) ||
          _hasUnacceptedIndex ||
          _indexError != null ||
          _monthKeys.indexOf(key) + 1 != _monthKeys.indexOf(olderKey)) {
        return Future<void>.value();
      }
    }
    return _requestMonth(olderKey, generation, refresh);
  }

  /// Requests [key] when it is a month in view or a neighbor of one.
  /// Repeating a pending request for the same key returns the same future.
  Future<void> loadMonth(String key) {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    if (generation == null ||
        refresh == null ||
        !_isCurrent(generation, refresh)) {
      return Future<void>.value();
    }
    if (_hasUnacceptedIndex) {
      return _loadMonthAfterIndex(key, generation, refresh);
    }
    return _loadMonthInCurrentIndex(key, generation, refresh);
  }

  Future<void> _loadMonthAfterIndex(
    String key,
    int generation,
    int refresh,
  ) async {
    await _waitForIndexAcceptance(generation, refresh);
    await _loadMonthInCurrentIndex(key, generation, refresh);
  }

  Future<void> _loadMonthInCurrentIndex(
    String key,
    int generation,
    int refresh,
  ) {
    if (!_hasCapturedContext(generation, refresh) ||
        _hasUnacceptedIndex ||
        _indexError != null) {
      return Future<void>.value();
    }
    if (!_containsMonth(key)) {
      return Future<void>.error(ArgumentError.value(key, 'key'));
    }
    return _requestMonth(key, generation, refresh);
  }

  /// Clears all cached months and invalidates outstanding results.
  void clear() {
    if (_disposed) return;
    _resetState();
    _notify();
  }

  /// Captures the currently accepted [key] body for an item-level result.
  ///
  /// The capture is valid only while this exact month body and loader
  /// generation remain current. Thumbnail results use it to remove an item
  /// without allowing an old request to mutate a refreshed or replaced month.
  PhotosLibraryAcceptedMonth? captureAcceptedMonth(String key) {
    final items = _loadedMonths[key];
    final accepted = _acceptedMonths[key];
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    if (items == null ||
        accepted == null ||
        generation == null ||
        refresh == null ||
        !_isContextCurrent(generation, refresh)) {
      return null;
    }
    return accepted;
  }

  /// Accepted bodies that the loader still retains.
  Map<PhotosLibraryAcceptedMonth, List<PhotosTimelineBucketItem>>
  get acceptedMonths {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    if (generation == null ||
        refresh == null ||
        !_isContextCurrent(generation, refresh)) {
      return const {};
    }
    final result =
        <PhotosLibraryAcceptedMonth, List<PhotosTimelineBucketItem>>{};
    for (final key in _monthKeys) {
      final accepted = _acceptedMonths[key];
      final items = _loadedMonths[key];
      if (accepted != null && items != null && _isRetained(key)) {
        result[accepted] = items;
      }
    }
    return Map.unmodifiable(result);
  }

  /// Whether this exact server response still owns a retained month.
  bool isAcceptedMonth(PhotosLibraryAcceptedMonth accepted) =>
      identical(accepted._loader, this) &&
      identical(_acceptedMonths[accepted.key], accepted) &&
      _loadedMonths.containsKey(accepted.key) &&
      _isRetained(accepted.key) &&
      _isContextCurrent(accepted._generation, accepted._refreshGeneration) &&
      _contextGeneration == accepted._generation &&
      _contextRefreshGeneration == accepted._refreshGeneration;

  /// Whether [item]'s exact rendition is still in the accepted server body.
  bool containsAcceptedItem(
    PhotosLibraryAcceptedMonth accepted,
    PhotosTimelineBucketItem item,
  ) => containsAcceptedRendition(accepted, item.id, item.thumbV);

  /// Whether this exact accepted body still contains an asset rendition.
  /// Lookup is constant time after the body is accepted.
  bool containsAcceptedRendition(
    PhotosLibraryAcceptedMonth accepted,
    String assetId,
    String thumbV,
  ) {
    if (!isAcceptedMonth(accepted)) return false;
    return _acceptedRenditionCounts[accepted]?.containsKey((assetId, thumbV)) ??
        false;
  }

  /// Number of distinct exact renditions indexed for [accepted].
  @visibleForTesting
  int? indexedRenditionCount(PhotosLibraryAcceptedMonth accepted) =>
      _acceptedRenditionCounts[accepted]?.length;

  /// Whether the accepted server response, before item-level denials, was empty.
  bool isServerEmptyMonth(String key) =>
      _acceptedMonths[key]?.serverWasEmpty == true &&
      isAcceptedMonth(_acceptedMonths[key]!);

  /// Removes [item] only from the exact accepted server response captured by
  /// [accepted]. The token remains valid for sibling denials from that response.
  /// Returns false when a refresh, session switch, prune, or newer body superseded it.
  bool removeAcceptedItem(
    PhotosLibraryAcceptedMonth accepted,
    PhotosTimelineBucketItem item,
  ) {
    if (!containsAcceptedItem(accepted, item)) return false;
    final current = _loadedMonths[accepted.key]!;
    final index = current.indexWhere(
      (candidate) => candidate.id == item.id && candidate.thumbV == item.thumbV,
    );
    if (index < 0) return false;
    _removeAcceptedRendition(accepted, item.id, item.thumbV);
    _loadedMonths[accepted.key] = List.unmodifiable(<PhotosTimelineBucketItem>[
      ...current.take(index),
      ...current.skip(index + 1),
    ]);
    _notify();
    return true;
  }

  /// Current server-ordered month keys.
  List<String> get monthKeys => List.unmodifiable(_monthKeys);

  /// How many photos the month index counts for [key].
  int countOf(String key) => _counts[key] ?? 0;

  /// Loaded item bodies keyed in the server's month order.
  Map<String, List<PhotosTimelineBucketItem>> get loadedMonths {
    final ordered = <String, List<PhotosTimelineBucketItem>>{};
    for (final key in _monthKeys) {
      final items = _loadedMonths[key];
      if (items != null && _isRetained(key)) {
        ordered[key] = items;
      }
    }
    return Map.unmodifiable(ordered);
  }

  /// Errors from the most recent request for a month.
  Map<String, Object> get monthErrors => Map.unmodifiable(_monthErrors);

  /// Error from the last bucket-index request, if it failed.
  Object? get indexError => _indexError;

  /// The newest month in view.
  String? get activeMonthKey => _activeMonthKey;

  /// Whether the bucket index is currently loading.
  bool get isLoadingIndex => _loadingIndex;

  /// Number of month-content requests currently on the transport.
  int get inFlightMonthRequests => _activeRequests.length;

  /// Whether a month request is currently on the transport.
  bool isLoadingMonth(String key) =>
      _activeRequests.any((request) => request.key == key);

  /// Callback that reads the server's ordered month index.
  final PhotosLibraryReadBuckets readBuckets;

  /// Callback that reads one complete server month body.
  final PhotosLibraryReadMonth readMonth;

  /// Whether this loader still belongs to the active signed-in session.
  final bool Function() isSessionCurrent;

  /// The current Library refresh generation.
  final int Function() refreshGeneration;

  List<String> _monthKeys = [];
  final _counts = <String, int>{};
  final _bodyEtags = <String, String>{};
  Set<String> _kept = const {};
  bool _paused = false;
  final _loadedMonths = <String, List<PhotosTimelineBucketItem>>{};
  final _acceptedMonths = <String, PhotosLibraryAcceptedMonth>{};
  final _acceptedRenditionCounts =
      <PhotosLibraryAcceptedMonth, Map<(String, String), int>>{};
  var _nextBodyGeneration = 0;
  final _monthErrors = <String, Object>{};
  final _pendingByKey = <String, _MonthRequest>{};
  final Queue<_MonthRequest> _waiting = Queue<_MonthRequest>();
  final Set<_MonthRequest> _activeRequests = {};
  _IndexRequest? _indexRequest;
  String? _activeMonthKey;
  String? _oldestMonthInView;
  Object? _indexError;
  int _generation = 0;
  int? _contextGeneration;
  int? _contextRefreshGeneration;
  bool _loadingIndex = false;
  bool _disposed = false;

  Future<void> _loadIndex(_IndexRequest request) async {
    try {
      final result = await readBuckets();
      if (!_ownsCurrentIndexRequest(request)) return;
      final buckets = _Buckets.of(result);
      _moveView(buckets.keys);
      _setIndex(buckets);
      _indexError = null;
      _loadedMonths.clear();
      _acceptedMonths.clear();
      _acceptedRenditionCounts.clear();
      _monthErrors.clear();
      _loadingIndex = false;
      _pruneRetainedData();
      _settleIndexRequest(request);
      _notify();
      if (!_hasCapturedContext(request.generation, request.refreshGeneration)) {
        return;
      }
      final active = _activeMonthKey;
      if (active != null) {
        final first = _monthKeys.indexOf(active);
        final last = _monthKeys.indexOf(_oldestMonthInView!);
        await Future.wait([
          for (final key in _monthKeys.getRange(first, last + 1))
            _requestMonth(
              key,
              request.generation,
              request.refreshGeneration,
              force: true,
            ),
        ]);
      }
    } on Object catch (error) {
      if (_ownsCurrentIndexRequest(request)) {
        _indexError = error;
        _loadingIndex = false;
        _settleIndexRequest(request);
        _notify();
      }
    } finally {
      if (identical(_indexRequest, request)) {
        _indexRequest = null;
        _loadingIndex = false;
        _settleIndexRequest(request);
        _notify();
      }
      _completeIndexRequest(request);
    }
  }

  Future<void> _requestMonth(
    String key,
    int generation,
    int refresh, {
    bool force = false,
  }) {
    if (!_isCurrent(generation, refresh) || !_isRetained(key) || _paused) {
      return Future<void>.value();
    }
    if (!force &&
        _loadedMonths.containsKey(key) &&
        !_monthErrors.containsKey(key)) {
      return Future<void>.value();
    }
    final pending = _pendingByKey[key];
    if (pending != null && pending.generation == generation) {
      return pending.completer.future;
    }
    _monthErrors.remove(key);
    final request = _MonthRequest(key, generation, refresh);
    _pendingByKey[key] = request;
    _waiting.addLast(request);
    _notify();
    if (!identical(_pendingByKey[key], request) ||
        !_isCurrent(generation, refresh) ||
        !_isRetained(key)) {
      _retireRequest(request);
      return request.completer.future;
    }
    _pumpRequests();
    return request.completer.future;
  }

  void _pumpRequests() {
    while (!_disposed &&
        !_held &&
        _activeRequests.length < maxConcurrentMonthRequests &&
        _waiting.isNotEmpty) {
      final request = _waiting.removeFirst();
      if (!identical(_pendingByKey[request.key], request)) continue;
      if (!_isCurrent(request.generation, request.refreshGeneration) ||
          !_isRetained(request.key)) {
        _completeRequest(request);
        continue;
      }
      _activeRequests.add(request);
      _notify();
      if (!identical(_pendingByKey[request.key], request) ||
          !_isCurrent(request.generation, request.refreshGeneration) ||
          !_isRetained(request.key)) {
        _activeRequests.remove(request);
        _retireRequest(request);
        continue;
      }
      request.dispatched = true;
      unawaited(_runMonth(request));
    }
  }

  Future<void> _runMonth(_MonthRequest request) async {
    try {
      final contents = await readMonth(request.key);
      if (_ownsCurrentMonthRequest(request) && _isRetained(request.key)) {
        _accept(
          request.key,
          contents,
          request.generation,
          request.refreshGeneration,
        );
      }
    } on Object catch (error) {
      if (_ownsCurrentMonthRequest(request) && _isRetained(request.key)) {
        _monthErrors[request.key] = error;
      }
    } finally {
      _activeRequests.remove(request);
      _completeRequest(request);
      _notify();
      _pumpRequests();
    }
  }

  void _completeRequest(_MonthRequest request) {
    if (identical(_pendingByKey[request.key], request)) {
      _pendingByKey.remove(request.key);
    }
    if (!request.completer.isCompleted) request.completer.complete();
  }

  bool _isCurrent(int generation, int refresh) {
    if (_disposed || generation != _generation) return false;
    if (!_isContextCurrent(generation, refresh)) {
      _resetState();
      _notify();
      return false;
    }
    return true;
  }

  /// A side-effect-free ownership check for render-time snapshots and guards.
  /// Async request paths use [_isCurrent] to retire stale state explicitly.
  bool _isContextCurrent(int generation, int refresh) =>
      !_disposed &&
      generation == _generation &&
      _contextGeneration == generation &&
      _contextRefreshGeneration == refresh &&
      isSessionCurrent() &&
      refreshGeneration() == refresh;

  bool _ownsIndexRequest(_IndexRequest request) =>
      identical(_indexRequest, request) && request.generation == _generation;

  bool _ownsCurrentIndexRequest(_IndexRequest request) =>
      _ownsIndexRequest(request) &&
      _isCurrent(request.generation, request.refreshGeneration);

  bool _ownsCurrentMonthRequest(_MonthRequest request) =>
      identical(_pendingByKey[request.key], request) &&
      _isCurrent(request.generation, request.refreshGeneration);

  bool _hasCapturedContext(int generation, int refresh) =>
      _contextGeneration == generation &&
      _contextRefreshGeneration == refresh &&
      _isCurrent(generation, refresh);

  bool get _hasUnacceptedIndex =>
      _indexRequest != null && !_indexRequest!.indexSettled.isCompleted;

  Future<void> _waitForIndexAcceptance(int generation, int refresh) async {
    while (_hasCapturedContext(generation, refresh) && _hasUnacceptedIndex) {
      final pending = _indexRequest!;
      await pending.indexSettled.future;
    }
  }

  bool _containsMonth(String? key) => key != null && _monthKeys.contains(key);

  void _showOnly(String key) {
    _activeMonthKey = key;
    _oldestMonthInView = key;
    _pruneRetainedData();
    _notify();
  }

  bool _isRetained(String key) {
    if (_kept.contains(key) && _containsMonth(key)) return true;
    final active = _activeMonthKey;
    final oldest = _oldestMonthInView;
    if (active == null || oldest == null) return false;
    final first = _monthKeys.indexOf(active);
    final last = _monthKeys.indexOf(oldest);
    final index = _monthKeys.indexOf(key);
    return first >= 0 && index >= 0 && index >= first - 1 && index <= last + 1;
  }

  void _pruneRetainedData() {
    _loadedMonths.removeWhere((key, _) => !_isRetained(key));
    _acceptedMonths.removeWhere((key, _) => !_isRetained(key));
    _acceptedRenditionCounts.removeWhere(
      (accepted, _) =>
          !_isRetained(accepted.key) ||
          !identical(_acceptedMonths[accepted.key], accepted),
    );
    _monthErrors.removeWhere((key, _) => !_isRetained(key));
    for (final request in _pendingByKey.values.toList()) {
      if (_isRetained(request.key)) continue;
      _retireRequest(request);
    }
  }

  void _invalidateMonthAttempts() {
    for (final request in _pendingByKey.values.toList()) {
      _retireRequest(request);
    }
    _waiting.clear();
    _pendingByKey.clear();
  }

  void _retireRequest(_MonthRequest request) {
    _waiting.remove(request);
    if (identical(_pendingByKey[request.key], request)) {
      _pendingByKey.remove(request.key);
    }
    if (!request.dispatched) _activeRequests.remove(request);
    if (!request.completer.isCompleted) request.completer.complete();
  }

  void _completeIndexRequest([_IndexRequest? expected]) {
    final request = expected ?? _indexRequest;
    if (request == null) return;
    if (identical(_indexRequest, request)) _indexRequest = null;
    if (!request.indexSettled.isCompleted) request.indexSettled.complete();
    if (!request.completer.isCompleted) request.completer.complete();
  }

  void _settleIndexRequest(_IndexRequest request) {
    if (!request.indexSettled.isCompleted) request.indexSettled.complete();
  }

  void _resetState() {
    _generation++;
    _invalidateMonthAttempts();
    _completeIndexRequest();
    _monthKeys = [];
    _counts.clear();
    _bodyEtags.clear();
    _kept = const {};
    _paused = false;
    _loadedMonths.clear();
    _acceptedMonths.clear();
    _acceptedRenditionCounts.clear();
    _monthErrors.clear();
    _activeMonthKey = null;
    _oldestMonthInView = null;
    _indexError = null;
    _loadingIndex = false;
    _contextGeneration = null;
    _contextRefreshGeneration = null;
    _indexRequest = null;
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  static Map<(String, String), int> _countRenditions(
    List<PhotosTimelineBucketItem> items,
  ) {
    final counts = <(String, String), int>{};
    for (final item in items) {
      final key = (item.id, item.thumbV);
      counts.update(key, (count) => count + 1, ifAbsent: () => 1);
    }
    return counts;
  }

  void _removeAcceptedRendition(
    PhotosLibraryAcceptedMonth accepted,
    String assetId,
    String thumbV,
  ) {
    final counts = _acceptedRenditionCounts[accepted];
    final key = (assetId, thumbV);
    final count = counts?[key];
    if (count == null) return;
    if (count == 1) {
      counts!.remove(key);
    } else {
      counts![key] = count - 1;
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _resetState();
    super.dispose();
  }
}

/// An index and month bodies read beside the shown ones; see
/// [PhotosLibraryMonthLoader.stageLook].
final class PhotosLibraryStagedLook {
  PhotosLibraryStagedLook._(
    this._generation,
    this._refreshGeneration,
    this._buckets,
    this._bodies,
  );

  final int _generation;
  final int _refreshGeneration;
  final _Buckets _buckets;
  final Map<String, PhotosTimelineBucketContents> _bodies;
}

class _Buckets {
  _Buckets.of(PhotosTimelineBucketList list) {
    final buckets = (list.toJson()['buckets']! as List<dynamic>)
        .cast<Map<String, dynamic>>();
    for (final bucket in buckets) {
      final key = bucket['key']! as String;
      keys.add(key);
      counts[key] = bucket['count']! as int;
      etags[key] = bucket['etag']! as String;
    }
  }

  final keys = <String>[];
  final counts = <String, int>{};
  final etags = <String, String>{};
}

/// A guarded reference to one accepted server month body.
final class PhotosLibraryAcceptedMonth {
  const PhotosLibraryAcceptedMonth._(
    this._loader,
    this.key,
    this.bodyGeneration,
    this._generation,
    this._refreshGeneration,
    this.serverWasEmpty,
  );

  final PhotosLibraryMonthLoader _loader;
  final int _generation;
  final int _refreshGeneration;

  /// Monotonically increasing identity for this accepted response.
  final int bodyGeneration;

  /// Whether the server returned no items before local denials were applied.
  final bool serverWasEmpty;

  /// Server key for the accepted month.
  final String key;

  /// Whether the exact [assetId] and [thumbV] are still in this accepted body.
  bool containsRendition(String assetId, String thumbV) =>
      _loader.containsAcceptedRendition(this, assetId, thumbV);
}

class _MonthRequest {
  _MonthRequest(this.key, this.generation, this.refreshGeneration);

  final String key;
  final int generation;
  final int refreshGeneration;
  final completer = Completer<void>();
  bool dispatched = false;
}

class _IndexRequest {
  _IndexRequest(this.generation, this.refreshGeneration);

  final int generation;
  final int refreshGeneration;
  final completer = Completer<void>();
  final indexSettled = Completer<void>();
}
