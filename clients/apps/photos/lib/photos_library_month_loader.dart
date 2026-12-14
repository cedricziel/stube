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

/// Loads and retains the active month and its nearest older and newer months.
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
  /// Repeated calls share the in-progress index request. A later call starts a
  /// fresh index read and replaces the active month body when it succeeds.
  Future<void> loadLatest() {
    final pending = _indexRequest;
    if (pending != null) return pending;
    if (_disposed) return Future<void>.value();
    if (!isSessionCurrent()) {
      clear();
      return Future<void>.value();
    }

    final generation = ++_generation;
    final refresh = refreshGeneration();
    _contextGeneration = generation;
    _contextRefreshGeneration = refresh;
    _invalidateQueuedRequests();
    _loadingIndex = true;
    _indexError = null;
    _notify();

    final completer = Completer<void>();
    _indexRequest = completer.future;
    unawaited(
      _loadIndex(generation, refresh, completer).catchError((Object error) {
        if (!completer.isCompleted) completer.completeError(error);
      }),
    );
    return completer.future;
  }

  /// Makes [key] the active month and requests its body if it is not loaded.
  Future<void> activateMonth(String key) {
    if (!_hasCurrentContext()) return Future<void>.value();
    if (!_containsMonth(key)) {
      return Future<void>.error(ArgumentError.value(key, 'key'));
    }
    _activeMonthKey = key;
    _pruneRetainedData();
    _notify();
    return _requestMonth(key, _contextGeneration!, _contextRefreshGeneration!);
  }

  /// Requests the next older month after [key], without changing the active
  /// month when that month is already inside the three-month retention window.
  Future<void> loadOlderThan(String key) {
    if (!_hasCurrentContext()) return Future<void>.value();
    final index = _monthKeys.indexOf(key);
    if (index < 0 || index + 1 >= _monthKeys.length) {
      return Future<void>.value();
    }
    final olderKey = _monthKeys[index + 1];
    if (!_isRetained(olderKey)) {
      _activeMonthKey = key;
      _pruneRetainedData();
      _notify();
    }
    return _requestMonth(
      olderKey,
      _contextGeneration!,
      _contextRefreshGeneration!,
    );
  }

  /// Requests [key] when it belongs to the active month and its neighbors.
  /// Repeating a pending request for the same key returns the same future.
  Future<void> loadMonth(String key) {
    if (!_hasCurrentContext()) return Future<void>.value();
    if (!_containsMonth(key)) {
      return Future<void>.error(ArgumentError.value(key, 'key'));
    }
    return _requestMonth(key, _contextGeneration!, _contextRefreshGeneration!);
  }

  /// Clears all cached months and invalidates outstanding results.
  void clear() {
    if (_disposed) return;
    _resetState();
    _notify();
  }

  /// Current server-ordered month keys.
  List<String> get monthKeys => List.unmodifiable(_monthKeys);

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

  /// Active month whose older and newer neighbors are eligible for retention.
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
  final _loadedMonths = <String, List<PhotosTimelineBucketItem>>{};
  final _monthErrors = <String, Object>{};
  final _pendingByKey = <String, _MonthRequest>{};
  final Queue<_MonthRequest> _waiting = Queue<_MonthRequest>();
  final Set<_MonthRequest> _activeRequests = {};
  Future<void>? _indexRequest;
  String? _activeMonthKey;
  Object? _indexError;
  int _generation = 0;
  int? _contextGeneration;
  int? _contextRefreshGeneration;
  bool _loadingIndex = false;
  bool _disposed = false;

  Future<void> _loadIndex(
    int generation,
    int refresh,
    Completer<void> completer,
  ) async {
    try {
      final result = await readBuckets();
      if (!_isCurrent(generation, refresh)) return;
      final previousActive = _activeMonthKey;
      _monthKeys = List.unmodifiable(
        (result.toJson()['buckets']! as List<dynamic>).map(
          (bucket) => (bucket as Map<String, dynamic>)['key']! as String,
        ),
      );
      _activeMonthKey = _monthKeys.isEmpty
          ? null
          : _containsMonth(previousActive)
          ? previousActive
          : _monthKeys.first;
      _indexError = null;
      _loadingIndex = false;
      _pruneRetainedData();
      _notify();
      final active = _activeMonthKey;
      if (active != null) {
        await _requestMonth(active, generation, refresh, force: true);
      }
    } on Object catch (error) {
      if (_isCurrent(generation, refresh)) {
        _indexError = error;
        _loadingIndex = false;
        _notify();
      }
    } finally {
      if (identical(_indexRequest, completer.future)) _indexRequest = null;
      if (!completer.isCompleted) completer.complete();
      if (_generation == generation && !_disposed) {
        _loadingIndex = false;
        _notify();
      }
    }
  }

  Future<void> _requestMonth(
    String key,
    int generation,
    int refresh, {
    bool force = false,
  }) {
    if (!_isCurrent(generation, refresh) || !_isRetained(key)) {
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
    _pumpRequests();
    return request.completer.future;
  }

  void _pumpRequests() {
    while (!_disposed &&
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
      unawaited(_runMonth(request));
    }
  }

  Future<void> _runMonth(_MonthRequest request) async {
    try {
      final contents = await readMonth(request.key);
      if (_isCurrent(request.generation, request.refreshGeneration) &&
          _isRetained(request.key)) {
        _loadedMonths[request.key] = List.unmodifiable(contents.items);
        _monthErrors.remove(request.key);
      }
    } on Object catch (error) {
      if (_isCurrent(request.generation, request.refreshGeneration) &&
          _isRetained(request.key)) {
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
    if (!isSessionCurrent() || refreshGeneration() != refresh) {
      _resetState();
      _notify();
      return false;
    }
    return true;
  }

  bool _hasCurrentContext() {
    final generation = _contextGeneration;
    final refresh = _contextRefreshGeneration;
    return generation != null &&
        refresh != null &&
        _isCurrent(generation, refresh);
  }

  bool _containsMonth(String? key) => key != null && _monthKeys.contains(key);

  bool _isRetained(String key) {
    final active = _activeMonthKey;
    if (active == null) return false;
    final activeIndex = _monthKeys.indexOf(active);
    final keyIndex = _monthKeys.indexOf(key);
    return activeIndex >= 0 &&
        keyIndex >= 0 &&
        keyIndex >= activeIndex - 1 &&
        keyIndex <= activeIndex + 1;
  }

  void _pruneRetainedData() {
    _loadedMonths.removeWhere((key, _) => !_isRetained(key));
    _monthErrors.removeWhere((key, _) => !_isRetained(key));
    for (final request in _waiting.toList()) {
      if (_isRetained(request.key)) continue;
      _waiting.remove(request);
      _completeRequest(request);
    }
  }

  void _invalidateQueuedRequests() {
    for (final request in _waiting.toList()) {
      _completeRequest(request);
    }
    _waiting.clear();
    _pendingByKey.clear();
  }

  void _resetState() {
    _generation++;
    _invalidateQueuedRequests();
    _monthKeys = [];
    _loadedMonths.clear();
    _monthErrors.clear();
    _activeMonthKey = null;
    _indexError = null;
    _loadingIndex = false;
    _contextGeneration = null;
    _contextRefreshGeneration = null;
    _indexRequest = null;
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _resetState();
    super.dispose();
  }
}

class _MonthRequest {
  _MonthRequest(this.key, this.generation, this.refreshGeneration);

  final String key;
  final int generation;
  final int refreshGeneration;
  final completer = Completer<void>();
}
