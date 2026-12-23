import 'dart:async';
import 'dart:math' show max, min;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/rendering.dart' show RenderProxyBox;
import 'package:flutter/scheduler.dart' show SchedulerPhase;
import 'package:flutter/semantics.dart' show SemanticsService;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'owner_albums_section.dart';
import 'photos_library_failure.dart';
import 'photos_library_month_grid.dart' show photosLibraryRenderedStills;
import 'photos_library_month_loader.dart';
import 'photos_library_month_thumbnails.dart';
import 'photos_library_read_signal.dart';
import 'photos_library_status.dart';
import 'photos_library_still_preview.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_library_tile_return.dart';
import 'photos_library_visibility.dart';
import 'photos_send_copy.dart' show PhotosSendCopyService;
import 'photos_video_page.dart';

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

/// Builds the account-bound thumbnail loader for one signed-in session.
typedef PhotosLibraryThumbnailLoaderFactory =
    PhotosLibraryThumbnailLoader Function(
      AccountSession session,
      Future<void> Function(AccountSession session) onReauthenticationRequired,
    );

class _PhotosLibraryPreviewOwnership extends ValueNotifier<int> {
  _PhotosLibraryPreviewOwnership() : super(0);

  void invalidate() => value++;

  void recheck() => notifyListeners();
}

/// One open still preview: a page of its own, or a pane beside the grid when both fit.
class _OpenStill {
  _OpenStill(this.accepted, PhotosTimelineBucketItem item)
    : current = ValueNotifier(item);

  final PhotosLibraryAcceptedMonth accepted;
  final ValueNotifier<PhotosTimelineBucketItem> current;

  /// Keeps the viewer's state while it moves between the page and the pane.
  final viewer = GlobalKey();
  final hold = ValueNotifier<DateTime?>(null);

  /// Says that the accepted month changed. It carries no data: the viewer re-reads the order.
  final orderChanges = ValueNotifier<int>(0);
  late final WidgetBuilder builder;

  /// Runs once its page was popped.
  late final VoidCallback onPopped;

  /// The page that shows it; null while it is beside the grid.
  _StillPreviewRoute? route;
  var retired = false;
  var closed = false;

  /// Whether it waits off screen, in a window too narrow for both, for the hidden or covered
  /// Library to come back.
  var waiting = false;

  void dispose() {
    current.dispose();
    hold.dispose();
    orderChanges.dispose();
  }
}

/// The route of one open still preview.
class _StillPreviewRoute extends MaterialPageRoute<void> {
  _StillPreviewRoute({
    required super.builder,
    required this.onDispose,
    required this.onUncovered,
    required this.entersAtOnce,
  })
    // A route transition paints a cached snapshot of the page, so a photo revoked
    // while the route animates would stay on screen until the animation ends.
    : super(allowSnapshotting: false);

  /// Called once, when the route is disposed.
  final VoidCallback onDispose;

  /// Called once the page over this one is gone.
  final VoidCallback onUncovered;

  /// Completes when the route is disposed.
  final gone = Completer<void>();

  /// Whether a photo that was already on screen moves here, which needs no transition.
  final bool entersAtOnce;

  Route<dynamic>? _uncovering;

  /// Whether nothing is over it. The navigator keeps a page it was asked to remove for as long as
  /// one above it is leaving, and two places can't show the viewer.
  bool get canMove => isActive && isCurrent && _uncovering == null;

  @override
  Duration get transitionDuration =>
      entersAtOnce ? Duration.zero : super.transitionDuration;

  @override
  Duration get reverseTransitionDuration => super.transitionDuration;

  @override
  void didPopNext(Route<dynamic> nextRoute) {
    super.didPopNext(nextRoute);
    if (nextRoute is! TransitionRoute<dynamic>) return;
    _uncovering = nextRoute;
    unawaited(
      nextRoute.completed.then((_) {
        if (!identical(_uncovering, nextRoute)) return;
        _uncovering = null;
        if (isActive) onUncovered();
      }),
    );
  }

  @override
  void dispose() {
    onDispose();
    gone.complete();
    super.dispose();
  }
}

/// Reports the width its child is laid out at.
class _WidthReader extends SingleChildRenderObjectWidget {
  const _WidthReader({required this.onWidth, required super.child});

  final ValueChanged<double> onWidth;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderWidthReader(onWidth);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderWidthReader renderObject,
  ) => renderObject.onWidth = onWidth;
}

class _RenderWidthReader extends RenderProxyBox {
  _RenderWidthReader(this.onWidth);

  ValueChanged<double> onWidth;

  @override
  void performLayout() {
    super.performLayout();
    onWidth(size.width);
  }
}

class _PhotosLibraryEmptyTraversal {
  _PhotosLibraryEmptyTraversal({
    required this.loader,
    required this.session,
    required this.discovery,
    required this.refreshGeneration,
  });

  final PhotosLibraryMonthLoader loader;
  final AccountSession session;
  final bool discovery;
  int refreshGeneration;
  final visitedMonths = <String>{};
  final recheckedMonths = <String>{};
  String? candidateMonth;
  var busy = false;
  var advancing = false;
}

typedef _PhotosLibraryIndexContinuation = ({
  Object ticket,
  int issuedGeneration,
  int issuedRefreshGeneration,
  PhotosLibraryMonthLoader loader,
  AccountSession session,
  String? olderSourceKey,
  String? retryMonth,
  String? retrySourceKey,
  String? olderAdvanceToken,
  bool preserveMissingMonthRetry,
  _PhotosLibraryEmptyTraversal? emptyTraversal,
  String? emptyMonth,
});

/// Presents the online Library for one active account session.
///
/// This body owns and disposes its month loader and optional thumbnail loader.
/// It owns no route or API transport.
class PhotosLibraryScreen extends StatefulWidget {
  /// Creates the session-scoped Library body.
  const PhotosLibraryScreen({
    required this.session,
    required this.createLoader,
    required this.isSessionActive,
    this.renderMonth,
    this.createThumbnailLoader,
    this.createPreviewClient,
    this.openSourceFile,
    this.sendCopy,
    this.stillPreviewDriver,
    this.now,
    this.refreshRequest = 0,
    this.currentRefreshRequest,
    this.onRefreshStarted,
    this.onDestinationVisibilityChanged,
    this.onReauthenticate,
    this.readSucceeded,
    this.offline,
    this.onOpenBackup,
    super.key,
  }) : assert(renderMonth != null || createThumbnailLoader != null);

  /// The account that owns all of the loader's requests and visible items.
  final AccountSession session;

  /// Creates the memory-only month loader for [session].
  final PhotosLibraryLoaderFactory createLoader;

  /// Confirms that [session] is still the active app account.
  final bool Function(AccountSession session) isSessionActive;

  /// Renders the accepted month without taking over request or cache ownership.
  /// Optional custom month renderer, retained for composition and tests.
  final PhotosLibraryMonthRenderer? renderMonth;

  /// Creates the memory-only authenticated thumbnail loader for [session].
  /// When omitted, [renderMonth] must provide the month body.
  final PhotosLibraryThumbnailLoaderFactory? createThumbnailLoader;

  /// Builds the same account-bound client used by album still previews.
  /// The client must use Library policy and must not end the active session.
  final PhotosLibraryPreviewClientFactory? createPreviewClient;

  /// Offers "Send copy" in the still preview when set.
  final PhotosSendCopyService? sendCopy;

  /// Opens a source file while the requesting panel is current, when hosted in Hub.
  final SourceFileOpener? openSourceFile;

  /// Lets a test move the open still preview as a person will in group 2.
  @visibleForTesting
  final PhotosLibraryStillPreviewDriver? stillPreviewDriver;

  /// Clock used for retry deadlines.
  final DateTime Function()? now;

  /// Incremented by the parent when navigation returns to Library.
  final int refreshRequest;

  /// Reads the app-owned refresh request before this retained widget rebuilds.
  ///
  /// Stale completions can then yield to a return refresh requested by
  /// navigation, even before [didUpdateWidget] receives the new value.
  final int Function()? currentRefreshRequest;

  /// Invalidates requests synchronously before a refresh starts.
  final VoidCallback? onRefreshStarted;

  /// Invalidates requests when Library becomes hidden or visible.
  final ValueChanged<bool>? onDestinationVisibilityChanged;

  /// Opens sign-in again without ending this account's session.
  final VoidCallback? onReauthenticate;

  /// Told whether the bucket list read succeeded in this session, so the app can offer Search
  /// only after it did. It is only written, and it changes nothing here.
  final ValueNotifier<bool>? readSucceeded;

  /// Whether the months shown are the saved copy; the screen then says so and offers Retry.
  final ValueListenable<bool>? offline;

  /// Leads an empty Library to the phone's backup; null where none can start.
  final VoidCallback? onOpenBackup;

  @override
  State<PhotosLibraryScreen> createState() => _PhotosLibraryScreenState();
}

class _PhotosLibraryScreenState extends State<PhotosLibraryScreen>
    with WidgetsBindingObserver {
  late PhotosLibraryMonthLoader _loader;
  PhotosLibraryThumbnailLoader? _thumbnailLoader;
  final _previewOwnership = _PhotosLibraryPreviewOwnership();

  /// The grid's own focus scope, replaced after an automatic dismissal so the
  /// route's remembered focus can never lead back to a stale tile.
  var _gridScope = _newGridScope();
  final _retiredGridScopes = <FocusScopeNode>[];
  var _gridEpoch = 0;
  var _gridBumpScheduled = false;

  /// Where a viewer closed by Back returns focus and scroll to.
  final _tileReturn = PhotosLibraryTileReturn();
  var _gridScopesDisposed = false;

  /// The safe targets of an automatic dismissal: the month heading, and the
  /// Library region around the status. Neither is a tab stop.
  final _headingFocus = FocusNode(
    debugLabel: 'photos-library-month-heading',
    skipTraversal: true,
  );
  final _regionFocus = FocusNode(
    debugLabel: 'photos-library-region',
    skipTraversal: true,
  );
  var _monthBodyShown = false;

  /// The still preview that is open, wherever it is shown.
  _OpenStill? _still;

  /// The width of the Library's own area, after navigation and safe areas.
  var _width = 0.0;
  var _placeScheduled = false;

  /// Whether the person can see the Library. Hub says so only by muting a hidden page's tickers.
  var _onScreen = true;
  final _previewRetryDeadlines = <String, DateTime>{};
  var _disposedForPreview = false;
  var _indexAcceptedValue = false;

  bool get _indexAccepted => _indexAcceptedValue;

  set _indexAccepted(bool accepted) {
    _indexAcceptedValue = accepted;
    _publishRead();
  }

  /// A saved copy, of the month list or of one month, is no successful read.
  void _publishRead() =>
      _readPublisher.publish(_indexAccepted && widget.offline?.value != true);

  late final _readPublisher = PhotosLibraryReadPublisher(
    sink: () => widget.readSucceeded,
    mounted: () => mounted,
  );

  var _clearing = false;
  var _reauthenticationRequired = false;
  var _retryIndex = false;
  String? _retryMonth;
  String? _retryMonthSourceKey;
  PhotosLibraryStatus? _status;
  PhotosLibraryStatus? _retryIntentInFlight;
  final _revalidatedMissingMonths = <String>{};
  Object? _handledError;
  PhotosLibraryRequest? _handledRequest;
  String? _handledMonth;
  int _loadGeneration = 0;
  int _failureGeneration = 0;
  int? _requestRefreshGeneration;
  int? _latestOwnerGeneration;
  String? _selectedMonthKey;
  int _monthScrollIdentity = 0;
  int? _autoSkipEmptyMonthGeneration;
  bool _loadingLatest = false;
  bool _refreshAfterLoad = false;
  bool _resetRetriesAfterLoad = false;
  bool _autoSkipEmptyAfterLoad = false;
  final _refreshWaiters = <Completer<void>>[];
  bool _wasInactive = false;
  var _destinationVisible = true;
  ValueNotifier<bool>? _destinationVisibility;
  Listenable? _reselected;
  String? _olderAdvanceToken;
  var _olderAdvanceSerial = 0;
  DateTime? _retryNotBefore;
  Timer? _retryTimer;
  bool _deferredIndexRefresh = false;
  String? _deferredOlderSourceKey;
  String? _deferredRetryMonth;
  String? _deferredRetrySourceKey;
  int? _deferredRefreshGeneration;
  int? _deferredOperationGeneration;
  bool _deferredExplicitRetry = false;
  PhotosLibraryMonthLoader? _deferredLoader;
  AccountSession? _deferredSession;
  _PhotosLibraryIndexContinuation? _pendingIndexContinuation;
  _PhotosLibraryEmptyTraversal? _emptyTraversal;
  VoidCallback? _loaderListener;
  VoidCallback? _thumbnailListener;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.offline?.addListener(_publishRead);
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        unawaited(
          _loadLatest(resetMissingMonthRetries: true, autoSkipEmptyMonth: true),
        );
      }
    });
  }

  @override
  void didUpdateWidget(PhotosLibraryScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.offline, widget.offline)) {
      oldWidget.offline?.removeListener(_publishRead);
      widget.offline?.addListener(_publishRead);
    }
    if (!identical(oldWidget.session, widget.session)) {
      _previewRetryDeadlines.clear();
      _albumDeadline = null;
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
  void didChangeDependencies() {
    super.didChangeDependencies();
    _destinationVisibility = PhotosLibraryVisibility.listenableOf(context);
    final reselected = PhotosLibraryVisibility.reselectedOf(context);
    if (!identical(_reselected, reselected)) {
      _reselected?.removeListener(_backToTop);
      _reselected = reselected?..addListener(_backToTop);
    }
    final visible = _isDestinationVisible;
    if (_destinationVisible != visible) {
      _destinationVisible = visible;
      widget.onDestinationVisibilityChanged?.call(visible);
    }
    final onScreen = visible && TickerMode.valuesOf(context).enabled;
    if (_onScreen != onScreen) {
      _onScreen = onScreen;
    }
    // Larger text may no longer leave room for both.
    MediaQuery.textScalerOf(context);
    ModalRoute.isCurrentOf(context);
    _schedulePlaceStill();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && _isDestinationVisible) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
    }
  }

  /// Moves the open still before the first frame of a window too narrow for both.
  ///
  /// A covered Library is not laid out, so it could not say that both fit now. The page stops
  /// hiding it for the frame that measures it.
  @override
  void didChangeMetrics() {
    final still = _still;
    if (still == null) return;
    if (_windowWidth < _bothFitWidth) return _placeStill();
    final route = still.route;
    if (route == null || !route.canMove) return;
    final page = route.overlayEntries.first..opaque = false;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _placeStill();
      if (identical(_still?.route, route) && route.isActive) page.opaque = true;
    });
  }

  /// Whether no other page, such as a playing clip, is over the Library.
  bool get _onTop => ModalRoute.isCurrentOf(context) ?? true;

  bool get _isDestinationVisible =>
      _destinationVisibility?.value ?? _destinationVisible;

  @override
  void deactivate() {
    _disposedForPreview = true;
    _previewOwnership.invalidate();
    super.deactivate();
  }

  @override
  void activate() {
    super.activate();
    _disposedForPreview = false;
  }

  @override
  void dispose() {
    _disposedForPreview = true;
    _reselected?.removeListener(_backToTop);
    _previewOwnership.invalidate();
    WidgetsBinding.instance.removeObserver(this);
    widget.offline?.removeListener(_publishRead);
    _retryTimer?.cancel();
    final listener = _loaderListener;
    if (listener != null) _loader.removeListener(listener);
    final thumbnailListener = _thumbnailListener;
    if (thumbnailListener != null) {
      _thumbnailLoader?.removeListener(thumbnailListener);
    }
    _loader.dispose();
    _thumbnailLoader?.dispose();
    _previewOwnership.dispose();
    _gridScopesDisposed = true;
    _headingFocus.dispose();
    _regionFocus.dispose();
    _gridScope.dispose();
    for (final scope in _retiredGridScopes) {
      scope.dispose();
    }
    _retiredGridScopes.clear();
    final still = _still;
    _still = null;
    if (still?.route == null) still?.dispose();
    for (final waiter in _refreshWaiters) {
      if (!waiter.isCompleted) waiter.complete();
    }
    super.dispose();
  }

  void _createLoader() {
    _loader = widget.createLoader(widget.session);
    final owner = _loader;
    final session = widget.session;
    // The request's typed 401 is delivered through the thumbnail loader so it
    // can be checked against the exact accepted month and screen generation.
    _thumbnailLoader = widget.createThumbnailLoader?.call(
      session,
      (_) async {},
    );
    final thumbnails = _thumbnailLoader;
    if (thumbnails != null) {
      thumbnails.bindScopeGuard(
        (month, item, generation) =>
            mounted &&
            identical(owner, _loader) &&
            identical(session, widget.session) &&
            generation == _loadGeneration &&
            _isCurrentSession() &&
            _isDestinationVisible &&
            owner.containsAcceptedItem(month, item),
      );
      _thumbnailListener = () =>
          _onThumbnailChanged(thumbnails, owner, session);
      thumbnails.addListener(_thumbnailListener!);
    }
    _loaderListener = () => _onLoaderChanged(owner);
    owner.addListener(_loaderListener!);
  }

  void _replaceLoader() {
    _tileReturn
      ..place = null
      ..shownMonth = null;
    ++_loadGeneration;
    _previewOwnership.invalidate();
    _retryTimer?.cancel();
    _retryTimer = null;
    final listener = _loaderListener;
    if (listener != null) _loader.removeListener(listener);
    final thumbnailListener = _thumbnailListener;
    if (thumbnailListener != null) {
      _thumbnailLoader?.removeListener(thumbnailListener);
    }
    _loader.dispose();
    _thumbnailLoader?.dispose();
    _thumbnailLoader = null;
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
      _emptyTraversal = null;
      _selectMonth(null);
      _autoSkipEmptyMonthGeneration = null;
      _clearDeferredRetryIntent();
      _pendingIndexContinuation = null;
    });
    for (final waiter in _refreshWaiters) {
      if (!waiter.isCompleted) waiter.complete();
    }
    _refreshWaiters.clear();
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        unawaited(
          _loadLatest(resetMissingMonthRetries: true, autoSkipEmptyMonth: true),
        );
      }
    });
  }

  /// Waits for the eligible moment of an automatic dismissal, then focuses the
  /// safe target once: when the viewer's route is gone, or, when another route
  /// covered it, when that route pops. A route still on top then ends it.
  void _awaitSafeTarget(_StillPreviewRoute route, Future<void> routeGone) {
    Route<dynamic>? top;
    route.navigator?.popUntil((r) {
      top = r;
      return true;
    });
    final covering = top;
    final moment = covering == null || identical(covering, route)
        ? routeGone
        : covering.popped;
    unawaited(
      moment.then<void>(
        (_) => WidgetsBinding.instance
          ..addPostFrameCallback((_) => _focusSafeTarget())
          ..ensureVisualUpdate(),
      ),
    );
  }

  void _focusSafeTarget({int frame = 0, bool announce = true}) {
    if (!mounted ||
        _disposedForPreview ||
        !_isCurrentSession() ||
        ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    final heading = _headingFocus;
    final headingContext = heading.context;
    // A detached node keeps its last context, and asking it for focus would
    // queue the request until it is next attached, so it is judged attached.
    if (_monthBodyShown &&
        !_reauthenticationRequired &&
        headingContext != null &&
        headingContext.mounted &&
        heading.parent != null) {
      if (!identical(heading.enclosingScope, _gridScope) && frame < 4) {
        // Still under the retired scope: wait for the replacement.
        WidgetsBinding.instance
          ..addPostFrameCallback(
            (_) => _focusSafeTarget(frame: frame + 1, announce: announce),
          )
          ..ensureVisualUpdate();
        return;
      }
      if (identical(heading.enclosingScope, _gridScope) &&
          heading.canRequestFocus) {
        heading.requestFocus();
        if (announce) _announceClosed();
        unawaited(
          Scrollable.ensureVisible(
            headingContext,
            alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtStart,
          ),
        );
        return;
      }
    }
    final region = _regionFocus;
    if (region.context?.mounted == true && region.parent != null) {
      region.requestFocus();
      if (announce) _announceClosed();
    }
  }

  /// The one neutral announcement, naming no asset. After a 401 the
  /// reauthentication live region is the only announcement.
  void _announceClosed() {
    if (_reauthenticationRequired) return;
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        'Preview closed',
        Directionality.of(context),
      ),
    );
  }

  bool _isCurrentSession() => mounted && widget.isSessionActive(widget.session);

  /// A grid scope hands Tab and the arrow keys to the surrounding controls at
  /// its edges, so the keyboard can leave the tiles for Account and navigation.
  static FocusScopeNode _newGridScope() => FocusScopeNode(
    debugLabel: 'photos-library-grid',
    traversalEdgeBehavior: TraversalEdgeBehavior.parentScope,
    directionalTraversalEdgeBehavior: TraversalEdgeBehavior.parentScope,
  );

  /// Called by a viewer that retires on its own, with the epoch it opened in.
  /// The scope that holds the remembered tile stops taking focus at once, so
  /// the pop cannot restore it; a fresh scope replaces it after the frame.
  /// Returns false when [epoch] is stale, so the caller must do nothing more.
  bool _retireGridScope(int epoch) {
    if (_gridScopesDisposed || epoch != _gridEpoch) return false;
    _gridScope.canRequestFocus = false;
    if (_gridBumpScheduled) return true;
    _gridBumpScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _gridBumpScheduled = false;
      if (!mounted || epoch != _gridEpoch) return;
      final retired = _gridScope;
      setState(() {
        _retiredGridScopes.add(retired);
        _gridScope = _newGridScope();
        _gridEpoch++;
      });
      // The rebuild detaches it; a node that is still listed is disposed once.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (_retiredGridScopes.remove(retired)) retired.dispose();
      });
    });
    return true;
  }

  void _onThumbnailChanged(
    PhotosLibraryThumbnailLoader thumbnails,
    PhotosLibraryMonthLoader owner,
    AccountSession session,
  ) {
    if (!mounted ||
        !identical(thumbnails, _thumbnailLoader) ||
        !identical(owner, _loader) ||
        !identical(session, widget.session) ||
        !_isCurrentSession()) {
      return;
    }
    for (final outcome in thumbnails.outcomes.toList()) {
      if (!thumbnails.markOutcomeHandled(outcome)) continue;
      final accepted = outcome.scope;
      if (accepted == null ||
          outcome.ownerGeneration != _loadGeneration ||
          !owner.containsAcceptedItem(accepted, outcome.item)) {
        thumbnails.discardOutcome(outcome);
        continue;
      }
      switch (outcome.failure) {
        case PhotosThumbnailRemoved():
          owner.removeAcceptedItem(accepted, outcome.item);
          thumbnails.evictDenied(outcome);
        case PhotosThumbnailReauthenticate():
          unawaited(
            _handleThumbnailReauthentication(
              owner,
              session,
              outcome.ownerGeneration,
            ),
          );
        case PhotosThumbnailRetryable():
          break;
      }
    }
  }

  void _selectMonth(String? key) {
    if (_selectedMonthKey != key) {
      _selectedMonthKey = key;
      _monthScrollIdentity++;
    }
  }

  bool _ownsEmptyTraversal(_PhotosLibraryEmptyTraversal traversal) =>
      mounted &&
      identical(_emptyTraversal, traversal) &&
      identical(traversal.loader, _loader) &&
      identical(traversal.session, widget.session) &&
      traversal.refreshGeneration == traversal.loader.refreshGeneration() &&
      _isCurrentSession();

  _PhotosLibraryEmptyTraversal _startEmptyTraversal({required bool discovery}) {
    final traversal = _PhotosLibraryEmptyTraversal(
      loader: _loader,
      session: widget.session,
      discovery: discovery,
      refreshGeneration: _loader.refreshGeneration(),
    );
    _emptyTraversal = traversal;
    return traversal;
  }

  _PhotosLibraryEmptyTraversal _ensureDiscoveryTraversal() {
    final existing = _emptyTraversal;
    if (existing != null &&
        existing.discovery &&
        identical(existing.loader, _loader) &&
        identical(existing.session, widget.session) &&
        existing.refreshGeneration == _loader.refreshGeneration()) {
      return existing;
    }
    return _startEmptyTraversal(discovery: true);
  }

  void _discardStaleIndexContinuation(PhotosLibraryMonthLoader loader) {
    final continuation = _pendingIndexContinuation;
    if (continuation == null ||
        !identical(continuation.loader, loader) ||
        continuation.issuedRefreshGeneration == loader.refreshGeneration()) {
      return;
    }
    _pendingIndexContinuation = null;
    final traversal = continuation.emptyTraversal;
    if (traversal != null && identical(_emptyTraversal, traversal)) {
      _retireEmptyTraversal(traversal);
    }
  }

  void _retireEmptyTraversal(_PhotosLibraryEmptyTraversal traversal) {
    if (identical(_emptyTraversal, traversal)) {
      _emptyTraversal = null;
      if (traversal.discovery) _autoSkipEmptyMonthGeneration = null;
    }
    if (identical(_pendingIndexContinuation?.emptyTraversal, traversal)) {
      _pendingIndexContinuation = null;
    }
  }

  void _publishCurrentLibraryState(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
  ) {
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !_isCurrentSession()) {
      return;
    }
    setState(() {});
  }

  void _discardStaleEmptyTraversal(PhotosLibraryMonthLoader loader) {
    final traversal = _emptyTraversal;
    if (traversal != null &&
        identical(traversal.loader, loader) &&
        traversal.refreshGeneration != loader.refreshGeneration()) {
      _retireEmptyTraversal(traversal);
    }
  }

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
    bool explicitRetry = false,
  }) {
    final deadline = _retryNotBefore;
    if (deadline == null) return;
    if (_hasDeferredRetryIntent &&
        (!identical(_deferredLoader, _loader) ||
            !identical(_deferredSession, widget.session) ||
            _deferredRefreshGeneration != _loader.refreshGeneration() ||
            _deferredOperationGeneration != _loadGeneration)) {
      _clearDeferredRetryIntent();
    }
    if (!_hasDeferredRetryIntent) {
      _deferredLoader = _loader;
      _deferredSession = widget.session;
      _deferredRefreshGeneration = _loader.refreshGeneration();
      _deferredOperationGeneration = _loadGeneration;
    }
    _deferredIndexRefresh |= refreshIndex;
    _deferredOlderSourceKey ??= olderSourceKey;
    _deferredRetryMonth ??= retryMonth;
    _deferredRetrySourceKey ??= retrySourceKey;
    _deferredExplicitRetry |= explicitRetry;
    _retryTimer?.cancel();
    final loader = _loader;
    final session = widget.session;
    final generation = _loadGeneration;
    final refreshGeneration = loader.refreshGeneration();
    final remaining = deadline.difference(_now);
    late final Timer timer;
    timer = Timer(remaining.isNegative ? Duration.zero : remaining, () {
      if (!identical(_retryTimer, timer)) return;
      _retryTimer = null;
      if (!mounted ||
          !identical(loader, _loader) ||
          !identical(session, widget.session) ||
          generation != _loadGeneration ||
          refreshGeneration != loader.refreshGeneration() ||
          _deferredRefreshGeneration != refreshGeneration ||
          _retryNotBefore != deadline) {
        _clearDeferredRetryIntent();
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
    if (!identical(_deferredLoader, _loader) ||
        !identical(_deferredSession, widget.session) ||
        _deferredRefreshGeneration != _loader.refreshGeneration() ||
        _deferredOperationGeneration != _loadGeneration ||
        !_isCurrentSession()) {
      _clearDeferredRetryIntent();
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

  ({
    bool refreshIndex,
    String? olderSourceKey,
    String? retryMonth,
    String? retrySourceKey,
  })
  _withIndexRefresh(
    ({
      bool refreshIndex,
      String? olderSourceKey,
      String? retryMonth,
      String? retrySourceKey,
    })
    intent, {
    String? olderSourceKey,
    String? retryMonth,
    String? retrySourceKey,
  }) => (
    refreshIndex: true,
    olderSourceKey: olderSourceKey ?? intent.olderSourceKey,
    retryMonth: retryMonth ?? intent.retryMonth,
    retrySourceKey: retrySourceKey ?? intent.retrySourceKey,
  );

  void _clearDeferredRetryIntent() {
    _deferredIndexRefresh = false;
    _deferredOlderSourceKey = null;
    _deferredRetryMonth = null;
    _deferredRetrySourceKey = null;
    _deferredExplicitRetry = false;
    _deferredRefreshGeneration = null;
    _deferredOperationGeneration = null;
    _deferredLoader = null;
    _deferredSession = null;
  }

  Future<void> _refreshIndexThenRetryTarget(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    String? olderSourceKey,
    String? retryMonth,
    String? retrySourceKey, {
    bool resetMissingMonthRetries = true,
  }) async {
    final sourceKey = olderSourceKey ?? retrySourceKey;
    var traversal = _emptyTraversal;
    if (traversal != null &&
        traversal.refreshGeneration != loader.refreshGeneration()) {
      _retireEmptyTraversal(traversal);
      traversal = null;
    }
    final olderAdvanceToken = _olderAdvanceToken;
    final refresh = _loadLatest(
      resetMissingMonthRetries: resetMissingMonthRetries,
      preservePendingContinuation: traversal != null,
    );
    if (traversal != null && !_ownsEmptyTraversal(traversal)) {
      traversal = null;
    }
    final issuedRefreshGeneration = loader.refreshGeneration();
    final issuedGeneration = _loadGeneration;
    if (sourceKey != null || retryMonth != null) {
      _pendingIndexContinuation = (
        ticket: Object(),
        issuedGeneration: issuedGeneration,
        issuedRefreshGeneration: issuedRefreshGeneration,
        loader: loader,
        session: session,
        olderSourceKey: olderSourceKey ?? sourceKey,
        retryMonth: retryMonth,
        retrySourceKey: retrySourceKey,
        olderAdvanceToken: olderAdvanceToken,
        preserveMissingMonthRetry: !resetMissingMonthRetries,
        emptyTraversal: traversal,
        emptyMonth: null,
      );
    }
    await refresh;
  }

  Future<void> _resumeIndexContinuation(
    _PhotosLibraryIndexContinuation continuation,
    int generation,
  ) async {
    if (identical(continuation.ticket, _pendingIndexContinuation?.ticket) &&
        continuation.issuedRefreshGeneration !=
            continuation.loader.refreshGeneration()) {
      _pendingIndexContinuation = null;
      final traversal = continuation.emptyTraversal;
      if (traversal != null && identical(_emptyTraversal, traversal)) {
        _retireEmptyTraversal(traversal);
      }
      return;
    }
    if (!identical(continuation.ticket, _pendingIndexContinuation?.ticket) ||
        !mounted ||
        !identical(continuation.loader, _loader) ||
        !identical(continuation.session, widget.session) ||
        continuation.issuedRefreshGeneration !=
            continuation.loader.refreshGeneration() ||
        generation != _loadGeneration ||
        !_isCurrentSession() ||
        continuation.issuedGeneration != generation ||
        !_indexAccepted ||
        _status != null ||
        _reauthenticationRequired ||
        _retryIsBlocked) {
      return;
    }
    final emptyTraversal = continuation.emptyTraversal;
    final emptyMonth = continuation.emptyMonth;
    if (emptyTraversal != null && emptyMonth != null) {
      _pendingIndexContinuation = null;
      emptyTraversal.busy = false;
      emptyTraversal.advancing = false;
      await _continueEmptyTraversal(
        continuation.loader,
        continuation.session,
        generation,
        emptyTraversal,
        emptyMonth,
      );
      return;
    }
    final sourceKey =
        continuation.olderSourceKey ?? continuation.retrySourceKey;
    if (sourceKey != null) {
      if (_selectedMonthKey != sourceKey) {
        _pendingIndexContinuation = null;
        return;
      }
      final keys = continuation.loader.monthKeys;
      final index = keys.indexOf(sourceKey);
      if (index < 0 || index + 1 >= keys.length) {
        _pendingIndexContinuation = null;
        return;
      }
      final target = keys[index + 1];
      if (continuation.retryMonth != null &&
          target != continuation.retryMonth) {
        _pendingIndexContinuation = null;
        return;
      }
      _pendingIndexContinuation = null;
      if (continuation.loader.activeMonthKey == sourceKey) {
        await _loadOlderMonth(
          continuation.loader,
          continuation.session,
          generation,
          sourceKey,
          traversal: continuation.emptyTraversal,
          advanceToken: continuation.olderAdvanceToken,
        );
      } else {
        _selectMonth(target);
        await continuation.loader.activateMonth(target);
      }
      return;
    }
    final month = continuation.retryMonth;
    if (month == null || !continuation.loader.monthKeys.contains(month)) {
      _pendingIndexContinuation = null;
      return;
    }
    _pendingIndexContinuation = null;
    await _retryMonthRequest(
      month,
      continuation.loader,
      continuation.session,
      generation,
      sourceKey: continuation.retrySourceKey,
    );
  }

  Future<void> _loadLatest({
    required bool resetMissingMonthRetries,
    bool autoSkipEmptyMonth = false,
    bool preservePendingContinuation = false,
    bool preserveDeferredRetryIntent = false,
  }) async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (preserveDeferredRetryIntent && _retryIsBlocked) {
      // A pull inside a cooldown invalidates nothing: the visible month stays
      // authorized, and the deadline rechecks the index and then retries the
      // Older month that was queued.
      final queuedMonth = _hasDeferredRetryIntent ? null : _retryMonth;
      final queuedSource = queuedMonth == null ? null : _retryMonthSourceKey;
      _scheduleRetryAtDeadline(
        refreshIndex: true,
        olderSourceKey: queuedSource,
        retryMonth: queuedMonth,
        retrySourceKey: queuedSource,
      );
      return;
    }
    final generationBeforeRefresh = _loader.refreshGeneration();
    widget.onRefreshStarted?.call();
    final requestRefreshGeneration = _loader.refreshGeneration();
    // Publish the accepted generation before loadLatest synchronously notifies
    // listeners. Otherwise _onLoaderChanged can interpret this intentional
    // refresh as stale and launch a duplicate replacement request.
    _requestRefreshGeneration = requestRefreshGeneration;
    final previousTraversal = _emptyTraversal;
    final previousContinuation = _pendingIndexContinuation;
    if (preservePendingContinuation) {
      // Only a bump this call made may carry intent forward; one that was
      // already pending made that intent stale.
      if (previousTraversal != null &&
          identical(previousTraversal.loader, _loader) &&
          identical(previousTraversal.session, widget.session) &&
          previousTraversal.refreshGeneration == generationBeforeRefresh) {
        previousTraversal.refreshGeneration = requestRefreshGeneration;
      }
      if (previousContinuation != null &&
          identical(previousContinuation.loader, _loader) &&
          identical(previousContinuation.session, widget.session) &&
          previousContinuation.issuedRefreshGeneration ==
              generationBeforeRefresh) {
        _rebindIndexContinuation(
          previousContinuation.issuedGeneration,
          requestRefreshGeneration,
        );
      }
    }
    if (preserveDeferredRetryIntent &&
        _hasDeferredRetryIntent &&
        _deferredRefreshGeneration == generationBeforeRefresh) {
      _deferredRefreshGeneration = requestRefreshGeneration;
    }
    _discardStaleIndexContinuation(_loader);
    _discardStaleEmptyTraversal(_loader);
    if ((previousTraversal != null &&
            !identical(_emptyTraversal, previousTraversal)) ||
        (previousContinuation != null &&
            !identical(_pendingIndexContinuation, previousContinuation))) {
      autoSkipEmptyMonth = false;
    }
    if (!preservePendingContinuation) _pendingIndexContinuation = null;
    final continuingEmptyTraversal =
        preservePendingContinuation &&
        (_pendingIndexContinuation?.emptyTraversal != null ||
            _emptyTraversal != null);
    if (!autoSkipEmptyMonth && !continuingEmptyTraversal) {
      _emptyTraversal = null;
    }
    if (!preserveDeferredRetryIntent && _deferredExplicitRetry) {
      _deferredIndexRefresh = true;
      _deferredOlderSourceKey = null;
    } else if (!preserveDeferredRetryIntent) {
      _clearDeferredRetryIntent();
    }
    if (_retryIsBlocked) {
      _scheduleRetryAtDeadline(refreshIndex: true);
      return;
    }
    final deferred = _takeDeferredRetryIntent();
    if (deferred != null) {
      await _runDeferredRetryIntent(
        deferred.refreshIndex ? deferred : _withIndexRefresh(deferred),
        _loader,
        widget.session,
      );
      return;
    }
    final resetRetries =
        resetMissingMonthRetries &&
        !(_pendingIndexContinuation?.preserveMissingMonthRetry ?? false);
    if (_loadingLatest) {
      final generation = ++_loadGeneration;
      if (preservePendingContinuation) {
        _rebindIndexContinuation(generation, requestRefreshGeneration);
      }
      _refreshAfterLoad = true;
      _resetRetriesAfterLoad |= resetRetries;
      _autoSkipEmptyAfterLoad = autoSkipEmptyMonth;
      final waiter = Completer<void>();
      _refreshWaiters.add(waiter);
      _invalidateForRefresh();
      return waiter.future;
    }
    final generation = ++_loadGeneration;
    if (preservePendingContinuation) {
      _rebindIndexContinuation(generation, requestRefreshGeneration);
    }
    return _runLatest(generation, resetRetries, autoSkipEmptyMonth);
  }

  void _rebindIndexContinuation(int generation, int refreshGeneration) {
    final continuation = _pendingIndexContinuation;
    if (continuation == null) return;
    _pendingIndexContinuation = (
      ticket: continuation.ticket,
      issuedGeneration: generation,
      issuedRefreshGeneration: refreshGeneration,
      loader: continuation.loader,
      session: continuation.session,
      olderSourceKey: continuation.olderSourceKey,
      retryMonth: continuation.retryMonth,
      retrySourceKey: continuation.retrySourceKey,
      olderAdvanceToken: continuation.olderAdvanceToken,
      preserveMissingMonthRetry: continuation.preserveMissingMonthRetry,
      emptyTraversal: continuation.emptyTraversal,
      emptyMonth: continuation.emptyMonth,
    );
  }

  void _invalidateForRefresh() {
    _tileReturn.keepPlace();
    _previewOwnership.invalidate();
    _clearing = true;
    _loader.clear();
    _clearing = false;
    _thumbnailLoader?.clear();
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

  Future<void> _runLatest(
    int generation,
    bool resetMissingMonthRetries,
    bool autoSkipEmptyMonth,
  ) async {
    final loader = _loader;
    _tileReturn.keepPlace();
    _previewOwnership.invalidate();
    final refreshRequest = widget.refreshRequest;
    _autoSkipEmptyMonthGeneration = autoSkipEmptyMonth ? generation : null;
    if (autoSkipEmptyMonth) _ensureDiscoveryTraversal();
    _retryTimer?.cancel();
    _retryTimer = null;
    _loadingLatest = true;
    _latestOwnerGeneration = generation;
    _thumbnailLoader?.clear();
    final failureGeneration = _failureGeneration;
    final requestRefreshGeneration = loader.refreshGeneration();
    _requestRefreshGeneration = requestRefreshGeneration;
    if (resetMissingMonthRetries) {
      _revalidatedMissingMonths.clear();
      final continuingEmptyTraversal =
          _pendingIndexContinuation?.emptyTraversal != null ||
          _emptyTraversal != null;
      if (!autoSkipEmptyMonth && !continuingEmptyTraversal) {
        _emptyTraversal = null;
      }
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
    _discardStaleIndexContinuation(loader);
    _discardStaleEmptyTraversal(loader);
    if (_refreshAfterLoad) {
      final resetRetries = _resetRetriesAfterLoad;
      final autoSkipEmpty = _autoSkipEmptyAfterLoad;
      final waiters = List<Completer<void>>.of(_refreshWaiters);
      _refreshWaiters.clear();
      _refreshAfterLoad = false;
      _resetRetriesAfterLoad = false;
      _autoSkipEmptyAfterLoad = false;
      if (!_isDestinationVisible) {
        for (final waiter in waiters) {
          if (!waiter.isCompleted) waiter.complete();
        }
        return;
      }
      try {
        await _runLatest(_loadGeneration, resetRetries, autoSkipEmpty);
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
      _scheduleUnclaimedStaleRefresh(loader, refreshRequest);
      return;
    }
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    setState(() => _indexAccepted = loader.indexError == null);
    _onLoaderChanged(loader);
    if (generation == _loadGeneration) {
      final continuation = _pendingIndexContinuation;
      if (continuation != null) {
        await _resumeIndexContinuation(continuation, generation);
      }
    }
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
    String sourceKey, {
    _PhotosLibraryEmptyTraversal? traversal,
    String? advanceToken,
  }) async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (!_ownsOlderCallback(loader, session, generation, sourceKey)) return;
    final token =
        advanceToken ?? '$generation:$sourceKey:${++_olderAdvanceSerial}';
    final inheritedToken =
        advanceToken != null && _olderAdvanceToken == advanceToken;
    if ((_olderAdvanceToken != null && !inheritedToken) ||
        (_retryIsBlocked &&
            _deferredOlderSourceKey == sourceKey &&
            !inheritedToken)) {
      return;
    }
    if (!inheritedToken) _olderAdvanceToken = token;
    final failureGeneration = _failureGeneration;
    final operation = traversal ?? _startEmptyTraversal(discovery: false);
    try {
      if (!_ownsEmptyTraversal(operation) || operation.discovery) return;
      _autoSkipEmptyMonthGeneration = null;
      final deferred = _takeDeferredRetryIntent();
      if (deferred != null) {
        await _runDeferredRetryIntent(
          _withIndexRefresh(deferred, olderSourceKey: sourceKey),
          loader,
          session,
        );
        return;
      }
      if (_retryIsBlocked) {
        _scheduleRetryAtDeadline(refreshIndex: true, olderSourceKey: sourceKey);
        return;
      }
      if (!_ownsOlderAdvance(loader, session, generation, sourceKey, token)) {
        return;
      }
      final keys = loader.monthKeys;
      final index = keys.indexOf(sourceKey);
      if (index < 0 || index + 1 >= keys.length) {
        _retireEmptyTraversal(operation);
        return;
      }
      final older = keys[index + 1];
      operation.candidateMonth = older;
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
          _selectMonth(older);
          operation.candidateMonth = older;
          await loader.activateMonth(older);
          if (!_ownsEmptyTraversal(operation) ||
              generation != _loadGeneration ||
              _olderAdvanceToken != token ||
              loader.activeMonthKey != older) {
            return;
          }
          final acceptedKeys = loader.monthKeys;
          final acceptedIndex = acceptedKeys.indexOf(sourceKey);
          if (acceptedIndex < 0 ||
              acceptedIndex + 1 >= acceptedKeys.length ||
              acceptedKeys[acceptedIndex + 1] != older) {
            return;
          }
          _clearRecoveredOlderRetry(
            loader,
            session,
            generation,
            failureGeneration,
            sourceKey,
            older,
          );
          if (loader.loadedMonths[older]?.isEmpty == true &&
              loader.isServerEmptyMonth(older)) {
            await _refreshIndexThenAdvanceOlder(
              loader,
              session,
              generation,
              older,
              operation,
            );
          } else {
            _emptyTraversal = null;
          }
        }
      }
    } finally {
      if (!inheritedToken && _olderAdvanceToken == token) {
        _olderAdvanceToken = null;
      }
    }
  }

  /// Answers a tap on the Library destination while it is shown: to the top of
  /// the month, and from there to the newest month.
  void _backToTop() {
    if (!mounted || ModalRoute.isCurrentOf(context) == false) return;
    if (_tileReturn.backToTop?.call() ?? false) return;
    final active = _loader.activeMonthKey;
    if (active == null) return;
    unawaited(
      _loadNewerMonth(
        _loader,
        widget.session,
        _loadGeneration,
        active,
        newest: true,
      ),
    );
  }

  /// Opens the month after [sourceKey] at its end, where scrolling up from
  /// [sourceKey] leads, or the [newest] month at its top. The loader usually
  /// still holds the month after [sourceKey].
  Future<void> _loadNewerMonth(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    String sourceKey, {
    bool newest = false,
  }) async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (!_ownsOlderCallback(loader, session, generation, sourceKey)) return;
    final keys = loader.monthKeys;
    final index = keys.indexOf(sourceKey);
    if (index <= 0) return;
    final newer = keys[newest ? 0 : index - 1];
    if (_retryIsBlocked && !loader.loadedMonths.containsKey(newer)) return;
    _abandonOlderMonth();
    _selectMonth(newer);
    _tileReturn.place = newest
        ? null
        : PhotosLibraryPlace.end(
            bucketKey: newer,
            scrollIdentity: _monthScrollIdentity,
          );
    await loader.activateMonth(newer);
  }

  /// Drops a pending or failed step to an older month, because the person went
  /// the other way.
  void _abandonOlderMonth() {
    _olderAdvanceToken = null;
    _emptyTraversal = null;
    _pendingIndexContinuation = null;
    _autoSkipEmptyMonthGeneration = null;
    if (_retryMonth == null) return;
    _clearDeferredRetryIntent();
    setState(() {
      _status = null;
      _retryMonth = null;
      _retryMonthSourceKey = null;
      _handledError = null;
      _handledRequest = null;
      _handledMonth = null;
    });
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

  bool _clearRecoveredOlderRetry(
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
      return false;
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
    return true;
  }

  Future<void> _refreshIndexThenAdvanceOlder(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    String emptyMonth,
    _PhotosLibraryEmptyTraversal traversal,
  ) async {
    if (!_ownsEmptyTraversal(traversal) ||
        !identical(loader, traversal.loader) ||
        !identical(session, traversal.session) ||
        generation != _loadGeneration ||
        traversal.busy) {
      return;
    }
    traversal.busy = true;
    traversal.candidateMonth = emptyMonth;
    traversal.recheckedMonths.add(emptyMonth);
    final refresh = _loadLatest(
      resetMissingMonthRetries: false,
      autoSkipEmptyMonth: traversal.discovery,
      preservePendingContinuation: true,
    );
    if (!_ownsEmptyTraversal(traversal)) {
      await refresh;
      return;
    }
    final refreshGeneration = _loadGeneration;
    final issuedRefreshGeneration = loader.refreshGeneration();
    _pendingIndexContinuation = (
      ticket: Object(),
      issuedGeneration: refreshGeneration,
      issuedRefreshGeneration: issuedRefreshGeneration,
      loader: loader,
      session: session,
      olderSourceKey: emptyMonth,
      retryMonth: null,
      retrySourceKey: null,
      olderAdvanceToken: null,
      preserveMissingMonthRetry: true,
      emptyTraversal: traversal,
      emptyMonth: emptyMonth,
    );
    try {
      await refresh;
    } finally {
      if (_ownsEmptyTraversal(traversal)) traversal.busy = false;
    }
  }

  Future<void> _continueEmptyTraversal(
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation,
    _PhotosLibraryEmptyTraversal traversal,
    String emptyMonth,
  ) async {
    if (!_ownsEmptyTraversal(traversal) ||
        !identical(loader, traversal.loader) ||
        !identical(session, traversal.session) ||
        generation != _loadGeneration ||
        traversal.advancing ||
        _retryIsBlocked ||
        !_indexAccepted ||
        _status != null ||
        _reauthenticationRequired) {
      return;
    }
    traversal.advancing = true;
    try {
      final keys = loader.monthKeys;
      final index = keys.indexOf(emptyMonth);
      if (index < 0) {
        _retireEmptyTraversal(traversal);
        _publishCurrentLibraryState(loader, session, generation);
        return;
      }
      if (loader.activeMonthKey != emptyMonth) {
        _selectMonth(emptyMonth);
        await loader.activateMonth(emptyMonth);
        if (!_ownsEmptyTraversal(traversal) ||
            generation != _loadGeneration ||
            _status != null ||
            _reauthenticationRequired) {
          return;
        }
      }
      final selectedItems = loader.loadedMonths[emptyMonth];
      if (selectedItems == null) return;
      if (selectedItems.isNotEmpty || !loader.isServerEmptyMonth(emptyMonth)) {
        _retireEmptyTraversal(traversal);
        _publishCurrentLibraryState(loader, session, generation);
        return;
      }
      if (!traversal.visitedMonths.contains(emptyMonth) &&
          traversal.visitedMonths.length >= 3) {
        _retireEmptyTraversal(traversal);
        _publishCurrentLibraryState(loader, session, generation);
        return;
      }
      traversal.visitedMonths.add(emptyMonth);
      if (index + 1 >= keys.length) {
        _retireEmptyTraversal(traversal);
        _publishCurrentLibraryState(loader, session, generation);
        return;
      }
      final next = keys[index + 1];
      if (traversal.visitedMonths.contains(next)) {
        _retireEmptyTraversal(traversal);
        _publishCurrentLibraryState(loader, session, generation);
        return;
      }
      traversal.candidateMonth = next;
      _selectMonth(next);
      await loader.activateMonth(next);
      if (!_ownsEmptyTraversal(traversal) ||
          generation != _loadGeneration ||
          _retryIsBlocked ||
          !_indexAccepted ||
          _status != null ||
          _reauthenticationRequired) {
        return;
      }
      final nextItems = loader.loadedMonths[next];
      if (nextItems == null) return;
      if (nextItems.isEmpty && loader.isServerEmptyMonth(next)) {
        if (traversal.visitedMonths.length >= 3) {
          _retireEmptyTraversal(traversal);
          _publishCurrentLibraryState(loader, session, generation);
          return;
        }
        await _refreshIndexThenAdvanceOlder(
          loader,
          session,
          generation,
          next,
          traversal,
        );
      } else {
        _retireEmptyTraversal(traversal);
        _publishCurrentLibraryState(loader, session, generation);
      }
    } finally {
      if (_ownsEmptyTraversal(traversal)) traversal.advancing = false;
    }
  }

  /// Lets the open still preview re-read its order, after the frame when a
  /// build is running, because the loader can change while the tree is built.
  void _notifyStillOrderChanged() {
    final changes = _still?.orderChanges;
    if (changes == null) return;
    if (WidgetsBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && identical(_still?.orderChanges, changes)) {
          changes.value++;
        }
      });
    } else {
      changes.value++;
    }
  }

  void _onLoaderChanged(PhotosLibraryMonthLoader owner) {
    if (_clearing || !mounted || !identical(owner, _loader)) return;
    _previewOwnership.recheck();
    _notifyStillOrderChanged();
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    _thumbnailLoader?.retainAcceptedMonths(
      owner.acceptedMonths,
      ownerGeneration: _loadGeneration,
    );
    _discardStaleIndexContinuation(owner);
    _discardStaleEmptyTraversal(owner);
    if (_status != null || _reauthenticationRequired) {
      setState(() {});
      return;
    }
    final requestedRefresh = _requestRefreshGeneration;
    if (requestedRefresh != null &&
        requestedRefresh != _loader.refreshGeneration()) {
      _pendingIndexContinuation = null;
      final traversal = _emptyTraversal;
      if (traversal != null) _retireEmptyTraversal(traversal);
      _clearing = true;
      _loader.clear();
      _clearing = false;
      _thumbnailLoader?.clear();
      setState(() {
        _indexAccepted = false;
        _status = null;
        _reauthenticationRequired = false;
        _retryMonth = null;
        _retryMonthSourceKey = null;
      });
      if (_parentRefreshRequest != widget.refreshRequest) {
        // Navigation already owns the return refresh; didUpdateWidget will
        // start it when the parent rebuilds with that request.
      } else if (_isDestinationVisible && _loadingLatest) {
        _refreshAfterLoad = true;
        _resetRetriesAfterLoad = true;
      } else if (_isDestinationVisible) {
        // A return from Albums advances the app's generation before the
        // retained widget receives its new refreshRequest. Let that explicit
        // parent update own the refresh; dispatching here can race it and
        // start a duplicate index read. If no parent refresh arrives, recover
        // after the current frame.
        _scheduleUnclaimedStaleRefresh(owner, widget.refreshRequest);
      } else {
        // A request from the now-hidden destination may finish, but it must
        // not cause another index read until the person returns to Library.
        _refreshAfterLoad = false;
        _resetRetriesAfterLoad = false;
        _autoSkipEmptyAfterLoad = false;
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
    final selected = _selectedMonthKey;
    if (selected != null && !_loader.monthKeys.contains(selected)) {
      _selectMonth(active);
    } else if (selected != null && active != selected) {
      unawaited(_loader.activateMonth(selected));
      return;
    } else if (active != null) {
      _selectMonth(active);
    } else {
      _selectMonth(null);
    }
    final monthError = active == null ? null : _loader.monthErrors[active];
    if (monthError != null) {
      _handleFailure(monthError, PhotosLibraryRequest.month, month: active);
      return;
    }
    final activeItems = active == null ? null : _loader.loadedMonths[active];
    final traversal = _emptyTraversal;
    final pendingTraversal = _pendingIndexContinuation;
    if (active != null &&
        activeItems != null &&
        activeItems.isEmpty &&
        _loader.isServerEmptyMonth(active) &&
        _autoSkipEmptyMonthGeneration == _loadGeneration &&
        traversal != null &&
        traversal.discovery &&
        _ownsEmptyTraversal(traversal)) {
      if (traversal.busy || traversal.advancing) return;
      if (pendingTraversal?.emptyTraversal == traversal &&
          pendingTraversal?.issuedGeneration == _loadGeneration &&
          identical(pendingTraversal?.loader, owner) &&
          identical(pendingTraversal?.session, widget.session) &&
          pendingTraversal?.issuedRefreshGeneration ==
              owner.refreshGeneration()) {
        return;
      }
      if (traversal.recheckedMonths.add(active)) {
        unawaited(
          _refreshIndexThenAdvanceOlder(
            _loader,
            widget.session,
            _loadGeneration,
            active,
            traversal,
          ),
        );
      } else {
        unawaited(
          _continueEmptyTraversal(
            _loader,
            widget.session,
            _loadGeneration,
            traversal,
            active,
          ),
        );
      }
      return;
    }
    // A loader notification from an older body request cannot clear a newer
    // terminal or retryable status. Explicit refresh/retry clears status.
    setState(() {});
  }

  int get _parentRefreshRequest =>
      widget.currentRefreshRequest?.call() ?? widget.refreshRequest;

  void _scheduleUnclaimedStaleRefresh(
    PhotosLibraryMonthLoader owner,
    int requestAtInvalidation,
  ) {
    if (_parentRefreshRequest != requestAtInvalidation) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          !identical(owner, _loader) ||
          !_isDestinationVisible ||
          widget.refreshRequest != requestAtInvalidation ||
          _parentRefreshRequest != requestAtInvalidation ||
          _requestRefreshGeneration == _loader.refreshGeneration()) {
        return;
      }
      unawaited(_loadLatest(resetMissingMonthRetries: true));
    });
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
          final sourceKey = sourceMonth;
          final traversal = _emptyTraversal;
          if (sourceKey == null &&
              traversal != null &&
              traversal.candidateMonth == month) {
            traversal.busy = false;
            traversal.advancing = false;
            unawaited(
              _refreshIndexThenRetryTarget(
                _loader,
                widget.session,
                null,
                month,
                null,
                resetMissingMonthRetries: false,
              ),
            );
          } else if (sourceKey == null) {
            final autoSkipEmpty =
                _autoSkipEmptyMonthGeneration == _loadGeneration;
            unawaited(
              _loadLatest(
                resetMissingMonthRetries: false,
                autoSkipEmptyMonth: autoSkipEmpty,
              ),
            );
          } else {
            unawaited(
              _refreshIndexThenRetryTarget(
                _loader,
                widget.session,
                sourceKey,
                month,
                sourceKey,
                resetMissingMonthRetries: false,
              ),
            );
          }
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
    _pendingIndexContinuation = null;
    _emptyTraversal = null;
    ++_loadGeneration;
    _refreshAfterLoad = false;
    _resetRetriesAfterLoad = false;
    _olderAdvanceToken = null;
    _previewOwnership.invalidate();
    _clearing = true;
    _loader.clear();
    _clearing = false;
    _thumbnailLoader?.clear();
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
      _previewOwnership.invalidate();
      _retryTimer?.cancel();
      _retryTimer = null;
      _clearDeferredRetryIntent();
      _pendingIndexContinuation = null;
      final traversal = _emptyTraversal;
      if (traversal != null) _retireEmptyTraversal(traversal);
      _olderAdvanceToken = null;
      _clearing = true;
      _loader.clear();
      _clearing = false;
      _thumbnailLoader?.clear();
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

  VoidCallback _retryCallbackFor(PhotosLibraryStatus status) =>
      () => unawaited(_retry(status));

  Future<void> _retry(PhotosLibraryStatus renderedStatus) async {
    if (!mounted ||
        !_isCurrentSession() ||
        !identical(_status, renderedStatus) ||
        renderedStatus is! PhotosLibraryRetryable ||
        identical(_retryIntentInFlight, renderedStatus)) {
      return;
    }
    _retryIntentInFlight = renderedStatus;
    try {
      if (_retryIsBlocked) {
        final continuation = _pendingIndexContinuation;
        _scheduleRetryAtDeadline(
          refreshIndex: _retryIndex || _retryMonth == null,
          olderSourceKey: continuation?.olderSourceKey,
          retryMonth: _retryMonth ?? continuation?.retryMonth,
          retrySourceKey: _retryMonthSourceKey ?? continuation?.retrySourceKey,
          explicitRetry: true,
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
        await _loadLatest(
          resetMissingMonthRetries: true,
          autoSkipEmptyMonth: _autoSkipEmptyMonthGeneration == _loadGeneration,
          preservePendingContinuation: true,
        );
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
    } finally {
      if (identical(_retryIntentInFlight, renderedStatus)) {
        _retryIntentInFlight = null;
      }
    }
  }

  Future<void> _retryMonthRequest(
    String month,
    PhotosLibraryMonthLoader loader,
    AccountSession session,
    int generation, {
    String? sourceKey,
  }) async {
    final traversal = _emptyTraversal;
    final resumesTraversalCandidate =
        traversal != null &&
        _ownsEmptyTraversal(traversal) &&
        (sourceKey != null || traversal.candidateMonth == month);
    if (!mounted ||
        !identical(loader, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !_isCurrentSession()) {
      return;
    }
    if (resumesTraversalCandidate) _pendingIndexContinuation = null;
    if (sourceKey != null) _autoSkipEmptyMonthGeneration = null;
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
    if (resumesTraversalCandidate) {
      traversal.advancing = true;
    }
    try {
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
        _selectMonth(month);
        await loader.activateMonth(month);
        if (!mounted ||
            !identical(loader, _loader) ||
            !identical(session, widget.session) ||
            generation != _loadGeneration ||
            !_isCurrentSession()) {
          return;
        }
        if (resumesTraversalCandidate &&
            loader.loadedMonths[month]?.isEmpty == true) {
          if (loader.isServerEmptyMonth(month)) {
            if (traversal.visitedMonths.length >= 3) {
              _retireEmptyTraversal(traversal);
              _publishCurrentLibraryState(loader, session, generation);
            } else {
              traversal.advancing = false;
              await _refreshIndexThenAdvanceOlder(
                loader,
                session,
                generation,
                month,
                traversal,
              );
            }
          } else {
            _retireEmptyTraversal(traversal);
            _publishCurrentLibraryState(loader, session, generation);
          }
        } else if (resumesTraversalCandidate) {
          _retireEmptyTraversal(traversal);
        }
      }
    } finally {
      if (resumesTraversalCandidate && _ownsEmptyTraversal(traversal)) {
        traversal.advancing = false;
      }
    }
  }

  Widget _withOfflineBanner(Widget content) {
    final offline = widget.offline;
    if (offline == null) return content;
    return ValueListenableBuilder<bool>(
      valueListenable: offline,
      child: content,
      builder: (_, isOffline, child) => Column(
        children: [
          if (isOffline)
            StubeOfflineBanner(
              onRetry: () =>
                  unawaited(_loadLatest(resetMissingMonthRetries: true)),
            ),
          Expanded(child: child!),
        ],
      ),
    );
  }

  Widget _scrollableStatus(Widget child) => CustomScrollView(
    physics: const AlwaysScrollableScrollPhysics(),
    slivers: <Widget>[
      SliverFillRemaining(hasScrollBody: false, child: Center(child: child)),
    ],
  );

  Widget _reauthenticationMessage() => _scrollableStatus(
    Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(
          liveRegion: true,
          child: StubeMessageBlock.info(
            message: 'Sign in again to view your library.',
          ),
        ),
        if (widget.onReauthenticate != null)
          FilledButton(
            onPressed: _isDestinationVisible ? widget.onReauthenticate : null,
            child: const Text('Sign in again'),
          ),
      ],
    ),
  );

  Widget _emptyMonthMessage({
    required bool olderAvailable,
    required bool serverWasEmpty,
    required VoidCallback? loadOlder,
    required VoidCallback? loadNewer,
  }) => _scrollableStatus(
    Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (loadNewer != null)
          TextButton(onPressed: loadNewer, child: const Text('Newer')),
        StubeEmptyState(
          title: serverWasEmpty
              ? 'No photos in this month'
              : 'No accessible photos in this month',
          icon: 'photos',
          description: !serverWasEmpty
              ? 'Photos in this month are not currently accessible.'
              : olderAvailable
              ? 'There are no photos in this month. Browse older months for more.'
              : 'There are no photos in this month.',
        ),
        if (olderAvailable)
          TextButton(onPressed: loadOlder, child: const Text('Older')),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final active = _loader.activeMonthKey;
    final activeIndex = active == null ? -1 : _loader.monthKeys.indexOf(active);
    final olderAvailable =
        activeIndex >= 0 && activeIndex + 1 < _loader.monthKeys.length;
    final loader = _loader;
    final session = widget.session;
    final generation = _loadGeneration;
    final accepted = active == null
        ? null
        : loader.captureAcceptedMonth(active);
    final items = active == null || accepted == null
        ? null
        : loader.loadedMonths[active];
    final loadOlder = active == null
        ? null
        : () => unawaited(_loadOlderMonth(loader, session, generation, active));
    final loadNewer = active == null || activeIndex <= 0
        ? null
        : () => unawaited(_loadNewerMonth(loader, session, generation, active));
    // The scope wraps the month body only; the status, Retry and the
    // reauthentication notice stay outside it, so they can always take focus.
    _monthBodyShown = false;
    Widget body() {
      _monthBodyShown = true;
      return FocusScope.withExternalFocusNode(
        focusScopeNode: _gridScope,
        child: _renderMonthBody(
          context,
          active!,
          items!,
          loadOlder!,
          loadNewer,
          loader,
          generation,
          accepted,
        ),
      );
    }

    // A place kept across a refresh is for the same person and a good outcome.
    if (_status != null || _reauthenticationRequired || !_isCurrentSession()) {
      _tileReturn.place = null;
    }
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
                    serverWasEmpty: loader.isServerEmptyMonth(active),
                    loadOlder: loadOlder,
                    loadNewer: loadNewer,
                  )
                : body(),
          ),
          SizedBox(
            height: 180,
            child: _scrollableStatus(
              PhotosLibraryStatusView(
                status: _status!,
                onRetry: _retryCallbackFor(_status!),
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
          onRetry: status is PhotosLibraryRetryable
              ? _retryCallbackFor(status)
              : null,
          now: widget.now,
        ),
      );
    } else if (_indexAccepted && _loader.monthKeys.isEmpty) {
      content = _scrollableStatus(
        PhotosLibraryStatusView(
          status: const PhotosLibraryEmpty(),
          onOpenBackup: widget.onOpenBackup,
        ),
      );
    } else {
      if (active != null && items != null && _indexAccepted) {
        content = items.isEmpty
            ? _emptyMonthMessage(
                olderAvailable: olderAvailable,
                serverWasEmpty: loader.isServerEmptyMonth(active),
                loadOlder: loadOlder,
                loadNewer: loadNewer,
              )
            : body();
      } else {
        content = _scrollableStatus(
          const PhotosLibraryStatusView(status: PhotosLibraryLoading()),
        );
      }
    }
    final library = RefreshIndicator(
      // Pulling at the top of an older month opens the newer one instead.
      notificationPredicate: (notification) =>
          defaultScrollNotificationPredicate(notification) &&
          (loadNewer == null ||
              widget.renderMonth != null ||
              notification.metrics.maxScrollExtent <= 0),
      onRefresh: () => _loadLatest(
        resetMissingMonthRetries: true,
        preserveDeferredRetryIntent: true,
      ),
      child: Focus(
        focusNode: _regionFocus,
        includeSemantics: false,
        child: _withOfflineBanner(content),
      ),
    );
    final still = _stillBeside;
    return _WidthReader(
      onWidth: _onWidth,
      child: CallbackShortcuts(
        bindings: {
          // As in the viewer, but for a focus in the grid.
          if (still != null && !still.waiting)
            const SingleActivator(LogicalKeyboardKey.escape): () =>
                unawaited(Navigator.of(context).maybePop()),
        },
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(child: library),
            if (still != null && still.waiting)
              Offstage(
                child: SizedBox(
                  width: _bothFitWidth,
                  child: still.builder(context),
                ),
              )
            else if (still != null) ...[
              const VerticalDivider(width: 1),
              Expanded(flex: 2, child: still.builder(context)),
            ],
          ],
        ),
      ),
    );
  }

  /// The open still, when it is beside the grid.
  _OpenStill? get _stillBeside => _still?.route == null ? _still : null;

  bool get _bothFit => min(_width, _windowWidth) >= _bothFitWidth;

  /// Current as soon as the window changes, while [_width] is as old as the last layout.
  double get _windowWidth {
    final view = View.of(context);
    return view.physicalSize.width / view.devicePixelRatio;
  }

  /// 900 at the usual text size: 300 for the grid, which keeps two columns, and 600 for the
  /// photo. Larger text needs more.
  double get _bothFitWidth =>
      Theme.of(context).extension<StubeTokens>()!.breakpointCompact *
      1.25 *
      max(1, MediaQuery.textScalerOf(context).scale(1));

  void _onWidth(double width) {
    if (_width == width) return;
    _width = width;
    _schedulePlaceStill();
  }

  void _schedulePlaceStill() {
    if (_still == null || _placeScheduled) return;
    _placeScheduled = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        _placeScheduled = false;
        _placeStill();
      })
      ..ensureVisualUpdate();
  }

  /// Moves the open still between its page and the pane when the window's width asks for it. A
  /// hidden or covered Library opens no page, which would cover what is shown.
  ///
  /// The viewer keeps its state, so nothing is read again.
  void _placeStill() {
    final still = _still;
    if (!mounted || still == null || still.closed || still.retired) return;
    final route = still.route;
    final waiting = route == null && !_bothFit && !(_onScreen && _onTop);
    if (still.waiting != waiting) setState(() => still.waiting = waiting);
    if (waiting || _bothFit == (route == null)) return;
    if (route != null) {
      if (!route.canMove) return;
      setState(() => still.route = null);
      route.navigator?.removeRoute(route);
      _revealBeside(still);
    } else {
      setState(() => _pushStill(still, atOnce: true));
    }
  }

  Widget _renderMonthBody(
    BuildContext context,
    String key,
    List<PhotosTimelineBucketItem> items,
    VoidCallback loadOlder,
    VoidCallback? loadNewer,
    PhotosLibraryMonthLoader owner,
    int generation,
    PhotosLibraryAcceptedMonth? accepted,
  ) {
    final renderer = widget.renderMonth;
    if (renderer != null) return renderer(context, key, items, loadOlder);
    final thumbnails = _thumbnailLoader;
    if (thumbnails == null || accepted == null) {
      return _scrollableStatus(
        const PhotosLibraryStatusView(status: PhotosLibraryLoading()),
      );
    }
    Widget grid(
      VoidCallback? onSelect,
      Set<String>? selected,
      ValueChanged<PhotosTimelineBucketItem>? toggle,
    ) => PhotosLibraryMonthThumbnails(
      onSelect: onSelect,
      selectedIds: selected,
      bucketKey: key,
      items: items,
      loader: thumbnails,
      acceptedMonth: accepted,
      ownerGeneration: generation,
      scrollIdentity: _monthScrollIdentity,
      headingFocus: _headingFocus,
      semanticsEpoch: _gridEpoch,
      tileReturn: _tileReturn,
      onLoadOlder:
          selected == null &&
              owner.monthKeys.indexOf(key) + 1 < owner.monthKeys.length
          ? loadOlder
          : null,
      onLoadNewer: selected == null ? loadNewer : null,
      onOpen: widget.createPreviewClient == null
          ? null
          : toggle ??
                (item) => _openStillPreview(
                  owner: owner,
                  accepted: accepted,
                  session: widget.session,
                  generation: generation,
                  item: item,
                ),
      onOpenVideo: widget.createPreviewClient == null || selected != null
          ? null
          : (item) => _openVideo(
              owner: owner,
              accepted: accepted,
              session: widget.session,
              generation: generation,
              item: item,
            ),
      isVisible: _isDestinationVisible,
      now: widget.now,
    );
    final factory = widget.createPreviewClient;
    if (factory == null ||
        items.where((item) => item.kind == 'photo').take(2).length < 2) {
      return grid(null, null, null);
    }
    final session = widget.session;
    return _MonthSelection(
      key: ObjectKey(accepted),
      // A system Back closes a photo beside the grid first.
      visible: _onScreen && _stillBeside == null,
      grid: grid,
      items: items,
      picker: (selection) {
        bool current() =>
            _isCurrentSession() &&
            identical(session, widget.session) &&
            generation == _loadGeneration &&
            identical(owner, _loader) &&
            selection.every(
              (item) => owner.containsAcceptedItem(accepted, item),
            );
        return OwnerAlbumsSection(
          session: session,
          addAssetIds: [for (final item in selection) item.id],
          loadOnOpen: true,
          httpClient: factory(session: session, isCurrent: current).httpClient,
          isSessionActive: (_) => current(),
          onAuthenticationFailure: (_) async {
            if (current()) _clearForSessionLoss();
          },
          retryDeadline: (_) => _albumDeadline,
          onRetryAfter: (_, deadline) => _albumDeadline = deadline,
          now: widget.now,
        );
      },
    );
  }

  DateTime? _albumDeadline;

  String _previewRetryKey(
    AccountSession session,
    PhotosTimelineBucketItem item,
  ) =>
      '${canonicalOrigin(session.record.server)}\u0000'
      '${session.record.accountId}\u0000${item.id}\u0000${item.thumbV}';

  DateTime? _previewRetryDeadline(
    AccountSession session,
    PhotosTimelineBucketItem item,
  ) {
    final key = _previewRetryKey(session, item);
    final deadline = _previewRetryDeadlines[key];
    if (deadline != null && !deadline.isAfter((widget.now ?? DateTime.now)())) {
      _previewRetryDeadlines.remove(key);
      return null;
    }
    return deadline;
  }

  void _openVideo({
    required PhotosLibraryMonthLoader owner,
    required PhotosLibraryAcceptedMonth? accepted,
    required AccountSession session,
    required int generation,
    required PhotosTimelineBucketItem item,
  }) {
    final createClient = widget.createPreviewClient;
    // The Library reloads when the app comes back, which must not end a video. The server checks
    // access again for every range the player reads.
    bool current() =>
        mounted &&
        !_disposedForPreview &&
        _isCurrentSession() &&
        identical(session, widget.session);
    if (createClient == null ||
        !current() ||
        accepted == null ||
        !identical(owner, _loader) ||
        generation != _loadGeneration ||
        !owner.containsAcceptedItem(accepted, item)) {
      return;
    }
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      builder: (_) => PhotosVideoPage(
        assetId: item.id,
        session: session,
        isCurrent: current,
        ownershipChanges: _previewOwnership,
        createClient: createClient,
        onReauthenticationRequired: () {
          unawaited(
            _handleThumbnailReauthentication(_loader, session, _loadGeneration),
          );
          // The Library offers to sign in.
          if (route.isActive) route.navigator?.removeRoute(route);
        },
      ),
    );
    unawaited(
      Navigator.of(context).push<void>(route).then((_) {
        if (mounted &&
            identical(session, widget.session) &&
            !_isCurrentSession()) {
          _clearForSessionLoss();
        }
      }),
    );
  }

  void _openStillPreview({
    required PhotosLibraryMonthLoader owner,
    required PhotosLibraryAcceptedMonth? accepted,
    required AccountSession session,
    required int generation,
    required PhotosTimelineBucketItem item,
  }) {
    final createClient = widget.createPreviewClient;
    if (item.kind != 'photo' ||
        createClient == null ||
        accepted == null ||
        !mounted ||
        !_isCurrentSession() ||
        !identical(owner, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !owner.containsAcceptedItem(accepted, item)) {
      return;
    }
    final beside = _stillBeside;
    if (beside != null && !beside.closed && !beside.retired) {
      if (identical(beside.accepted, accepted)) {
        beside.current.value = item;
        return;
      }
      _endStill(beside);
    }
    final epoch = _gridEpoch;
    final still = _OpenStill(accepted, item);
    final openedAt = _tileReturn.viewportRevision;
    var moves = 0;
    PhotosLibraryStillOrder? readOrder() =>
        identical(_still, still) && !still.closed
        ? _stillOrder(
            current: still.current.value,
            owner: owner,
            accepted: accepted,
            session: session,
            generation: generation,
          )
        : null;
    bool move(PhotosLibraryStillDirection direction) {
      final moved = _moveStill(still.current, readOrder, direction);
      if (moved) moves++;
      return moved;
    }

    // A manual Back returns to the tile last shown. An automatic dismissal has
    // set [retired] first and keeps group 3's safe target.
    void returnToTile() {
      if (still.retired) return;
      final target = still.current.value;
      // Each pass asks again: a dialog or cover pushed since, or a screen
      // moved away, owns focus and the scroll now.
      bool valid() =>
          !_disposedForPreview &&
          mounted &&
          ModalRoute.of(context)?.isCurrent == true &&
          !still.retired &&
          _isCurrentSession() &&
          epoch == _gridEpoch &&
          identical(owner, _loader) &&
          identical(session, widget.session) &&
          generation == _loadGeneration &&
          owner.containsAcceptedItem(accepted, target);
      unawaited(
        _tileReturn
            .show(
              target,
              preserveOffsetAt: moves == 0 ? openedAt : null,
              valid: valid,
            )
            .then((shown) {
              if (!shown && !still.retired) _focusSafeTarget(announce: false);
            }),
      );
    }

    // Asks where it is now: it may have moved since the viewer was last built.
    void close() {
      if (still.closed) return;
      final route = still.route;
      if (route != null) return _dismissStill(route);
      _endStill(still);
      if (still.retired) {
        WidgetsBinding.instance
          ..addPostFrameCallback((_) => _focusSafeTarget())
          ..ensureVisualUpdate();
      } else {
        returnToTile();
      }
    }

    still
      ..current.addListener(() => _revealBeside(still))
      ..onPopped = returnToTile
      ..builder = (context) => ListenableBuilder(
        listenable: Listenable.merge([still.current, still.orderChanges]),
        builder: (context, _) => _stillPreview(
          still: still,
          owner: owner,
          session: session,
          generation: generation,
          createClient: createClient,
          order: readOrder(),
          monthLabel: _monthLabel(context, accepted),
          onMove: move,
          onClose: close,
          onRetire: () {
            if (still.retired || !_retireGridScope(epoch)) return;
            still.retired = true;
            final route = still.route;
            if (route != null) _awaitSafeTarget(route, route.gone.future);
          },
        ),
      );
    widget.stillPreviewDriver?.attach(move, readOrder);
    if (_bothFit) {
      setState(() => _still = still);
      _revealBeside(still);
    } else {
      _still = still;
      _pushStill(still);
    }
  }

  /// Shows [still] as a page of its own.
  void _pushStill(_OpenStill still, {bool atOnce = false}) {
    late final _StillPreviewRoute route;
    route = still.route = _StillPreviewRoute(
      entersAtOnce: atOnce,
      builder: still.builder,
      // The window may have changed under a playing clip.
      onUncovered: () {
        if (mounted) didChangeMetrics();
      },
      onDispose: () {
        // Beside the grid now, or on a later page: it is still open.
        if (!identical(still.route, route)) return;
        if (identical(_still, still)) _still = null;
        still.dispose();
      },
    );
    unawaited(Navigator.of(context).push<void>(route));
    unawaited(
      route.popped.then<void>((_) {
        if (!identical(still.route, route)) return;
        still.closed = true;
        still.onPopped();
      }),
    );
  }

  /// Keeps the tile of the photo beside the grid in view, whatever moved either of them.
  void _revealBeside(_OpenStill still) {
    final item = still.current.value;
    bool valid() =>
        mounted &&
        identical(_stillBeside, still) &&
        !still.closed &&
        identical(still.current.value, item);
    if (valid()) unawaited(_tileReturn.reveal(item, valid: valid));
  }

  void _dismissStill(_StillPreviewRoute route) {
    final navigator = route.navigator;
    if (navigator == null || !route.isActive) return;
    if (!route.isCurrent) return navigator.removeRoute(route);
    if (navigator.canPop()) navigator.pop();
  }

  /// Takes [still] out of the pane.
  void _endStill(_OpenStill still) {
    still.closed = true;
    if (mounted && identical(_still, still)) setState(() => _still = null);
    // The viewer listens until the next frame unmounts it.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => still.dispose())
      ..ensureVisualUpdate();
  }

  /// The stills of the accepted month in grid order around [current].
  /// Null when the month, session or screen has moved on.
  PhotosLibraryStillOrder? _stillOrder({
    required PhotosTimelineBucketItem current,
    required PhotosLibraryMonthLoader owner,
    required PhotosLibraryAcceptedMonth accepted,
    required AccountSession session,
    required int generation,
  }) {
    final items = owner.acceptedMonths[accepted];
    if (items == null ||
        !mounted ||
        !_isCurrentSession() ||
        !identical(owner, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration) {
      return null;
    }
    return PhotosLibraryStillOrder(photosLibraryRenderedStills(items), current);
  }

  /// Moves a route's current item to the requested still in grid order.
  /// Returns false at an edge or when the month, session or screen has moved on.
  bool _moveStill(
    ValueNotifier<PhotosTimelineBucketItem> current,
    PhotosLibraryStillOrder? Function() readOrder,
    PhotosLibraryStillDirection direction,
  ) {
    final order = readOrder();
    if (order == null) return false;
    final to = switch (direction) {
      PhotosLibraryStillDirection.next => order.next,
      PhotosLibraryStillDirection.previous => order.previous,
      PhotosLibraryStillDirection.first =>
        order.hasPrevious ? order.stills.first : null,
      PhotosLibraryStillDirection.last =>
        order.hasNext ? order.stills.last : null,
    };
    if (to == null) return false;
    current.value = to;
    return true;
  }

  /// The month heading the grid shows for [accepted].
  String _monthLabel(
    BuildContext context,
    PhotosLibraryAcceptedMonth accepted,
  ) => MaterialLocalizations.of(context).formatMonthYear(
    DateTime(
      int.parse(accepted.key.substring(0, 4)),
      int.parse(accepted.key.substring(5, 7)),
    ),
  );

  /// A viewer for [item], with every callback bound to that item alone.
  Widget _stillPreview({
    required _OpenStill still,
    required PhotosLibraryMonthLoader owner,
    required AccountSession session,
    required int generation,
    required PhotosLibraryPreviewClientFactory createClient,
    required PhotosLibraryStillOrder? order,
    required String monthLabel,
    required bool Function(PhotosLibraryStillDirection direction) onMove,
    required VoidCallback onClose,
    required VoidCallback onRetire,
  }) {
    final item = still.current.value;
    final accepted = still.accepted;
    final hold = still.hold;
    return PhotosLibraryStillPreview(
      key: still.viewer,
      onClose: onClose,
      beside: still.route == null,
      // A page of its own covers the Library, which then counts as hidden.
      visible: still.route != null || _onScreen,
      session: session,
      item: item,
      onAutomaticRetire: onRetire,
      order: order,
      monthLabel: monthLabel,
      onMove: onMove,
      isSessionActive: widget.isSessionActive,
      ownershipChanges: _previewOwnership,
      isCurrent: () =>
          mounted &&
          !_disposedForPreview &&
          identical(owner, _loader) &&
          identical(session, widget.session) &&
          generation == _loadGeneration &&
          owner.containsAcceptedItem(accepted, item),
      createClient: createClient,
      openSourceFile: widget.openSourceFile,
      sendCopy: widget.sendCopy,
      now: widget.now ?? DateTime.now,
      retryDeadline: () {
        final own = _previewRetryDeadline(session, item);
        final viewer = hold.value;
        final now = (widget.now ?? DateTime.now)();
        if (viewer == null || !viewer.isAfter(now)) return own;
        return own != null && own.isAfter(viewer) ? own : viewer;
      },
      onViewerHold: (deadline) {
        final held = hold.value;
        if (held == null || deadline.isAfter(held)) hold.value = deadline;
      },
      onRetryAfter: (deadline) {
        final key = _previewRetryKey(session, item);
        final previous = _previewRetryDeadlines[key];
        if (previous == null || deadline.isAfter(previous)) {
          _previewRetryDeadlines[key] = deadline;
        }
      },
      onAssetDenied: () {
        if (!mounted ||
            !identical(owner, _loader) ||
            !identical(session, widget.session) ||
            generation != _loadGeneration ||
            !owner.containsAcceptedItem(accepted, item)) {
          return;
        }
        if (owner.removeAcceptedItem(accepted, item)) {
          _thumbnailLoader?.evict(item.id);
        }
      },
      onReauthenticationRequired: () {
        unawaited(_handleThumbnailReauthentication(owner, session, generation));
      },
    );
  }

  Future<void> _handleThumbnailReauthentication(
    PhotosLibraryMonthLoader owner,
    AccountSession session,
    int generation,
  ) async {
    if (!mounted ||
        _reauthenticationRequired ||
        !identical(owner, _loader) ||
        !identical(session, widget.session) ||
        generation != _loadGeneration ||
        !_isCurrentSession()) {
      return;
    }
    _clearBeforeStatus(() {
      _indexAccepted = false;
      _reauthenticationRequired = true;
      _status = null;
      _retryIndex = false;
      _retryMonth = null;
      _retryMonthSourceKey = null;
    });
  }
}

/// The accepted month's identity bounds both selection and the open picker.
class _MonthSelection extends StatefulWidget {
  const _MonthSelection({
    required super.key,
    required this.grid,
    required this.visible,
    required this.items,
    required this.picker,
  });

  final bool visible;
  final Widget Function(
    VoidCallback?,
    Set<String>?,
    ValueChanged<PhotosTimelineBucketItem>?,
  )
  grid;
  final List<PhotosTimelineBucketItem> items;
  final Widget Function(Iterable<PhotosTimelineBucketItem>) picker;

  @override
  State<_MonthSelection> createState() => _MonthSelectionState();
}

class _MonthSelectionState extends State<_MonthSelection> {
  final _selected = <String, PhotosTimelineBucketItem>{};
  bool _selecting = false;
  bool _choosing = false;

  @override
  void didUpdateWidget(_MonthSelection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_selected.isEmpty || identical(widget.items, oldWidget.items)) return;
    final retained = widget.items.toSet();
    final count = _selected.length;
    _selected.removeWhere((_, item) => !retained.contains(item));
    if (_selected.length != count) _choosing = false;
  }

  void _toggle(PhotosTimelineBucketItem item) {
    setState(() {
      if (_selected.remove(item.id) == null && _selected.length < 500) {
        _selected[item.id] = item;
      }
    });
  }

  void _close() => setState(() {
    if (_choosing) {
      _choosing = false;
    } else {
      _selecting = false;
      _selected.clear();
    }
  });

  @override
  Widget build(BuildContext context) {
    final count = _selected.length;
    return PopScope(
      canPop: !widget.visible || !_selecting,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && widget.visible && _selecting) _close();
      },
      child: Column(
        children: [
          if (_selecting)
            Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                TextButton(
                  onPressed: _close,
                  child: Text(_choosing ? 'Back' : 'Cancel'),
                ),
                Semantics(
                  liveRegion: true,
                  child: Text(
                    count == 500 ? '500 selected (limit)' : '$count selected',
                  ),
                ),
                if (!_choosing)
                  TextButton(
                    onPressed: count == 0
                        ? null
                        : () => setState(() => _choosing = true),
                    child: const Text('Add to album'),
                  ),
              ],
            ),
          Expanded(
            child: _choosing
                ? SingleChildScrollView(
                    child: widget.picker(_selected.values.toList()),
                  )
                : widget.grid(
                    _selecting ? null : () => setState(() => _selecting = true),
                    _selecting ? _selected.keys.toSet() : null,
                    _selecting ? _toggle : null,
                  ),
          ),
        ],
      ),
    );
  }
}
