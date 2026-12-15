import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_failure.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_status.dart';

/// Builds the currently accepted month from server-ordered items.
///
/// The renderer receives only a month body accepted by the active session's
/// loader. It may call [loadOlderMonth] when its viewport reaches the end.
/// It must return a vertical scrollable using
/// [AlwaysScrollableScrollPhysics] so pull-to-refresh works for short months.
typedef PhotosLibraryMonthRenderer = Widget Function(
  BuildContext context,
  String bucketKey,
  List<PhotosTimelineBucketItem> items,
  VoidCallback loadOlderMonth,
);

/// Builds one memory-only loader for a signed-in session.
typedef PhotosLibraryLoaderFactory = PhotosLibraryMonthLoader Function(
  AccountSession session,
);

/// Presents the online Library for one active account session.
///
/// This body owns the loader returned by [createLoader] and disposes it when
/// the body leaves or its session changes. It owns no route, API transport,
/// item cache or image state.
class PhotosLibraryScreen extends StatefulWidget {
  /// Creates the session-scoped Library body.
  const PhotosLibraryScreen({
    required this.session,
    required this.createLoader,
    required this.isSessionActive,
    required this.renderMonth,
    this.now,
    this.refreshRequest = 0,
    super.key,
  });

  /// The account that owns all of the loader's requests and visible items.
  final AccountSession session;

  /// Creates the memory-only month loader for [session].
  final PhotosLibraryLoaderFactory createLoader;

  /// Confirms that [session] is still the active app account.
  final bool Function(AccountSession session) isSessionActive;

  /// Renders the accepted month without taking over request or cache ownership.
  final PhotosLibraryMonthRenderer renderMonth;

  /// Clock used for retry deadlines.
  final DateTime Function()? now;

  /// Incremented by the parent when navigation returns to Library.
  final int refreshRequest;

  @override
  State<PhotosLibraryScreen> createState() => _PhotosLibraryScreenState();
}

class _PhotosLibraryScreenState extends State<PhotosLibraryScreen>
    with WidgetsBindingObserver {
  late PhotosLibraryMonthLoader _loader;
  var _indexAccepted = false;
  var _clearing = false;
  var _reauthenticationRequired = false;
  var _retryIndex = false;
  String? _retryMonth;
  String? _retryMonthSourceKey;
  PhotosLibraryStatus? _status;
  final _revalidatedMissingMonths = <String>{};
  final _revalidatedEmptyMonths = <String>{};
  Object? _handledError;
  PhotosLibraryRequest? _handledRequest;
  String? _handledMonth;
  int _loadGeneration = 0;
  int _failureGeneration = 0;
  int? _requestRefreshGeneration;
  int? _latestOwnerGeneration;
  bool _loadingLatest = false;
  bool _refreshAfterLoad = false;
  bool _resetRetriesAfterLoad = false;
  final _refreshWaiters = <Completer<void>>[];
  bool _wasInactive = false;
  String? _olderAdvanceToken;
  DateTime? _retryNotBefore;
  Timer? _retryTimer;
  bool _deferredIndexRefresh = false;
  String? _deferredOlderSourceKey;
  String? _deferredRetryMonth;
  String? _deferredRetrySourceKey;
  final _autoSkippedEmptyMonths = <String>{};
  VoidCallback? _loaderListener;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_loadLatest(resetMissingMonthRetries: true));
    });
  }

  @override
  void didUpdateWidget(PhotosLibraryScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.session, widget.session)) {
      _replaceLoader();
      return;
    }
    if (!widget.isSessionActive(widget.session)) {
      _clearForSessionLoss();
      return;
    }
    if (_wasInactive) {
      _wasInactive = false;
      setState(() => _reauthenticationRequired = false);
      unawaited(_loadLatest(resetMissingMonthRetries: true));
      return;
    }
    if (oldWidget.refreshRequest != widget.refreshRequest) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _retryTimer?.cancel();
    final listener = _loaderListener;
    if (listener != null) _loader.removeListener(listener);
    _loader.dispose();
    for (final waiter in _refreshWaiters) {
      if (!waiter.isCompleted) waiter.complete();
    }
    super.dispose();
  }

  void _createLoader() {
    _loader = widget.createLoader(widget.session);
    final owner = _loader;
    _loaderListener = () => _onLoaderChanged(owner);
    owner.addListener(_loaderListener!);
  }

  void _replaceLoader() {
    ++_loadGeneration;
    _retryTimer?.cancel();
    _retryTimer = null;
    final listener = _loaderListener;
    if (listener != null) _loader.removeListener(listener);
    _loader.dispose();
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _retryIndex = false;
      _retryMonth = null;
      _retryMonthSourceKey = null;
      _status = null;
      _revalidatedMissingMonths.clear();
      _handledError = null;
      _handledRequest = null;
      _handledMonth = null;
      _loadingLatest = false;
      _refreshAfterLoad = false;
      _resetRetriesAfterLoad = false;
      _requestRefreshGeneration = null;
      _latestOwnerGeneration = null;
      _olderAdvanceToken = null;
      _retryNotBefore = null;
      _revalidatedEmptyMonths.clear();
      _autoSkippedEmptyMonths.clear();
      _clearDeferredRetryIntent();
    });
    for (final waiter in _refreshWaiters) {
      if (!waiter.isCompleted) waiter.complete();
    }
    _refreshWaiters.clear();
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_loadLatest(resetMissingMonthRetries: true));
    });
  }

  bool _isCurrentSession() => mounted && widget.isSessionActive(widget.session);

  DateTime get _now => widget.now?.call() ?? DateTime.now();

  bool get _retryIsBlocked {
    final deadline = _retryNotBefore;
    return deadline != null && _now.isBefore(deadline);
  }

  bool get _hasDeferredRetryIntent =>
      _deferredIndexRefresh ||
      _deferredOlderSourceKey != null ||
      _deferredRetryMonth != null ||
      _deferredRetrySourceKey != null;

  void _scheduleRetryAtDeadline({
    bool refreshIndex = false,
    String? olderSourceKey,
    String? retryMonth,
    String? retrySourceKey,
  }) {
    final deadline = _retryNotBefore;
    if (deadline == null) return;
    _deferredIndexRefresh |= refreshIndex;
    _deferredOlderSourceKey ??= olderSourceKey;
    _deferredRetryMonth ??= retryMonth;
    _deferredRetrySourceKey ??= retrySourceKey;
    _retryTimer?.cancel();
    final loader = _loader;
    final session = widget.session;
    final generation = _loadGeneration;
    final remaining = deadline.difference(_now);
    late final Timer timer;
    timer = Timer(remaining.isNegative ? Duration.zero : remaining, () {
      if (!identical(_retryTimer, timer)) return;
      _retryTimer = null;
      if (!mounted ||
          !identical(loader, _loader) ||
          !identical(session, widget.session) ||
          generation != _loadGeneration ||
          _retryNotBefore != deadline) {
        return;
      }
      if (_now.isBefore(deadline)) {
        _scheduleRetryAtDeadline();
        return;
      }
      if (!_isCurrentSession()) {
        _clearForSessionLoss();
        return;
      }
      final intent = _takeDeferredRetryIntent(expectedDeadline: deadline);
      if (intent == null) {
        unawaited(_loadLatest(resetMissingMonthRetries: true));
      } else {
        unawaited(_runDeferredRetryIntent(intent, loader, session));
      }
    });
    _retryTimer = timer;
  }

  ({
    bool refreshIndex,
    String? olderSourceKey,
    String? retryMonth,
    String? retrySourceKey,
  })?
  _takeDeferredRetryIntent({DateTime? expectedDeadline}) {
    final deadline = _retryNotBefore;
    if (deadline == null ||
        _now.isBefore(deadline) ||
        (expectedDeadline != null && deadline != expectedDeadline) ||
        !_hasDeferredRetryIntent) {
      return null;
    }
    final intent = (
      refreshIndex: _deferredIndexRefresh,
      olderSourceKey: _deferredOlderSourceKey,
      retryMonth: _deferredRetryMonth,
      retrySourceKey: _deferredRetrySourceKey,
    );
    _retryTimer?.cancel();
    _retryTimer = null;
    _clearDeferredRetryIntent();
    return intent;
  }

  Future<void> _runDeferredRetryIntent(
    ({
      bool refreshIndex,
      String? olderSourceKey,
      String? retryMonth,
      String? retrySourceKey,
    })
    intent,
    PhotosLibraryMonthLoader loader,
    AccountSession session,
  ) async {
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session)) {
      return;
    }
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (intent.refreshIndex) {
      await _refreshIndexThenRetryTarget(
        loader,
        session,
        intent.olderSourceKey,
        intent.retryMonth,
        intent.retrySourceKey,
      );
    } else if (intent.retryMonth != null) {
      await _retryMonthRequest(
        intent.retryMonth!,
        loader,
        session,
        _loadGeneration,
        sourceKey: intent.retrySourceKey,
      );
    } else {
      await _loadLatest(resetMissingMonthRetries: true);
    }
  }

  void _clearDeferredRetryIntent() {
    _deferredIndexRefresh = false;
    _deferredOlderSourceKey = null;
    _deferredRetryMonth = null;
    _deferredRetrySourceKey = null;
  }

  Future<void> _refreshIndexThenRetryTarget(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    String? olderSourceKey,
    String? retryMonth,
    String? retrySourceKey,
  ) async {
    await _loadLatest(resetMissingMonthRetries: true);
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session) ||
        !_isCurrentSession() ||
        _retryIsBlocked ||
        !_indexAccepted ||
        _status != null ||
        _reauthenticationRequired) {
      return;
    }
    final sourceKey = olderSourceKey ?? retrySourceKey;
    if (sourceKey != null) {
      if (loader.activeMonthKey != sourceKey) return;
      final keys = loader.monthKeys;
      final index = keys.indexOf(sourceKey);
      if (index < 0 || index + 1 >= keys.length) return;
      final target = keys[index + 1];
      if (retryMonth != null && target != retryMonth) return;
      await _loadOlderMonth(loader, session, _loadGeneration, sourceKey);
      return;
    }
    if (retryMonth != null && loader.monthKeys.contains(retryMonth)) {
      await _retryMonthRequest(retryMonth, loader, session, _loadGeneration);
    }
  }

  Future<void> _loadLatest({required bool resetMissingMonthRetries}) async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (_retryIsBlocked) {
      _scheduleRetryAtDeadline(refreshIndex: true);
      return;
    }
    final deferred = _takeDeferredRetryIntent();
    if (deferred != null) {
      await _runDeferredRetryIntent(deferred, _loader, widget.session);
      return;
    }
    if (_loadingLatest) {
      ++_loadGeneration;
      _refreshAfterLoad = true;
      _resetRetriesAfterLoad |= resetMissingMonthRetries;
      final waiter = Completer<void>();
      _refreshWaiters.add(waiter);
      _invalidateForRefresh();
      return waiter.future;
    }
    final generation = ++_loadGeneration;
    return _runLatest(generation, resetMissingMonthRetries);
  }

  void _invalidateForRefresh() {
    _clearing = true;
    _loader.clear();
    _clearing = false;
    if (!mounted) return;
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _retryIndex = false;
      _retryMonth = null;
      _retryMonthSourceKey = null;
      _status = null;
      _retryNotBefore = null;
    });
  }

  Future<void> _runLatest(int generation, bool resetMissingMonthRetries) async {
    final loader = _loader;
    _retryTimer?.cancel();
    _retryTimer = null;
    _loadingLatest = true;
    _latestOwnerGeneration = generation;
    final failureGeneration = _failureGeneration;
    final requestRefreshGeneration = loader.refreshGeneration();
    _requestRefreshGeneration = requestRefreshGeneration;
    if (resetMissingMonthRetries) {
      _revalidatedMissingMonths.clear();
      _revalidatedEmptyMonths.clear();
      _autoSkippedEmptyMonths.clear();
    }
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _retryIndex = false;
      _retryMonth = null;
      _retryMonthSourceKey = null;
      _status = null;
      _retryNotBefore = null;
      _handledError = null;
      _handledRequest = null;
      _handledMonth = null;
    });
    try {
      await loader.loadLatest();
    } finally {
      if (identical(loader, _loader) && _latestOwnerGeneration == generation) {
        _loadingLatest = false;
      }
    }
    if (!mounted || !identical(loader, _loader)) return;
    if (_refreshAfterLoad) {
      final resetRetries = _resetRetriesAfterLoad;
      final waiters = List<Completer<void>>.of(_refreshWaiters);
      _refreshWaiters.clear();
      _refreshAfterLoad = false;
      _resetRetriesAfterLoad = false;
      try {
        await _runLatest(_loadGeneration, resetRetries);
      } finally {
        for (final waiter in waiters) {
          if (!waiter.isCompleted) waiter.complete();
        }
      }
      return;
    }
    if (generation != _loadGeneration) return;
    if (failureGeneration != _failureGeneration) return;
    if (requestRefreshGeneration != loader.refreshGeneration()) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
      return;
    }
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    setState(() => _indexAccepted = loader.indexError == null);
    _onLoaderChanged(loader);
  }

  bool _ownsOlderAdvance(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    String sourceKey,
    String token,
  ) =>
      mounted &&
      identical(loader, _loader) &&
      identical(session, widget.session) &&
      generation == _loadGeneration &&
      _olderAdvanceToken == token &&
      _isCurrentSession() &&
      loader.activeMonthKey == sourceKey;

  Future<void> _loadOlderMonth(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    String sourceKey,
  ) async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (!_ownsOlderCallback(loader, session, generation, sourceKey)) return;
    final deferred = _takeDeferredRetryIntent();
    if (deferred != null) {
      await _runDeferredRetryIntent(deferred, loader, session);
      return;
    }
    if (_retryIsBlocked) {
      _scheduleRetryAtDeadline(refreshIndex: true, olderSourceKey: sourceKey);
      return;
    }
    final token = '$generation:$sourceKey';
    final failureGeneration = _failureGeneration;
    if (_olderAdvanceToken != null) return;
    _olderAdvanceToken = token;
    try {
      if (!_ownsOlderAdvance(loader, session, generation, sourceKey, token)) {
        return;
      }
      final keys = loader.monthKeys;
      final index = keys.indexOf(sourceKey);
      if (index < 0 || index + 1 >= keys.length) return;
      final older = keys[index + 1];
      if (!loader.loadedMonths.containsKey(older)) {
        await loader.loadOlderThan(sourceKey);
      }
      if (!_ownsOlderAdvance(loader, session, generation, sourceKey, token)) {
        return;
      }
      final currentKeys = loader.monthKeys;
      final currentIndex = currentKeys.indexOf(sourceKey);
      if (currentIndex < 0 ||
          currentIndex + 1 >= currentKeys.length ||
          currentKeys[currentIndex + 1] != older) {
        return;
      }
      if (loader.loadedMonths.containsKey(older) ||
          loader.monthErrors.containsKey(older)) {
        final error = loader.monthErrors[older];
        if (error != null) {
          _handleFailure(
            error,
            PhotosLibraryRequest.month,
            month: older,
            sourceMonth: sourceKey,
          );
        } else {
          await loader.activateMonth(older);
          _clearRecoveredOlderRetry(
            loader,
            session,
            generation,
            failureGeneration,
            sourceKey,
            older,
          );
        }
      }
    } finally {
      if (_olderAdvanceToken == token) _olderAdvanceToken = null;
    }
  }

  bool _ownsOlderCallback(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    String sourceKey,
  ) =>
      mounted &&
      identical(loader, _loader) &&
      identical(session, widget.session) &&
      generation == _loadGeneration &&
      _isCurrentSession() &&
      loader.activeMonthKey == sourceKey;

  void _clearRecoveredOlderRetry(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    int failureGeneration,
    String sourceKey,
    String olderMonth,
  ) {
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !_isCurrentSession() ||
        loader.activeMonthKey != olderMonth ||
        failureGeneration != _failureGeneration ||
        _retryMonth != olderMonth ||
        _retryMonthSourceKey != sourceKey ||
        _status is! PhotosLibraryRetryable) {
      return;
    }
    setState(() {
      _status = null;
      _retryMonth = null;
      _retryMonthSourceKey = null;
      _retryNotBefore = null;
      _handledError = null;
      _handledRequest = null;
      _handledMonth = null;
    });
  }

  void _onLoaderChanged(PhotosLibraryMonthLoader owner) {
    if (_clearing || !mounted || !identical(owner, _loader)) return;
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (_status != null || _reauthenticationRequired) {
      setState(() {});
      return;
    }
    final requestedRefresh = _requestRefreshGeneration;
    if (requestedRefresh != null &&
        requestedRefresh != _loader.refreshGeneration()) {
      _clearing = true;
      _loader.clear();
      _clearing = false;
      setState(() {
        _indexAccepted = false;
        _status = null;
        _reauthenticationRequired = false;
        _retryMonth = null;
        _retryMonthSourceKey = null;
      });
      if (_loadingLatest) {
        _refreshAfterLoad = true;
        _resetRetriesAfterLoad = true;
      } else {
        unawaited(_loadLatest(resetMissingMonthRetries: true));
      }
      return;
    }
    final indexError = _loader.indexError;
    if (indexError != null) {
      _handleFailure(indexError, PhotosLibraryRequest.bucketIndex);
      return;
    }
    if (_loader.isLoadingIndex) return;
    if (!_indexAccepted) setState(() => _indexAccepted = true);
    final active = _loader.activeMonthKey;
    final monthError = active == null ? null : _loader.monthErrors[active];
    if (monthError != null) {
      _handleFailure(monthError, PhotosLibraryRequest.month, month: active);
      return;
    }
    final activeItems = active == null ? null : _loader.loadedMonths[active];
    if (active != null && activeItems != null && activeItems.isEmpty) {
      if (_revalidatedEmptyMonths.add(active)) {
        unawaited(_loadLatest(resetMissingMonthRetries: false));
        return;
      }
      if (_autoSkippedEmptyMonths.length < 3 &&
          _autoSkippedEmptyMonths.add(active)) {
        final index = _loader.monthKeys.indexOf(active);
        if (index >= 0 && index + 1 < _loader.monthKeys.length) {
          unawaited(_loader.activateMonth(_loader.monthKeys[index + 1]));
          return;
        }
      }
    }
    // A loader notification from an older body request cannot clear a newer
    // terminal or retryable status. Explicit refresh/retry clears status.
    setState(() {});
  }

  void _handleFailure(
    Object error,
    PhotosLibraryRequest request, {
    String? month,
    String? sourceMonth,
  }) {
    if (identical(error, _handledError) &&
        request == _handledRequest &&
        month == _handledMonth) {
      return;
    }
    _handledError = error;
    _handledRequest = request;
    _handledMonth = month;
    _failureGeneration++;
    final failure = photosLibraryFailure(error, request: request);
    switch (failure) {
      case PhotosLibraryIgnore():
        return;
      case PhotosLibraryReauthenticate():
        _clearBeforeStatus(() {
          _reauthenticationRequired = true;
          _status = null;
          _retryIndex = false;
          _retryMonth = null;
          _retryMonthSourceKey = null;
        });
      case PhotosLibraryRefreshIndex():
        if (month != null && _revalidatedMissingMonths.add(month)) {
          unawaited(_loadLatest(resetMissingMonthRetries: false));
          return;
        }
        _setStatus(
          PhotosLibraryRetryable(
            const StubeProblem(
              type: 'about:blank',
              title: 'Month no longer available',
              status: 404,
              detail: 'Refresh your library to try again.',
            ),
          ),
          retryIndex: true,
        );
      case PhotosLibraryShowStatus(:final status, :final clearsLibrary):
        _retryNotBefore =
            status is PhotosLibraryRetryable &&
                status.problem.retryAfter != null
            ? _now.add(status.problem.retryAfter!)
            : null;
        _clearBeforeStatus(() {
          _status = status;
          _reauthenticationRequired = false;
          _retryIndex =
              !clearsLibrary &&
              request == PhotosLibraryRequest.bucketIndex &&
              status is PhotosLibraryRetryable;
          _retryMonth =
              !clearsLibrary &&
                  request == PhotosLibraryRequest.month &&
                  status is PhotosLibraryRetryable
              ? month
              : null;
          _retryMonthSourceKey = _retryMonth == null ? null : sourceMonth;
        }, clearLibrary: clearsLibrary);
    }
  }

  void _clearForSessionLoss() {
    final alreadyInactive = _wasInactive && _reauthenticationRequired;
    _wasInactive = true;
    _retryTimer?.cancel();
    _retryTimer = null;
    _settleRefreshWaiters();
    if (!mounted || alreadyInactive) return;
    _clearDeferredRetryIntent();
    ++_loadGeneration;
    _refreshAfterLoad = false;
    _resetRetriesAfterLoad = false;
    _olderAdvanceToken = null;
    _clearing = true;
    _loader.clear();
    _clearing = false;
    _clearBeforeStatus(() {
      _indexAccepted = false;
      _reauthenticationRequired = true;
      _status = null;
      _retryIndex = false;
      _retryMonth = null;
      _retryMonthSourceKey = null;
    }, clearLibrary: false);
  }

  void _settleRefreshWaiters() {
    final waiters = List<Completer<void>>.of(_refreshWaiters);
    _refreshWaiters.clear();
    for (final waiter in waiters) {
      if (!waiter.isCompleted) waiter.complete();
    }
  }

  void _clearBeforeStatus(VoidCallback update, {bool clearLibrary = true}) {
    if (clearLibrary) {
      _clearing = true;
      _loader.clear();
      _clearing = false;
    }
    if (!mounted) return;
    setState(() {
      if (clearLibrary) _indexAccepted = false;
      update();
    });
  }

  void _setStatus(PhotosLibraryStatus status, {bool retryIndex = false}) {
    if (!mounted) return;
    setState(() {
      _status = status;
      _reauthenticationRequired = false;
      _retryIndex = retryIndex;
      _retryMonth = null;
      _retryMonthSourceKey = null;
    });
  }

  Future<void> _retry() async {
    if (_retryIsBlocked) {
      _scheduleRetryAtDeadline(
        refreshIndex: _retryIndex || _retryMonth == null,
        retryMonth: _retryMonth,
        retrySourceKey: _retryMonthSourceKey,
      );
      return;
    }
    final deferred = _takeDeferredRetryIntent();
    if (deferred != null) {
      final retryTarget = _retryMonth;
      final retrySource = _retryMonthSourceKey;
      final intent = deferred.refreshIndex && retryTarget != null
          ? (
              refreshIndex: deferred.refreshIndex,
              olderSourceKey: deferred.olderSourceKey,
              retryMonth: deferred.retryMonth ?? retryTarget,
              retrySourceKey: deferred.retrySourceKey ?? retrySource,
            )
          : deferred;
      await _runDeferredRetryIntent(intent, _loader, widget.session);
      return;
    }
    if (_retryIndex || _retryMonth == null) {
      await _loadLatest(resetMissingMonthRetries: true);
      return;
    }
    final month = _retryMonth!;
    await _retryMonthRequest(
      month,
      _loader,
      widget.session,
      _loadGeneration,
      sourceKey: _retryMonthSourceKey,
    );
  }

  Future<void> _retryMonthRequest(
    String month,
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation, {
    String? sourceKey,
  }) async {
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !_isCurrentSession()) {
      return;
    }
    if (sourceKey != null) {
      final index = loader.monthKeys.indexOf(sourceKey);
      if (loader.activeMonthKey != sourceKey ||
          index < 0 ||
          index + 1 >= loader.monthKeys.length ||
          loader.monthKeys[index + 1] != month) {
        unawaited(_loadLatest(resetMissingMonthRetries: true));
        return;
      }
    } else if (!loader.monthKeys.contains(month)) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
      return;
    }
    _retryTimer?.cancel();
    _retryTimer = null;
    setState(() {
      _status = null;
      _retryMonth = null;
      _retryMonthSourceKey = null;
      _handledError = null;
      _retryNotBefore = null;
    });
    await loader.loadMonth(month);
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !_isCurrentSession()) {
      return;
    }
    final error = loader.monthErrors[month];
    if (error != null) {
      _handleFailure(
        error,
        PhotosLibraryRequest.month,
        month: month,
        sourceMonth: sourceKey,
      );
    } else if (loader.loadedMonths.containsKey(month)) {
      await loader.activateMonth(month);
    }
  }

  Widget _scrollableStatus(Widget child) => CustomScrollView(
    physics: const AlwaysScrollableScrollPhysics(),
    slivers: <Widget>[
      SliverFillRemaining(hasScrollBody: false, child: Center(child: child)),
    ],
  );

  Widget _reauthenticationMessage() => _scrollableStatus(
    Semantics(
      liveRegion: true,
      child: StubeMessageBlock.info(
        message: 'Sign in again to view your library.',
      ),
    ),
  );

  Widget _emptyMonthMessage({
    required bool olderAvailable,
    required VoidCallback? loadOlder,
  }) => _scrollableStatus(
    Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        const StubeEmptyState(
          title: 'No photos in this month',
          icon: 'photos',
          description: 'There are no photos in this month. Browse older months for more.',
        ),
        if (olderAvailable)
          TextButton(onPressed: loadOlder, child: const Text('Older')),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final active = _loader.activeMonthKey;
    final items = active == null ? null : _loader.loadedMonths[active];
    final activeIndex = active == null ? -1 : _loader.monthKeys.indexOf(active);
    final olderAvailable =
        activeIndex >= 0 && activeIndex + 1 < _loader.monthKeys.length;
    final loader = _loader;
    final session = widget.session;
    final generation = _loadGeneration;
    final loadOlder = active == null
        ? null
        : () => unawaited(_loadOlderMonth(loader, session, generation, active));
    final Widget content;
    if (!_isCurrentSession()) {
      content = _reauthenticationMessage();
    } else if (_reauthenticationRequired) {
      content = _reauthenticationMessage();
    } else if (_status != null &&
        _retryMonth != null &&
        active != null &&
        items != null &&
        _indexAccepted) {
      content = Column(
        children: [
          Expanded(
            child: items.isEmpty
                ? _emptyMonthMessage(
                    olderAvailable: olderAvailable,
                    loadOlder: loadOlder,
                  )
                : widget.renderMonth(context, active, items, loadOlder!),
          ),
          SizedBox(
            height: 180,
            child: _scrollableStatus(
              PhotosLibraryStatusView(
                status: _status!,
                onRetry: _retry,
                now: widget.now,
              ),
            ),
          ),
        ],
      );
    } else if (_status case final status?) {
      content = _scrollableStatus(
        PhotosLibraryStatusView(
          status: status,
          onRetry: status is PhotosLibraryRetryable ? _retry : null,
          now: widget.now,
        ),
      );
    } else if (_indexAccepted && _loader.monthKeys.isEmpty) {
      content = _scrollableStatus(
        const PhotosLibraryStatusView(status: PhotosLibraryEmpty()),
      );
    } else {
      if (active != null && items != null && _indexAccepted) {
        content = items.isEmpty
            ? _emptyMonthMessage(
                olderAvailable: olderAvailable,
                loadOlder: loadOlder,
              )
            : widget.renderMonth(context, active, items, loadOlder!);
      } else {
        content = _scrollableStatus(
          const PhotosLibraryStatusView(status: PhotosLibraryLoading()),
        );
      }
    }
    return RefreshIndicator(
      onRefresh: () => _loadLatest(resetMissingMonthRetries: true),
      child: content,
    );
  }
}
