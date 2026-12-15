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
  PhotosLibraryStatus? _status;
  final _revalidatedMissingMonths = <String>{};
  Object? _handledError;
  PhotosLibraryRequest? _handledRequest;
  String? _handledMonth;
  int _loadGeneration = 0;
  int _failureGeneration = 0;
  int? _requestRefreshGeneration;
  bool _loadingLatest = false;
  bool _refreshAfterLoad = false;
  bool _resetRetriesAfterLoad = false;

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
    _loader.removeListener(_onLoaderChanged);
    _loader.dispose();
    super.dispose();
  }

  void _createLoader() {
    _loader = widget.createLoader(widget.session);
    _loader.addListener(_onLoaderChanged);
  }

  void _replaceLoader() {
    ++_loadGeneration;
    _loader.removeListener(_onLoaderChanged);
    _loader.dispose();
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _retryIndex = false;
      _retryMonth = null;
      _status = null;
      _revalidatedMissingMonths.clear();
      _handledError = null;
      _handledRequest = null;
      _handledMonth = null;
      _loadingLatest = false;
      _refreshAfterLoad = false;
      _resetRetriesAfterLoad = false;
      _requestRefreshGeneration = null;
    });
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_loadLatest(resetMissingMonthRetries: true));
    });
  }

  bool _isCurrentSession() => mounted && widget.isSessionActive(widget.session);

  Future<void> _loadLatest({required bool resetMissingMonthRetries}) async {
    if (_loadingLatest) {
      _refreshAfterLoad = true;
      _resetRetriesAfterLoad |= resetMissingMonthRetries;
      return;
    }
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    final generation = ++_loadGeneration;
    _loadingLatest = true;
    final requestRefreshGeneration = _loader.refreshGeneration();
    _requestRefreshGeneration = requestRefreshGeneration;
    if (resetMissingMonthRetries) _revalidatedMissingMonths.clear();
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _retryIndex = false;
      _retryMonth = null;
      _status = null;
      _handledError = null;
      _handledRequest = null;
      _handledMonth = null;
    });
    final loader = _loader;
    final failureGeneration = _failureGeneration;
    try {
      await loader.loadLatest();
    } finally {
      if (generation == _loadGeneration && identical(loader, _loader)) {
        _loadingLatest = false;
      }
    }
    if (!mounted ||
        generation != _loadGeneration ||
        !identical(loader, _loader)) {
      return;
    }
    if (_refreshAfterLoad) {
      final resetRetries = _resetRetriesAfterLoad;
      _refreshAfterLoad = false;
      _resetRetriesAfterLoad = false;
      unawaited(_loadLatest(resetMissingMonthRetries: resetRetries));
      return;
    }
    if (requestRefreshGeneration != loader.refreshGeneration()) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
      return;
    }
    if (failureGeneration != _failureGeneration) return;
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    setState(() => _indexAccepted = loader.indexError == null);
    _onLoaderChanged();
  }

  Future<void> _loadOlderMonth() async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    final active = _loader.activeMonthKey;
    if (active == null) return;
    final index = _loader.monthKeys.indexOf(active);
    if (index < 0 || index + 1 >= _loader.monthKeys.length) return;
    final older = _loader.monthKeys[index + 1];
    if (_loader.loadedMonths.containsKey(older)) {
      await _loader.activateMonth(older);
    } else {
      await _loader.loadOlderThan(active);
      if (_isCurrentSession() && _loader.loadedMonths.containsKey(older)) {
        await _loader.activateMonth(older);
      } else if (_isCurrentSession() &&
          _loader.monthErrors.containsKey(older)) {
        await _loader.activateMonth(older);
      }
    }
  }

  void _onLoaderChanged() {
    if (_clearing || !mounted) return;
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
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
    _handledError = null;
    _handledRequest = null;
    _handledMonth = null;
    if (_status != null || _reauthenticationRequired) {
      setState(() {
        _status = null;
        _reauthenticationRequired = false;
        _retryIndex = false;
        _retryMonth = null;
      });
    }
  }

  void _handleFailure(
    Object error,
    PhotosLibraryRequest request, {
    String? month,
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
        }, clearLibrary: clearsLibrary);
    }
  }

  void _clearForSessionLoss() {
    if (!mounted || _reauthenticationRequired) return;
    _clearBeforeStatus(() {
      _reauthenticationRequired = true;
      _status = null;
      _retryIndex = false;
      _retryMonth = null;
    });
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
    });
  }

  Future<void> _retry() async {
    if (_retryIndex || _retryMonth == null) {
      await _loadLatest(resetMissingMonthRetries: true);
      return;
    }
    final month = _retryMonth!;
    setState(() {
      _status = null;
      _retryMonth = null;
      _handledError = null;
    });
    await _loader.loadMonth(month);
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

  @override
  Widget build(BuildContext context) {
    final Widget content;
    if (!_isCurrentSession()) {
      content = _reauthenticationMessage();
    } else if (_reauthenticationRequired) {
      content = _reauthenticationMessage();
    } else if (_status case final status?) {
      content = _scrollableStatus(
        PhotosLibraryStatusView(
          status: status,
          onRetry: status is PhotosLibraryRetryable ? _retry : null,
        ),
      );
    } else if (_indexAccepted && _loader.monthKeys.isEmpty) {
      content = _scrollableStatus(
        const PhotosLibraryStatusView(status: PhotosLibraryEmpty()),
      );
    } else {
      final active = _loader.activeMonthKey;
      final items = active == null ? null : _loader.loadedMonths[active];
      if (active != null && items != null && _indexAccepted) {
        content = widget.renderMonth(
          context,
          active,
          items,
          () => unawaited(_loadOlderMonth()),
        );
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
