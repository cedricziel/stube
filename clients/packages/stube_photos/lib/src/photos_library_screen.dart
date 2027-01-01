import 'dart:async';
import 'dart:math' show max, min;

import 'package:flutter/foundation.dart' show ValueListenable, listEquals;
import 'package:flutter/rendering.dart' show RenderProxyBox;
import 'package:flutter/scheduler.dart' show SchedulerPhase;
import 'package:flutter/semantics.dart'
    show FocusSemanticEvent, SemanticsService;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'owner_album_contents_view.dart' show AlbumInnerBack;
import 'owner_albums_section.dart';
import 'photos_archive_save.dart';
import 'photos_kept_notice.dart';
import 'photos_library_failure.dart';
import 'photos_library_filter.dart';
import 'photos_library_go_to_month.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_read_signal.dart';
import 'photos_library_status.dart';
import 'photos_library_still_preview.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_library_tile_return.dart';
import 'photos_library_timeline_grid.dart';
import 'photos_library_timeline_thumbnails.dart';
import 'photos_library_visibility.dart';
import 'photos_open_page.dart';
import 'photos_selection_action.dart';
import 'photos_send_copy.dart';
import 'photos_share_several_panel.dart';
import 'photos_sheet_over.dart';
import 'photos_video_page.dart';
import 'texts/album_words.dart';
import 'texts/library_words.dart';
import 'texts/viewer_words.dart';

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

  /// The month of the photo shown.
  PhotosLibraryAcceptedMonth accepted;

  /// The body that replaced one, where it still holds the photo that was shown.
  final successors = Expando<PhotosLibraryAcceptedMonth>();

  /// [body], or what has replaced it since.
  PhotosLibraryAcceptedMonth followed(PhotosLibraryAcceptedMonth body) {
    var latest = body;
    for (var next = successors[body]; next != null; next = successors[next]) {
      latest = next;
    }
    return latest;
  }

  final ValueNotifier<PhotosTimelineBucketItem> current;

  /// The neighboring month being read to move into.
  ({String key, PhotosLibraryStillDirection direction})? reading;

  /// What the viewer says about [reading], or why it failed.
  String Function(BuildContext context)? notice;

  /// Months read for a move that held no still.
  final barren = <String>{};

  /// Keeps the viewer's state while it moves between the page and the pane.
  final viewer = GlobalKey();
  final hold = ValueNotifier<DateTime?>(null);

  /// Says that the order or [notice] changed. It carries no data: the viewer re-reads them.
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
    required this.createThumbnailLoader,
    this.createPreviewClient,
    this.openSourceFile,
    this.sendCopy,
    this.stillPreviewDriver,
    this.now,
    this.refreshRequest = 0,
    this.currentRefreshRequest,
    this.newPhotosRequest = 0,
    this.onRefreshStarted,
    this.onDestinationVisibilityChanged,
    this.onReauthenticate,
    this.keepsContent = false,
    this.readSucceeded,
    this.offline,
    this.onOpenBackup,
    this.onPick,
    this.onNotThisPerson,
    this.filter,
    this.pages,
    super.key,
  });

  /// Hears which album or photo is open; none when null.
  final PhotosOpenPages? pages;

  /// The account that owns all of the loader's requests and visible items.
  final AccountSession session;

  /// Creates the memory-only month loader for [session].
  final PhotosLibraryLoaderFactory createLoader;

  /// Confirms that [session] is still the active app account.
  final bool Function(AccountSession session) isSessionActive;

  /// Creates the memory-only authenticated thumbnail loader for [session].
  final PhotosLibraryThumbnailLoaderFactory createThumbnailLoader;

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

  /// Incremented by the parent when the server may have new photos while Library is open.
  /// Unlike [refreshRequest] it changes nothing on screen until the answer is there, and it
  /// waits while a selection or a preview is open and while the list is touched or moving.
  final int newPhotosRequest;

  /// Invalidates requests synchronously before a refresh starts.
  final VoidCallback? onRefreshStarted;

  /// Invalidates requests when Library becomes hidden or visible.
  final ValueChanged<bool>? onDestinationVisibilityChanged;

  /// Opens sign-in again without ending this account's session.
  final VoidCallback? onReauthenticate;

  /// Whether the photos stay on screen when a read is refused or fails, under a notice. Access
  /// that was taken and an ended sign-in remove them either way.
  final bool keepsContent;

  /// Told whether the bucket list read succeeded in this session, so the app can offer Search
  /// only after it did. It is only written, and it changes nothing here.
  final ValueNotifier<bool>? readSucceeded;

  /// Whether the months shown are the saved copy; the screen then says so and offers Retry.
  final ValueListenable<bool>? offline;

  /// Leads an empty Library to the phone's backup; null where none can start.
  final VoidCallback? onOpenBackup;

  /// Makes the Library a chooser: photos are selected from the start and handed to this.
  final void Function(List<String> assets, {required bool video})? onPick;

  /// Offers "Not this person" for chosen photos on the page of a person, and gets their ids. The
  /// choice ends when it answers true.
  final Future<bool> Function(List<String> assets)? onNotThisPerson;

  /// Shows the filter chips and holds the choice, which outlives this screen. The host's
  /// loader reads it when it is made.
  final ValueNotifier<PhotosLibraryFilter>? filter;

  @override
  State<PhotosLibraryScreen> createState() => _PhotosLibraryScreenState();
}

/// What selection holds: photos, each with the accepted month it was taken from.
class _Selection {
  _Selection() : before = null, single = false;

  /// One photo that its menu acts on, beside the selection [before].
  _Selection.single(this.before) : single = true;

  /// What is selected again once this one ends.
  final _Selection? before;

  /// Whether it ends together with its action.
  final bool single;

  /// As many as one request to add photos to an album takes.
  static const limit = 500;

  bool get hasVideo => photos.values.any((p) => p.item.kind == 'video');

  final photos =
      <
        String,
        ({PhotosTimelineBucketItem item, PhotosLibraryAcceptedMonth month})
      >{};

  /// Whether the album picker is open. A refresh closes it.
  var choosing = false;
  List<String>? saving;

  /// What the share panel was opened with.
  List<PhotosSendItem>? sharing;

  void closeAction() {
    choosing = false;
    saving = null;
    sharing = null;
  }

  /// Whether one photo more than [limit] was just tapped.
  var overLimit = false;
}

/// One month as the list last showed it, with everything its row depends on.
typedef _MonthInput = ({
  String key,
  int count,
  PhotosLibraryAcceptedMonth? accepted,
  List<PhotosTimelineBucketItem>? items,
  String? note,
  bool retry,
  bool waiting,
});

class _PhotosLibraryScreenState extends State<PhotosLibraryScreen>
    with WidgetsBindingObserver {
  late PhotosLibraryMonthLoader _loader;
  late PhotosLibraryThumbnailLoader _thumbnailLoader;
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

  /// The safe targets of an automatic dismissal: a month heading, and the
  /// Library region around the status. Neither is a tab stop.
  final _headingFocus = FocusNode(
    debugLabel: 'photos-library-month-heading',
    skipTraversal: true,
  );
  final _chipsKey = GlobalKey();
  final _regionFocus = FocusNode(
    debugLabel: 'photos-library-region',
    skipTraversal: true,
  );
  var _monthsShown = false;

  /// The month of the last photo opened, whose heading is the safe target.
  String? _safeMonth;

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

  static const _refused = StubeProblem(
    type: 'urn:stube:problem:unauthenticated',
    title: '',
    status: 401,
  );

  /// Why the photos on screen could not be read again; a 401 asks to sign in.
  StubeProblem? _kept;

  /// The read in place under way, and whether to read once more after it.
  Future<void>? _inPlace;
  var _readAgain = false;
  PhotosLibraryStatus? _status;
  PhotosLibraryStatus? _retryIntentInFlight;

  /// Months that answered not-found and already made the index be read again.
  final _missingMonths = <String>{};
  Object? _handledIndexError;
  final _handledMonthErrors = <String, Object>{};
  int _loadGeneration = 0;
  int _failureGeneration = 0;
  int? _requestRefreshGeneration;
  int? _latestOwnerGeneration;
  bool _loadingLatest = false;
  bool _refreshAfterLoad = false;
  bool _resetRetriesAfterLoad = false;
  final _refreshWaiters = <Completer<void>>[];
  bool _wasInactive = false;
  var _destinationVisible = true;
  ValueNotifier<bool>? _destinationVisibility;
  Listenable? _reselected;

  /// No request goes out before this, as the server asked.
  DateTime? _retryNotBefore;
  Timer? _retryTimer;

  /// Whether the index is to be read again once the wait is over.
  var _refreshDue = false;
  VoidCallback? _loaderListener;
  VoidCallback? _thumbnailListener;

  /// The months of the last accepted index, so that the list keeps its shape,
  /// and the person their place, while the index is read again. Names and
  /// counts only.
  List<(String, int)> _shape = const [];

  /// The newest and oldest month on screen, as the list last said.
  (String, String)? _inView;

  List<PhotosLibraryTimelineMonth> _months = const [];
  List<_MonthInput> _monthInputs = const [];
  Map<PhotosTimelineBucketItem, PhotosLibraryAcceptedMonth> _monthOf =
      Map.identity();

  /// The month, and rendition, each asset's thumbnail is requested under: the
  /// first that lists it. The loader holds one request per asset, so two
  /// renditions on screen would replace each other without end.
  Map<String, ({String thumbV, PhotosLibraryAcceptedMonth month})>
  _thumbnailScopes = const {};

  _Selection? _selection;

  /// The host's side of the Library, which offers **Go to month**.
  PhotosLibraryMonthName? _host;

  /// The sheet that asks for a month, which lists the months of this account.
  ModalRoute<Object?>? _monthSheet;

  late final _listKeys = <ShortcutActivator, VoidCallback>{
    for (final (key, views) in [
      (LogicalKeyboardKey.pageUp, -1.0),
      (LogicalKeyboardKey.pageDown, 1.0),
      (LogicalKeyboardKey.home, -double.infinity),
      (LogicalKeyboardKey.end, double.infinity),
    ])
      SingleActivator(key): () => _tileReturn.scrollByViews?.call(views),
  };

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.offline?.addListener(_offlineChanged);
    widget.filter?.addListener(_filterChanged);
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_loadLatest(resetMissingMonthRetries: true));
    });
  }

  PhotosLibraryFilter get _filter =>
      widget.filter?.value ?? PhotosLibraryFilter.all;

  void _filterChanged() {
    // The months of one filter are not the shape of another's.
    _shape = const [];
    _replaceLoader();
  }

  void _offlineChanged() {
    _publishRead();
    if (mounted) setState(() {});
  }

  @override
  void didUpdateWidget(PhotosLibraryScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.offline, widget.offline)) {
      oldWidget.offline?.removeListener(_offlineChanged);
      widget.offline?.addListener(_offlineChanged);
    }
    if (!identical(oldWidget.filter, widget.filter)) {
      oldWidget.filter?.removeListener(_filterChanged);
      widget.filter?.addListener(_filterChanged);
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
    if (oldWidget.newPhotosRequest != widget.newPhotosRequest) {
      _newPhotosDue = true;
    }
    if (oldWidget.refreshRequest != widget.refreshRequest) {
      _newPhotosDue = false;
      unawaited(_loadLatest(resetMissingMonthRetries: true));
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _host = PhotosLibraryMonthTitle.maybeOf(context);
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
    final covered = ModalRoute.isCurrentOf(context) == false;
    if (covered || !_onScreen) _selection?.saving = null;
    // The sheet that shares covers this page itself.
    if (!_onScreen) _selection?.sharing = null;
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

  var _newPhotosDue = false;
  var _looking = false;
  Timer? _restTimer;
  Completer<void>? _restWait;

  /// Whether a look may start, or its result may be shown, without ending or
  /// moving anything the person is doing.
  bool get _freeForNewPhotos =>
      _selection == null &&
      (_still?.closed ?? true) &&
      _onTop &&
      _isDestinationVisible;

  void _lookForNewPhotosWhenFree() {
    if (!_newPhotosDue || _looking || !_freeForNewPhotos) return;
    _newPhotosDue = false;
    _looking = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      unawaited(_lookQuietly());
    });
  }

  /// Reads new photos beside what is shown and swaps them in once the list
  /// rests. Nothing is shown of a look that fails, unless the failure says the
  /// person may no longer see the Library.
  Future<void> _lookQuietly() async {
    try {
      if (!mounted ||
          !_indexAccepted ||
          _status != null ||
          _loadingLatest ||
          _retryIsBlocked ||
          !_isCurrentSession()) {
        return;
      }
      final loader = _loader;
      final look = await loader.stageLook();
      if (look == null) return;
      while (mounted &&
          identical(loader, _loader) &&
          !(_freeForNewPhotos && (_tileReturn.isResting?.call() ?? true))) {
        await _waitToRest();
      }
      if (!mounted || !identical(loader, _loader) || !_isCurrentSession()) {
        return;
      }
      if (!loader.applyLook(look, carry: _thumbnailLoader.carry)) {
        _newPhotosDue = true;
      }
    } on Object catch (error) {
      if (!mounted) return;
      switch (photosLibraryFailure(
        error,
        request: PhotosLibraryRequest.bucketIndex,
      )) {
        case PhotosLibraryReauthenticate():
        case PhotosLibraryShowStatus(clearsLibrary: true):
          _handleFailure(error, PhotosLibraryRequest.bucketIndex);
        case PhotosLibraryIgnore() ||
            PhotosLibraryRefreshIndex() ||
            PhotosLibraryShowStatus():
          break;
      }
    } finally {
      _looking = false;
      if (mounted && _newPhotosDue) setState(() {});
    }
  }

  Future<void> _waitToRest() {
    final wait = _restWait = Completer<void>();
    _restTimer = Timer(const Duration(milliseconds: 200), wait.complete);
    return wait.future;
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
    widget.offline?.removeListener(_offlineChanged);
    widget.filter?.removeListener(_filterChanged);
    _retryTimer?.cancel();
    final listener = _loaderListener;
    if (listener != null) _loader.removeListener(listener);
    final thumbnailListener = _thumbnailListener;
    if (thumbnailListener != null) {
      _thumbnailLoader.removeListener(thumbnailListener);
    }
    _loader.dispose();
    _thumbnailLoader.dispose();
    _closeMonthSheet();
    final host = _host;
    final offered = _openMonthChooser;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (host?.goToMonth.value == offered) {
        host!.goToMonth.value = null;
      }
    });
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
    _settleRefreshWaiters();
    _restTimer?.cancel();
    if (_restWait case final wait? when !wait.isCompleted) wait.complete();
    super.dispose();
  }

  void _createLoader() {
    _loader = widget.createLoader(widget.session);
    final owner = _loader;
    final session = widget.session;
    // The request's typed 401 is delivered through the thumbnail loader so it
    // can be checked against the exact accepted month and screen generation.
    final thumbnails = _thumbnailLoader = widget.createThumbnailLoader(
      session,
      (_) async {},
    );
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
    _thumbnailListener = () => _onThumbnailChanged(thumbnails, owner, session);
    thumbnails.addListener(_thumbnailListener!);
    _loaderListener = () => _onLoaderChanged(owner);
    owner.addListener(_loaderListener!);
  }

  void _replaceLoader() {
    ++_loadGeneration;
    _previewOwnership.invalidate();
    _cancelWait();
    final listener = _loaderListener;
    if (listener != null) _loader.removeListener(listener);
    final thumbnailListener = _thumbnailListener;
    if (thumbnailListener != null) {
      _thumbnailLoader.removeListener(thumbnailListener);
    }
    _loader.dispose();
    _thumbnailLoader.dispose();
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _status = null;
      _missingMonths.clear();
      _handledIndexError = null;
      _handledMonthErrors.clear();
      _loadingLatest = false;
      _refreshAfterLoad = false;
      _resetRetriesAfterLoad = false;
      _requestRefreshGeneration = null;
      _latestOwnerGeneration = null;
      _inView = null;
      _safeMonth = null;
      _selection = null;
      _forgetMonths();
    });
    _settleRefreshWaiters();
    _createLoader();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_loadLatest(resetMissingMonthRetries: true));
    });
  }

  /// Drops every month the list showed, with what was read from it.
  void _forgetMonths() {
    _closeMonthSheet();
    _shape = const [];
    _months = const [];
    _monthInputs = const [];
    _monthOf = Map.identity();
    _thumbnailScopes = const {};
  }

  /// Offers **Go to month** to the host after this frame: its bar is built
  /// before the Library.
  void _offerGoToMonth(bool offered) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _host?.goToMonth.value = offered ? _openMonthChooser : null;
      }
    });
  }

  void _openMonthChooser() => unawaited(_goToMonth());

  Future<void> _goToMonth() async {
    if (_monthSheet?.isActive ?? false) return;
    final owner = _loader;
    bool current() =>
        mounted && identical(owner, _loader) && _isCurrentSession();
    final key = await choosePhotosLibraryMonth(context, [
      for (final (key, count) in _shape)
        if (count > 0) key,
    ], onSheet: (route) => _monthSheet = route);
    final sheet = _monthSheet;
    if (key == null || !current() || !_shape.any((m) => m.$1 == key)) return;
    // Its heading takes [_headingFocus].
    setState(() => _safeMonth = key);
    _tileReturn.showMonth?.call(key);
    // Until the sheet is gone, it hides the list from a screen reader.
    await sheet?.completed;
    // It goes at the end of a frame, and the list is back after the next one.
    await WidgetsBinding.instance.endOfFrame;
    if (!current()) return;
    _headingFocus.requestFocus();
    // Moves the screen reader there, which reads the name. An announcement
    // as well would say it twice.
    _headingFocus.context?.findRenderObject()?.sendSemanticsEvent(
      const FocusSemanticEvent(),
    );
  }

  void _closeMonthSheet() {
    final sheet = _monthSheet;
    _monthSheet = null;
    if (sheet == null) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (sheet.isActive) sheet.navigator?.removeRoute(sheet);
      })
      ..ensureVisualUpdate();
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
    void next() {
      WidgetsBinding.instance
        ..addPostFrameCallback(
          (_) => _focusSafeTarget(frame: frame + 1, announce: announce),
        )
        ..ensureVisualUpdate();
    }

    final heading = _headingFocus;
    final headingContext = heading.context;
    // A detached node keeps its last context, and asking it for focus would
    // queue the request until it is next attached, so it is judged attached.
    final attached =
        headingContext != null &&
        headingContext.mounted &&
        heading.parent != null;
    if (_monthsShown && !_reauthenticationRequired) {
      // Still under the retired scope: wait for the replacement. A heading far
      // from what is on screen is not built until the list is there.
      if (frame < 4 &&
          (!attached || !identical(heading.enclosingScope, _gridScope))) {
        final month = _headingMonth;
        if (!attached && month != null) _tileReturn.showMonth?.call(month);
        return next();
      }
      if (attached &&
          identical(heading.enclosingScope, _gridScope) &&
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

  String? get _headingMonth {
    bool listed(String? key) => _shape.any((month) => month.$1 == key);
    if (listed(_safeMonth)) return _safeMonth;
    if (listed(_inView?.$1)) return _inView!.$1;
    return _shape.firstOrNull?.$1;
  }

  /// The one neutral announcement, naming no asset. After a 401 the
  /// reauthentication live region is the only announcement.
  void _announceClosed() {
    if (_reauthenticationRequired) return;
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        _says.previewClosed,
        Directionality.of(context),
      ),
    );
  }

  LibraryWords get _says => LibraryWords.of(context);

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

  DateTime get _now => widget.now?.call() ?? DateTime.now();

  bool get _retryIsBlocked {
    final deadline = _retryNotBefore;
    return deadline != null && _now.isBefore(deadline);
  }

  /// Holds every request until the server's [wait] is over.
  void _holdRequests(Duration? wait) {
    if (wait == null) return;
    final until = _now.add(wait);
    if (_retryNotBefore?.isAfter(until) == true) return;
    _retryNotBefore = until;
    _loader.pauseMonthReads();
    _armRetryTimer();
  }

  void _cancelWait() {
    _retryTimer?.cancel();
    _retryTimer = null;
    _retryNotBefore = null;
    _refreshDue = false;
  }

  void _armRetryTimer() {
    _retryTimer?.cancel();
    final deadline = _retryNotBefore!;
    final loader = _loader;
    final session = widget.session;
    final generation = _loadGeneration;
    final refreshGeneration = loader.refreshGeneration();
    final remaining = deadline.difference(_now);
    _retryTimer = Timer(remaining.isNegative ? Duration.zero : remaining, () {
      if (!mounted ||
          !identical(loader, _loader) ||
          !identical(session, widget.session) ||
          generation != _loadGeneration) {
        return;
      }
      if (_retryIsBlocked) return _armRetryTimer();
      _retryTimer = null;
      if (refreshGeneration != loader.refreshGeneration()) {
        _refreshDue = false;
        return;
      }
      if (!_isCurrentSession()) {
        _clearForSessionLoss();
      } else if (_refreshDue) {
        unawaited(_loadLatest(resetMissingMonthRetries: true));
      } else {
        // Failed months stay as they are: their Retry is offered now.
        loader.resumeMonthReads();
        setState(() {});
      }
    });
  }

  Future<void> _loadLatest({required bool resetMissingMonthRetries}) async {
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    // Inside a wait nothing is invalidated: what is shown stays authorized,
    // and the index is read when the wait is over.
    if (_retryIsBlocked) {
      _refreshDue = true;
      _armRetryTimer();
      return;
    }
    if (_holdsContent) return _refreshInPlace();
    widget.onRefreshStarted?.call();
    // Publish the accepted generation before loadLatest synchronously notifies
    // listeners. Otherwise _onLoaderChanged can interpret this intentional
    // refresh as stale and launch a duplicate replacement request.
    _requestRefreshGeneration = _loader.refreshGeneration();
    final generation = ++_loadGeneration;
    if (_loadingLatest) {
      _refreshAfterLoad = true;
      _resetRetriesAfterLoad |= resetMissingMonthRetries;
      final waiter = Completer<void>();
      _refreshWaiters.add(waiter);
      _invalidateForRefresh();
      return waiter.future;
    }
    return _runLatest(generation, resetMissingMonthRetries);
  }

  /// Whether there are photos on screen that a read must not take away.
  bool get _holdsContent =>
      widget.keepsContent &&
      _indexAccepted &&
      _status == null &&
      !_reauthenticationRequired &&
      !_loadingLatest &&
      _loader.indexError == null &&
      _loader.monthKeys.isNotEmpty &&
      !photosSignInEnded(widget.session);

  /// Reads the Library again beside the photos on screen, which change only when it succeeds.
  Future<void> _refreshInPlace() {
    _readAgain = true;
    return _inPlace ??= _readInPlace().whenComplete(() => _inPlace = null);
  }

  Future<void> _readInPlace() async {
    final loader = _loader;
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(loader, _loader) &&
        identical(session, widget.session) &&
        _isCurrentSession();
    var applied = false;
    while (_readAgain && current()) {
      _readAgain = false;
      widget.onRefreshStarted?.call();
      _requestRefreshGeneration = loader.refreshGeneration();
      loader.adoptRefresh(carry: _carryShown);
      try {
        final look = await loader.stageLook();
        if (!current()) return;
        // Null means another read of the index took over.
        if (look == null) continue;
        applied = loader.applyLook(look, carry: _carryShown);
        // The view moved on to a month that was not read.
        if (!applied) _readAgain = true;
      } on Object catch (error) {
        if (current()) {
          _handleFailure(error, PhotosLibraryRequest.bucketIndex);
        }
        return;
      }
    }
    if (!applied || !current()) return;
    setState(() => _kept = null);
    _handledMonthErrors.clear();
    for (final month in loader.monthErrors.keys.toList()) {
      unawaited(loader.loadMonth(month));
    }
    _thumbnailLoader.forgetRefusals();
    _showMonthsInView();
  }

  /// Moves what is shown to the month bodies that replace its own: the thumbnails, and the open
  /// photo while its body still holds it. One that is gone stays with the old body and closes.
  void _carryShown(
    Map<PhotosLibraryAcceptedMonth, PhotosLibraryAcceptedMonth> replaced,
  ) {
    _thumbnailLoader.carry(replaced);
    final still = _still;
    if (still == null) return;
    final next = replaced[still.accepted];
    final item = still.current.value;
    if (next != null && next.containsRendition(item.id, item.thumbV)) {
      still.successors[still.accepted] = next;
      still.accepted = next;
    }
  }

  /// Keeps the photos on screen over [error], where that takes no one's decision away.
  bool _keep(Object error, PhotosLibraryRequest request) {
    if (!_holdsContent) return false;
    switch (photosLibraryFailure(error, request: request)) {
      case PhotosLibraryReauthenticate():
        setState(() => _kept = _refused);
      case PhotosLibraryShowStatus(
        status: PhotosLibraryRetryable(:final problem),
        clearsLibrary: false,
      ):
        setState(() => _kept = problem);
        _holdRequests(problem.retryAfter);
      default:
        return false;
    }
    return true;
  }

  Widget? _keptNotice() {
    final problem = _kept;
    if (problem == null || _status != null || _reauthenticationRequired) {
      return null;
    }
    final signIn = problem.status == 401;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Padding(
      padding: AlbumPage.inset(context)
          .add(EdgeInsets.symmetric(vertical: tokens.space2)),
      child: PhotosKeptNotice(
        message: signIn
            ? ViewerWords.of(context).signInToGoOn
            : problem is LibraryProblem
            ? _says.problem(problem.fault).title
            : _says.problem(LibraryFault.other).title,
        isError: !signIn,
        signIn: signIn && widget.onReauthenticate != null
            ? (label: _says.signInAgain, onPressed: widget.onReauthenticate)
            : null,
        tryAgain: (
          label: AlbumWords.of(context).tryAgain,
          onPressed: _retryIsBlocked
              ? null
              : () => unawaited(_loadLatest(resetMissingMonthRetries: true)),
        ),
      ),
    );
  }

  void _invalidateForRefresh() {
    _previewOwnership.invalidate();
    _clearing = true;
    _loader.clear();
    _clearing = false;
    _thumbnailLoader.clear();
    if (!mounted) return;
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _status = null;
      _closeSelectionAction();
      _cancelWait();
    });
  }

  Future<void> _runLatest(int generation, bool resetMissingMonthRetries) async {
    final loader = _loader;
    _previewOwnership.invalidate();
    final refreshRequest = widget.refreshRequest;
    _cancelWait();
    _loadingLatest = true;
    _latestOwnerGeneration = generation;
    _thumbnailLoader.clear();
    final failureGeneration = _failureGeneration;
    final requestRefreshGeneration = loader.refreshGeneration();
    _requestRefreshGeneration = requestRefreshGeneration;
    if (resetMissingMonthRetries) _missingMonths.clear();
    setState(() {
      _indexAccepted = false;
      _reauthenticationRequired = false;
      _status = null;
      _kept = null;
      _closeSelectionAction();
      _handledIndexError = null;
      _handledMonthErrors.clear();
    });
    try {
      final load = loader.loadLatest();
      // Only now: the loader no longer counts the old index as current.
      _keepMonths();
      await load;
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
        if (_isDestinationVisible) {
          await _runLatest(_loadGeneration, resetRetries);
        }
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
    if (loader.indexError == null && !_indexAccepted) _acceptIndex();
    _onLoaderChanged(loader);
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
    // A newer refresh was asked for: what is kept waits for it.
    if (_holdsContent &&
        _requestRefreshGeneration != null &&
        _requestRefreshGeneration != _loader.refreshGeneration()) {
      return;
    }
    _thumbnailLoader.retainAcceptedMonths(
      owner.acceptedMonths,
      ownerGeneration: _loadGeneration,
    );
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
      _thumbnailLoader.clear();
      setState(() {
        _indexAccepted = false;
        _closeSelectionAction();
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
      }
      return;
    }
    final indexError = _loader.indexError;
    if (indexError != null) {
      if (!identical(indexError, _handledIndexError)) {
        _handledIndexError = indexError;
        _handleFailure(indexError, PhotosLibraryRequest.bucketIndex);
      }
      return;
    }
    if (_loader.isLoadingIndex) return;
    if (!_indexAccepted) _acceptIndex();
    _handleMonthErrors(owner);
    _reconcileSelection();
    // A loader notification from an older body request cannot clear a newer
    // terminal or retryable status. Explicit refresh/retry clears status.
    if (mounted) setState(() {});
  }

  /// Shows the new index, and asks for the months the list has on screen,
  /// which need not be the newest.
  void _acceptIndex() {
    setState(() => _indexAccepted = true);
    _showMonthsInView();
  }

  void _showMonthsInView() {
    final inView = _inView;
    if (inView == null) return;
    final keys = _loader.monthKeys;
    if (!keys.contains(inView.$1) || !keys.contains(inView.$2)) return;
    unawaited(_loader.showMonths(inView.$1, inView.$2));
  }

  void _monthsInView(String newest, String oldest) {
    if (!mounted) return;
    _inView = (newest, oldest);
    if (_indexAccepted && _status == null && _isCurrentSession()) {
      _showMonthsInView();
    }
  }

  /// Sends no month or thumbnail request while the list is dragged past them.
  void _holdReads(bool held) {
    if (!mounted) return;
    _loader.held = held;
    _thumbnailLoader.held = held;
  }

  /// Acts once on each month read that failed. A month that can be tried again
  /// says so in its place; see [_noteFor].
  void _handleMonthErrors(PhotosLibraryMonthLoader owner) {
    final errors = owner.monthErrors;
    _handledMonthErrors.removeWhere((key, e) => !identical(errors[key], e));
    for (final MapEntry(key: month, value: error) in errors.entries) {
      if (identical(_handledMonthErrors[month], error)) continue;
      _handledMonthErrors[month] = error;
      switch (photosLibraryFailure(
        error,
        request: PhotosLibraryRequest.month,
      )) {
        case PhotosLibraryIgnore():
          break;
        // The viewer says so; reading the index again would close it. The
        // list offers that in the month's place.
        case PhotosLibraryRefreshIndex() when month == _still?.reading?.key:
          break;
        case PhotosLibraryRefreshIndex():
          if (_missingMonths.add(month)) {
            unawaited(_loadLatest(resetMissingMonthRetries: false));
            return;
          }
        case PhotosLibraryShowStatus(
          status: PhotosLibraryRetryable(:final problem),
        ):
          _holdRequests(problem.retryAfter);
        case PhotosLibraryShowStatus() || PhotosLibraryReauthenticate():
          _handleFailure(error, PhotosLibraryRequest.month);
          return;
      }
    }
  }

  /// What a month that could not be read says in its place.
  String? _noteFor(Object error) => switch (_faultOf(error)) {
    (MonthFault.gone, _) => _says.monthGone,
    (MonthFault.offline, _) => _says.monthOffline,
    (_, LibraryProblem(:final fault)) => _says.problem(fault).title,
    (_, final problem) => problem?.title,
    null => null,
  };

  /// Why a month could not be read, with the server's answer.
  (MonthFault, StubeProblem?)? _faultOf(Object error) =>
      switch (photosLibraryFailure(
        error,
        request: PhotosLibraryRequest.month,
      )) {
        PhotosLibraryRefreshIndex() => (MonthFault.gone, null),
        PhotosLibraryShowStatus(
          status: PhotosLibraryRetryable(:final problem),
        ) =>
          error is http.ClientException ||
                  error is TimeoutException ||
                  (widget.offline?.value == true &&
                      problem.type == 'urn:stube:problem:unavailable')
              ? (MonthFault.offline, null)
              : (MonthFault.server, problem),
        _ => null,
      };

  void _retryMonth(PhotosLibraryMonthLoader owner, String month) {
    if (!mounted || !identical(owner, _loader)) return;
    if (!_isCurrentSession()) {
      _clearForSessionLoss();
      return;
    }
    if (_retryIsBlocked) {
      setState(() {});
      return;
    }
    if (_refreshDue) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
      return;
    }
    if (!_indexAccepted || !owner.monthKeys.contains(month)) return;
    final error = owner.monthErrors[month];
    if (error == null) return;
    owner.resumeMonthReads();
    if (photosLibraryFailure(error, request: PhotosLibraryRequest.month)
        is PhotosLibraryRefreshIndex) {
      unawaited(_loadLatest(resetMissingMonthRetries: true));
    } else {
      unawaited(owner.loadMonth(month));
    }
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

  /// Shows what a failed request means for the whole Library.
  void _handleFailure(Object error, PhotosLibraryRequest request) {
    _failureGeneration++;
    // A token that is gone reports as a passing failure, but nobody is signed in.
    if (widget.keepsContent &&
        error is! StateError &&
        photosSignInEnded(widget.session)) {
      _clearBeforeStatus(() {
        _reauthenticationRequired = true;
        _status = null;
      });
      return;
    }
    if (_keep(error, request)) return;
    switch (photosLibraryFailure(error, request: request)) {
      case PhotosLibraryIgnore() || PhotosLibraryRefreshIndex():
        return;
      case PhotosLibraryReauthenticate():
        _clearBeforeStatus(() {
          _reauthenticationRequired = true;
          _status = null;
        });
      case PhotosLibraryShowStatus(:final status, :final clearsLibrary):
        _clearBeforeStatus(() {
          _status = status;
          _reauthenticationRequired = false;
          // It comes back with the list once a retry reads it.
          if (status is PhotosLibraryRetryable) {
            _closeSelectionAction();
          } else {
            _selection = null;
          }
          _forgetMonths();
        }, clearLibrary: clearsLibrary);
        if (status is PhotosLibraryRetryable) {
          _holdRequests(status.problem.retryAfter);
        }
    }
  }

  void _clearForSessionLoss() {
    final alreadyInactive = _wasInactive && _reauthenticationRequired;
    _wasInactive = true;
    _retryTimer?.cancel();
    _retryTimer = null;
    _settleRefreshWaiters();
    if (!mounted || alreadyInactive) return;
    ++_loadGeneration;
    _refreshAfterLoad = false;
    _resetRetriesAfterLoad = false;
    _clearBeforeStatus(() {
      _reauthenticationRequired = true;
      _status = null;
    });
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
      // The server's wait still holds; only what was due after it is dropped.
      _retryTimer?.cancel();
      _retryTimer = null;
      _refreshDue = false;
      _clearing = true;
      _loader.clear();
      _clearing = false;
      _thumbnailLoader.clear();
    }
    if (!mounted) return;
    setState(() {
      if (clearLibrary) {
        _kept = null;
        _indexAccepted = false;
        _selection = null;
        _inView = null;
        _forgetMonths();
      }
      update();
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
      await _loadLatest(resetMissingMonthRetries: true);
    } finally {
      if (identical(_retryIntentInFlight, renderedStatus)) {
        _retryIntentInFlight = null;
      }
    }
  }

  /// Answers a tap on the Library destination while it is shown.
  void _backToTop() {
    if (!mounted ||
        ModalRoute.isCurrentOf(context) == false ||
        _selection != null) {
      return;
    }
    _tileReturn.backToTop?.call();
  }

  /// Keeps the months with selected and open photos loaded wherever the list
  /// is scrolled.
  void _keepMonths() {
    final selection = _selection;
    final still = _still;
    _loader.keptMonths = {
      if (selection != null)
        for (final photo in selection.photos.values) photo.month.key,
      if (still != null && !still.closed && !still.retired) ...[
        still.accepted.key,
        ?still.reading?.key,
      ],
    };
  }

  /// Binds the selection to the month bodies accepted now, drops what they no
  /// longer hold, and reads the selected months that are still to be read.
  void _reconcileSelection() {
    final selection = _selection;
    // Without an accepted index, an unlisted month says nothing.
    if (selection == null || !_indexAccepted) return;
    final photos = selection.photos;
    final loaded = _loader.loadedMonths;
    final listed = _loader.monthKeys.toSet();
    final unread = <String>{};
    final count = photos.length;
    for (final MapEntry(key: id, value: photo) in photos.entries.toList()) {
      if (_loader.containsAcceptedItem(photo.month, photo.item)) continue;
      final key = photo.month.key;
      final month = _loader.captureAcceptedMonth(key);
      // While the index is read, the loader still hands out the old body.
      if (month != null && _loader.isAcceptedMonth(month)) {
        final item = loaded[key]!
            .where((i) => i.id == id && i.thumbV == photo.item.thumbV)
            .firstOrNull;
        if (item != null) {
          photos[id] = (item: item, month: month);
          continue;
        }
      } else if (listed.contains(key)) {
        unread.add(key);
        continue;
      }
      photos.remove(id);
    }
    if (photos.length != count) {
      _closeSelectionAction();
      selection.overLimit = false;
    }
    _keepMonths();
    // A month out of view is read for the selection alone. A failed one waits
    // for Retry.
    for (final key in unread) {
      if (!_loader.monthErrors.containsKey(key)) {
        unawaited(_loader.loadMonth(key));
      }
    }
  }

  /// Whether every selected photo is in a body accepted now.
  bool _canAdd(_Selection selection) =>
      _indexAccepted &&
      selection.photos.isNotEmpty &&
      selection.photos.values.every(
        (p) => _loader.containsAcceptedItem(p.month, p.item),
      );

  void _startSelection(String month) {
    if (_loader.captureAcceptedMonth(month) == null) return;
    setState(() => _selection = _Selection());
  }

  void _selectFrom(PhotosTimelineBucketItem item) {
    if (_monthOf[item] == null) return;
    setState(() => _selection = _Selection());
    _toggleSelected(item);
  }

  void _toggleSelected(PhotosTimelineBucketItem item) {
    final selection = _selection;
    if (selection == null) return;
    if (selection.saving != null || selection.sharing != null) return;
    final photos = selection.photos;
    var refused = false;
    setState(() {
      if (photos.remove(item.id) == null) {
        final month = _monthOf[item];
        if (month == null || !_loader.containsAcceptedItem(month, item)) return;
        refused = photos.length >= _Selection.limit;
        if (!refused) photos[item.id] = (item: item, month: month);
      }
      selection.overLimit = refused;
    });
    // Outside setState: a month let go notifies the loader's listeners.
    _keepMonths();
    if (!refused) return;
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        _says.tooMany(_Selection.limit, video: selection.hasVideo),
        Directionality.of(context),
      ),
    );
  }

  /// Ends what the selection is doing, and a menu's single photo with it.
  void _closeSelectionAction() {
    final selection = _selection;
    if (selection == null) return;
    if (selection.single) {
      _selection = selection.before;
    } else {
      selection.closeAction();
    }
  }

  /// Back from the album picker, or out of selection.
  void _closeSelection() {
    final selection = _selection;
    if (selection == null) return;
    if (selection.choosing && _pickerBack.close()) return;
    setState(() {
      if (selection.choosing ||
          selection.saving != null ||
          selection.sharing != null) {
        _closeSelectionAction();
      } else {
        _selection = null;
      }
    });
    _keepMonths();
  }

  /// What can be done with the selected photos: the bar shows all of it, and a menu what is
  /// possible now.
  List<({PhotosSelectionKind kind, VoidCallback? run})> _selectionActions(
    _Selection selection,
  ) {
    final count = selection.photos.length;
    final sendCopy = widget.sendCopy;
    final canAdd = _canAdd(selection);
    // Asked again: the app may have moved on since this build.
    VoidCallback? when(bool offered, VoidCallback change) => !offered
        ? null
        : () {
            if (_onScreen &&
                identical(_selection, selection) &&
                _canAdd(selection)) {
              setState(change);
            }
          };
    return [
      (
        kind: PhotosSelectionKind.addToAlbum,
        run: when(canAdd, () => selection.choosing = true),
      ),
      if (sendCopy != null)
        (
          kind: PhotosSelectionKind.share,
          run: when(
            canAdd && count <= photosShareMaxItems,
            () => selection.sharing = [
              for (final MapEntry(:key, :value) in selection.photos.entries)
                PhotosSendItem(assetId: key, video: value.item.kind == 'video'),
            ],
          ),
        ),
      if (widget.onNotThisPerson case final ask?)
        (
          kind: PhotosSelectionKind.notThisPerson,
          run: !canAdd
              ? null
              : () {
                  if (_onScreen &&
                      identical(_selection, selection) &&
                      _canAdd(selection)) {
                    unawaited(_notThisPerson(selection, ask));
                  }
                },
        ),
      if (sendCopy?.archiveDialog case final dialog? when count >= 2)
        (
          kind: archiveKind(dialog),
          run: when(
            canAdd,
            () => selection.saving = List.unmodifiable(selection.photos.keys),
          ),
        ),
    ];
  }

  Future<void> _notThisPerson(
    _Selection selection,
    Future<bool> Function(List<String> assets) ask,
  ) async {
    final done = await ask(List.unmodifiable(selection.photos.keys));
    if (!done || !mounted || !identical(_selection, selection)) return;
    setState(() => _selection = null);
    _keepMonths();
  }

  /// The menu of a photo: the selection it is part of, or that photo alone.
  StubeMenu _photoMenu(
    PhotosTimelineBucketItem item, {
    required bool selectable,
    required VoidCallback open,
  }) {
    final selection = _selection;
    final selected = selection?.photos.containsKey(item.id) ?? false;
    return (
      label: selected
          ? _says.actionsFor(
              selection!.photos.length,
              video: selection.hasVideo,
            )
          : _says.actionsFor(1, video: item.kind == 'video'),
      actions: () {
        if (selected) {
          return [
            for (final (:kind, :run) in _selectionActions(selection!))
              if (run != null)
                StubeMenuAction(label: _says.action(kind), onSelected: run),
          ];
        }
        final month = _monthOf[item];
        if (month == null) return const [];
        final single = _Selection.single(selection)
          ..photos[item.id] = (item: item, month: month);
        return [
          if (selection == null)
            StubeMenuAction(label: _says.open, onSelected: open),
          if (selection != null || selectable)
            StubeMenuAction(
              label: _says.select,
              onSelected: () =>
                  selection == null ? _selectFrom(item) : _toggleSelected(item),
            ),
          for (final (:kind, :run) in _selectionActions(single))
            if (run != null)
              StubeMenuAction(
                label: _says.action(kind),
                onSelected: () {
                  if (!identical(_selection, selection)) return;
                  _selection = single;
                  run();
                  // Nothing began, as when the app moved on meanwhile.
                  if (!single.choosing && single.sharing == null) {
                    _selection = selection;
                  }
                },
              ),
        ];
      },
    );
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

  Widget _scrollableStatus(Widget child, {Widget? header}) => CustomScrollView(
    physics: const AlwaysScrollableScrollPhysics(),
    slivers: <Widget>[
      if (header != null) SliverToBoxAdapter(child: header),
      SliverFillRemaining(hasScrollBody: false, child: Center(child: child)),
    ],
  );

  Widget _reauthenticationMessage() => _scrollableStatus(
    Padding(
      padding: AlbumPage.inset(context),
      child: widget.onReauthenticate == null
          ? Semantics(
              liveRegion: true,
              child: StubeMessageBlock.info(message: _says.signInToView),
            )
          : PhotosKeptNotice(
              message: _says.signInToView,
              // Where the app offers sign-in elsewhere, this screen still needs a way on.
              tryAgain: PhotosSignInElsewhere.of(context)
                  ? (
                      label: AlbumWords.of(context).tryAgain,
                      onPressed: () => unawaited(
                        _loadLatest(resetMissingMonthRetries: true),
                      ),
                    )
                  : null,
              signIn: (
                label: _says.signInAgain,
                onPressed: _isDestinationVisible
                    ? widget.onReauthenticate
                    : null,
              ),
            ),
    ),
  );

  /// The months of the list. The same list as long as nothing shown in it
  /// changed, so that the grid cuts its rows again only then.
  List<PhotosLibraryTimelineMonth> _timelineMonths() {
    final loader = _loader;
    final loaded = _indexAccepted
        ? loader.loadedMonths
        : const <String, List<PhotosTimelineBucketItem>>{};
    final errors = _indexAccepted
        ? loader.monthErrors
        : const <String, Object>{};
    final waiting = _retryIsBlocked;
    final inputs = <_MonthInput>[];
    for (final (key, count) in _shape) {
      final accepted = loaded.containsKey(key)
          ? loader.captureAcceptedMonth(key)
          : null;
      final items = accepted == null ? null : loaded[key];
      final error = errors[key];
      var note = error == null ? null : _noteFor(error);
      final retry = note != null;
      if (items != null && items.isEmpty && !loader.isServerEmptyMonth(key)) {
        note = _says.monthNotAccessible;
      }
      inputs.add((
        key: key,
        count: count,
        accepted: accepted,
        items: items,
        note: note,
        retry: retry,
        waiting: retry && waiting,
      ));
    }
    if (listEquals(inputs, _monthInputs)) {
      return _months;
    }
    _monthInputs = inputs;
    final monthOf =
        Map<PhotosTimelineBucketItem, PhotosLibraryAcceptedMonth>.identity();
    final scopes =
        <String, ({String thumbV, PhotosLibraryAcceptedMonth month})>{};
    for (final month in inputs) {
      final accepted = month.accepted;
      if (accepted == null) continue;
      for (final item in month.items!) {
        monthOf[item] = accepted;
        scopes.putIfAbsent(
          item.id,
          () => (thumbV: item.thumbV, month: accepted),
        );
      }
    }
    _monthOf = monthOf;
    _thumbnailScopes = scopes;
    return _months = [
      for (final month in inputs)
        PhotosLibraryTimelineMonth(
          month.key,
          count: month.count,
          items: month.items,
          note: month.note,
          retryWaiting: month.waiting,
          onRetry: month.retry && !month.waiting
              ? () => _retryMonth(loader, month.key)
              : null,
          selectable:
              month.items
                  ?.where((item) => item.kind == 'photo')
                  .take(_selectableFrom)
                  .length ==
              _selectableFrom,
        ),
    ];
  }

  PhotosLibraryAcceptedMonth? _thumbnailScope(PhotosTimelineBucketItem item) {
    final held = _thumbnailScopes[item.id];
    return held?.thumbV == item.thumbV ? held?.month : null;
  }

  /// Whether every month was read and holds nothing.
  bool get _libraryIsEmpty {
    final loaded = _loader.loadedMonths;
    return _indexAccepted &&
        _loader.monthKeys.every(
          (key) =>
              loaded[key]?.isEmpty == true && _loader.isServerEmptyMonth(key),
        );
  }

  /// How many photos a month needs before it offers to choose some. On the page of a person one
  /// is enough: it may be the wrong one.
  int get _selectableFrom => widget.onNotThisPerson == null ? 2 : 1;

  Widget _list(List<PhotosLibraryTimelineMonth> months, Widget? header) {
    final owner = _loader;
    final session = widget.session;
    final generation = _loadGeneration;
    // A reload ends a selection; choosing starts over with an empty one.
    if (widget.onPick != null) _selection ??= _Selection();
    final selection = _selection;
    final canOpen = widget.createPreviewClient != null;
    void openStill(PhotosTimelineBucketItem item) => _openStillPreview(
      owner: owner,
      accepted: _monthOf[item],
      session: session,
      generation: generation,
      item: item,
    );
    void openVideo(PhotosTimelineBucketItem item) => _openVideo(
      owner: owner,
      accepted: _monthOf[item],
      session: session,
      generation: generation,
      item: item,
    );
    final grid = PhotosLibraryTimelineThumbnails(
      key: ObjectKey(owner),
      months: months,
      loader: _thumbnailLoader,
      scopeOf: _thumbnailScope,
      ownerGeneration: generation,
      onMonthsInView: _monthsInView,
      onHandleMoving: _holdReads,
      selectedIds: selection?.photos.keys.toSet(),
      onSelect: !canOpen || widget.onPick != null ? null : _startSelection,
      onLongPress: !canOpen || selection != null ? null : _selectFrom,
      onOpen: selection != null
          ? _toggleSelected
          : canOpen
          ? openStill
          : null,
      onOpenVideo: !canOpen || selection != null ? null : openVideo,
      menuOf: !canOpen || widget.onPick != null
          ? null
          : (item, {required selectable}) => _photoMenu(
              item,
              selectable: selectable,
              open: () =>
                  item.kind == 'video' ? openVideo(item) : openStill(item),
            ),
      semanticsEpoch: _gridEpoch,
      tileReturn: _tileReturn,
      headingFocus: _headingFocus,
      headingMonth: _headingMonth,
      isVisible: _isDestinationVisible,
      now: widget.now,
      header: header,
    );
    final saving = selection?.saving;
    final choosing = selection != null && selection.choosing;
    final sharing = selection?.sharing;
    final covered = choosing || saving != null;
    // A system Back closes a photo beside the grid first.
    final ownsBack =
        _onScreen &&
        _stillBeside == null &&
        selection != null &&
        widget.onPick == null;
    return PopScope(
      canPop: !ownsBack,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && ownsBack) _closeSelection();
      },
      child: Column(
        children: [
          if (selection == null || saving != null)
            const SizedBox.shrink()
          else if (widget.onPick != null)
            _pickBar(selection)
          else
            StubeSelectionBar(
              label: _selectedWords(selection),
              back: selection.choosing,
              onClose: _closeSelection,
            ),
          Expanded(
            // Both neighbours change as a selection starts; without a key the
            // list would be built afresh and lose the person's place.
            key: const ValueKey('photos-library-list'),
            child: MediaQuery.removePadding(
              context: context,
              // The bars above and below keep clear of the system's.
              removeTop: _selectionHasBars,
              // While picking the album there is no row below.
              removeBottom: _selectionHasBars && !choosing,
              child: PhotosSheetOver(
                sheet: sharing != null && selection != null
                    ? _shareSelection(selection, sharing, session, generation)
                    : null,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    // The list stays, and with it the person's place.
                    ExcludeFocus(
                      excluding: covered,
                      child: Offstage(offstage: covered, child: grid),
                    ),
                    if (saving != null && selection != null)
                      _saveSelection(selection, saving, session, generation),
                    if (choosing)
                      SafeArea(
                        top: false,
                        child: SingleChildScrollView(
                          key: ObjectKey(selection),
                          child: _albumPicker(
                            selection,
                            owner,
                            session,
                            generation,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
          if (selection == null || !_selectionHasBars)
            const SizedBox.shrink()
          else
            _selectionActionRow(selection),
        ],
      ),
    );
  }

  /// Whether the selection has its bar above the grid and its actions below it.
  bool get _selectionHasBars =>
      widget.onPick == null && _selection != null && _selection!.saving == null;

  String _selectedWords(_Selection selection) {
    final count = selection.photos.length;
    return _says.selected(count, limit: count == _Selection.limit);
  }

  /// What a chooser says above its photos.
  Widget _pickBar(_Selection selection) {
    final onPick = widget.onPick!;
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Semantics(liveRegion: true, child: Text(_selectedWords(selection))),
        TextButton(
          onPressed: !_canAdd(selection)
              ? null
              : () {
                  if (_canAdd(selection)) {
                    onPick(
                      selection.photos.keys.toList(),
                      video: selection.hasVideo,
                    );
                  }
                },
          child: Text(_says.next),
        ),
        ..._unreadSelection(selection),
        ..._overLimit(selection),
      ],
    );
  }

  // Announced on each attempt, which a live region would not do.
  List<Widget> _overLimit(_Selection selection) => [
    if (selection.overLimit)
      Padding(
        padding: EdgeInsets.symmetric(
          horizontal: Theme.of(context).extension<StubeTokens>()!.space4,
        ),
        child: Text(_says.tooMany(_Selection.limit, video: selection.hasVideo)),
      ),
  ];

  /// What can be done with the selection, and above it why something cannot.
  Widget _selectionActionRow(_Selection selection) {
    final actions = selection.choosing
        ? const <({PhotosSelectionKind kind, VoidCallback? run})>[]
        : _selectionActions(selection);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (actions.any((action) => action.kind == PhotosSelectionKind.share) &&
            selection.photos.length > photosShareMaxItems)
          Text(_says.tooManyToShare),
        if (!selection.choosing) ..._unreadSelection(selection),
        ..._overLimit(selection),
        if (actions.isNotEmpty)
          StubeSelecting(
            child: StubeSelectionActions(
              actions: [
                // Share first, as in an album.
                for (final (:kind, :run) in [
                  ...actions.where(
                    (action) => action.kind == PhotosSelectionKind.share,
                  ),
                  ...actions.where(
                    (action) => action.kind != PhotosSelectionKind.share,
                  ),
                ])
                  photosSelectionAction(kind, run, _says),
              ],
            ),
          ),
      ],
    );
  }

  /// Why selected photos can't be added, with Retry.
  List<Widget> _unreadSelection(_Selection selection) {
    final errors = _indexAccepted
        ? _loader.monthErrors
        : const <String, Object>{};
    final failed = <String>{
      for (final photo in selection.photos.values)
        if (errors.containsKey(photo.month.key) &&
            !_loader.containsAcceptedItem(photo.month, photo.item))
          photo.month.key,
    };
    if (failed.isEmpty) return const [];
    final note = _noteFor(errors[failed.first]!);
    if (note == null) return const [];
    final owner = _loader;
    return [
      Semantics(
        liveRegion: true,
        child: Text(
          _says.monthNotLoaded(_monthLabel(context, failed.first), note),
        ),
      ),
      TextButton(
        onPressed: _retryIsBlocked
            ? null
            : () {
                for (final key in failed) {
                  _retryMonth(owner, key);
                }
              },
        child: Text(_says.retry),
      ),
    ];
  }

  Widget _saveSelection(
    _Selection selection,
    List<String> ids,
    AccountSession session,
    int generation,
  ) {
    final dialog = widget.sendCopy?.archiveDialog;
    if (dialog == null) return const SizedBox.shrink();
    final refresh = _loader.refreshGeneration();
    bool current() =>
        _isCurrentSession() &&
        _onScreen &&
        identical(session, widget.session) &&
        generation == _loadGeneration &&
        identical(_selection, selection) &&
        identical(selection.saving, ids) &&
        refresh == _loader.refreshGeneration() &&
        _indexAccepted;
    // Keep the per-chunk guard constant time. Check every item before planning
    // and again before handing over the completed file.
    bool accepted() =>
        current() &&
        _canAdd(selection) &&
        listEquals(ids, selection.photos.keys.toList());
    return PhotosArchiveSave(
      title: _says.selected(ids.length),
      assets: ids,
      dialog: dialog,
      isCurrent: accepted,
      close: _closeSelection,
      fills: true,
      client: OwnerAlbumContentsClient(
        session: session,
        httpClient: widget
            .createPreviewClient!(session: session, isCurrent: current)
            .httpClient,
        isCurrent: current,
        onAuthenticationFailure: (_) async {
          if (current()) _clearForSessionLoss();
        },
      ),
    );
  }

  Widget _shareSelection(
    _Selection selection,
    List<PhotosSendItem> items,
    AccountSession session,
    int generation,
  ) {
    final service = widget.sendCopy;
    if (service == null) return const SizedBox.shrink();
    bool current() =>
        _isCurrentSession() &&
        _onScreen &&
        identical(session, widget.session) &&
        generation == _loadGeneration &&
        identical(_selection, selection) &&
        identical(selection.sharing, items);
    return PhotosShareSeveralPanel(
      items: items,
      service: service,
      isCurrent: current,
      close: (keep) {
        if (!identical(_selection, selection)) return;
        setState(() {
          selection.photos.removeWhere((id, _) => !keep.contains(id));
          _closeSelectionAction();
          if (keep.isEmpty) _selection = selection.before;
        });
        _keepMonths();
      },
      client: OwnerAlbumContentsClient(
        session: session,
        httpClient: widget
            .createPreviewClient!(session: session, isCurrent: current)
            .httpClient,
        isCurrent: current,
        onAuthenticationFailure: (_) async {
          if (current()) _clearForSessionLoss();
        },
      ),
    );
  }

  final _pickerBack = AlbumInnerBack();

  Widget _albumPicker(
    _Selection selection,
    PhotosLibraryMonthLoader owner,
    AccountSession session,
    int generation,
  ) {
    final factory = widget.createPreviewClient!;
    final photos = selection.photos.values.toList();
    bool current() =>
        _isCurrentSession() &&
        identical(session, widget.session) &&
        generation == _loadGeneration &&
        identical(owner, _loader) &&
        photos.every((p) => owner.containsAcceptedItem(p.month, p.item));
    return OwnerAlbumsSection(
      session: session,
      addAssetIds: [for (final p in photos) p.item.id],
      addsVideo: selection.hasVideo,
      pickerBack: _pickerBack,
      httpClient: factory(session: session, isCurrent: current).httpClient,
      isSessionActive: (_) => current(),
      onAuthenticationFailure: (_) async {
        if (current()) _clearForSessionLoss();
      },
      retryDeadline: (_) => _albumDeadline,
      onRetryAfter: (_, deadline) => _albumDeadline = deadline,
      now: widget.now,
    );
  }

  @override
  Widget build(BuildContext context) {
    _lookForNewPhotosWhenFree();
    _monthsShown = false;
    var listShown = false;
    if (_indexAccepted && _status == null) {
      _shape = [
        for (final key in _loader.monthKeys) (key, _loader.countOf(key)),
      ];
    }
    // At large text the chips lead the list and scroll away with it.
    final chips = _filterChips();
    final large = stubeLargeText(context);
    final kept = _keptNotice();
    // At large text the notice scrolls with the list too, or it would fill the screen.
    final leading = !large
        ? null
        : kept == null
        ? chips
        : Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [?chips, kept],
          );
    Widget content;
    if (!_isCurrentSession() || _reauthenticationRequired) {
      content = _reauthenticationMessage();
    } else if (_status case final status?) {
      content = _scrollableStatus(
        PhotosLibraryStatusView(
          status: status,
          onRetry: status is PhotosLibraryRetryable
              ? _retryCallbackFor(status)
              : null,
          now: widget.now,
        ),
        header: leading,
      );
    } else if (_libraryIsEmpty) {
      content = _scrollableStatus(
        PhotosLibraryStatusView(
          status: const PhotosLibraryEmpty(),
          onOpenBackup: widget.onOpenBackup,
        ),
        header: leading,
      );
      if (_filter != PhotosLibraryFilter.all) {
        content = _scrollableStatus(
          StubeEmptyState(title: _says.nothingIn(_filter), icon: 'photos'),
          header: leading,
        );
      }
    } else {
      final months = _timelineMonths();
      if (months.isEmpty) {
        content = _scrollableStatus(
          const PhotosLibraryStatusView(status: PhotosLibraryLoading()),
          header: leading,
        );
      } else {
        _monthsShown = _indexAccepted;
        listShown =
            _selection?.choosing != true &&
            _selection?.saving == null &&
            _selection?.sharing == null;
        // The scope wraps the list only; the status, Retry and the
        // reauthentication notice stay outside it, so they can always take
        // focus.
        // The keys are outside it: a tile scrolled away leaves its focus to
        // the scope.
        content = CallbackShortcuts(
          bindings: listShown ? _listKeys : const {},
          child: FocusScope.withExternalFocusNode(
            focusScopeNode: _gridScope,
            child: _list(months, leading),
          ),
        );
      }
    }
    _offerGoToMonth(listShown);
    final library = RefreshIndicator(
      onRefresh: () => _loadLatest(resetMissingMonthRetries: true),
      child: Focus(
        focusNode: _regionFocus,
        includeSemantics: false,
        child: _withOfflineBanner(content),
      ),
    );
    final body = chips == null && !widget.keepsContent
        ? library
        : Column(
            children: [
              // All keep their place, so the grid under them keeps its own.
              if (leading == null && chips != null)
                chips
              else
                const SizedBox.shrink(),
              if (!large && kept != null) kept else const SizedBox.shrink(),
              Expanded(child: library),
            ],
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
            Expanded(child: body),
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

  /// The filter's chips, keyed so that they keep focus as they move; null without a filter.
  Widget? _filterChips() {
    final filter = widget.filter;
    if (filter == null ||
        !_isCurrentSession() ||
        _reauthenticationRequired ||
        (_status != null && _filter == PhotosLibraryFilter.all)) {
      return null;
    }
    return KeyedSubtree(
      key: _chipsKey,
      // At large text they are part of the list, switched off while selecting:
      // taking them away would move every photo under the finger.
      child: _selectionHasBars && !stubeLargeText(context)
          ? const SizedBox.shrink()
          : PhotosLibraryFilterChips(
              selected: filter.value,
              onSelected: _selection == null
                  ? (chosen) => filter.value = chosen
                  : null,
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
      builder: (_) => PhotosOpenPage(
        pages: widget.pages,
        path: '/asset/${item.id}',
        child: PhotosVideoPage(
          assetId: item.id,
          session: session,
          isCurrent: current,
          ownershipChanges: _previewOwnership,
          createClient: createClient,
          copies: widget.sendCopy,
          onSignInAgain: widget.keepsContent ? widget.onReauthenticate : null,
          onReauthenticationRequired: () {
            unawaited(
              _handleThumbnailReauthentication(
                _loader,
                session,
                _loadGeneration,
              ),
            );
            // The Library offers to sign in.
            if (route.isActive) route.navigator?.removeRoute(route);
          },
        ),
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
    _safeMonth = accepted.key;
    final openedAt = _tileReturn.viewportRevision;
    var moved = false;
    PhotosLibraryStillOrder? readOrder() =>
        identical(_still, still) && !still.closed
        ? _stillOrder(still: still, session: session, generation: generation)
        : null;
    bool move(PhotosLibraryStillDirection direction) => _moveStill(
      still,
      readOrder,
      direction,
      owner: owner,
      session: session,
      generation: generation,
    );

    // A manual Back returns to the tile last shown. An automatic dismissal has
    // set [retired] first and keeps group 3's safe target.
    void returnToTile() {
      if (still.retired) return;
      final target = still.current.value;
      final month = still.accepted;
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
          owner.containsAcceptedItem(month, target);
      unawaited(
        _tileReturn
            .show(
              target,
              preserveOffsetAt: moved ? null : openedAt,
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
      ..current.addListener(() {
        moved = true;
        still.notice = null;
        // A month still being read is no longer wanted.
        if (still.reading != null) {
          still.reading = null;
          _keepMonths();
        }
        _revealBeside(still);
      })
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
          month: _monthDate(still.accepted.key),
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
      _keepMonths();
      _revealBeside(still);
    } else {
      _still = still;
      _keepMonths();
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
        if (identical(_still, still)) {
          _still = null;
          if (mounted && !_disposedForPreview) _keepMonths();
        }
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
    if (mounted && identical(_still, still)) {
      setState(() => _still = null);
      _keepMonths();
    }
    // The viewer listens until the next frame unmounts it.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => still.dispose())
      ..ensureVisualUpdate();
  }

  /// The stills of the shown photo's month in grid order.
  /// Null when the month, session or screen has moved on.
  PhotosLibraryStillOrder? _stillOrder({
    required _OpenStill still,
    required AccountSession session,
    required int generation,
  }) {
    final owner = _loader;
    final items = owner.acceptedMonths[still.accepted];
    if (items == null ||
        !mounted ||
        !_isCurrentSession() ||
        !identical(session, widget.session) ||
        generation != _loadGeneration) {
      return null;
    }
    return PhotosLibraryStillOrder(
      photosLibraryRenderedStills(items),
      still.current.value,
      moreBefore:
          _monthBeside(still, PhotosLibraryStillDirection.previous) != null,
      moreAfter: _monthBeside(still, PhotosLibraryStillDirection.next) != null,
    );
  }

  /// The nearest month of the bucket list in [direction] that may hold a still.
  String? _monthBeside(
    _OpenStill still,
    PhotosLibraryStillDirection direction,
  ) {
    final keys = _loader.monthKeys;
    final loaded = _loader.loadedMonths;
    final step = direction == PhotosLibraryStillDirection.next ? 1 : -1;
    final from = keys.indexOf(still.accepted.key);
    if (from < 0) return null;
    for (var i = from + step; i >= 0 && i < keys.length; i += step) {
      final key = keys[i];
      if (_loader.countOf(key) > 0 &&
          !still.barren.contains(key) &&
          (loaded[key]?.any((item) => item.kind == 'photo') ?? true)) {
        return key;
      }
    }
    return null;
  }

  /// Moves to the requested still in the list's order. Returns false at an end of
  /// the Library, or when the month, session or screen has moved on.
  bool _moveStill(
    _OpenStill still,
    PhotosLibraryStillOrder? Function() readOrder,
    PhotosLibraryStillDirection direction, {
    required PhotosLibraryMonthLoader owner,
    required AccountSession session,
    required int generation,
  }) {
    final order = readOrder();
    if (order == null) return false;
    final to = switch (direction) {
      PhotosLibraryStillDirection.next => order.next,
      PhotosLibraryStillDirection.previous => order.previous,
      PhotosLibraryStillDirection.first =>
        order.previous == null ? null : order.stills.first,
      PhotosLibraryStillDirection.last =>
        order.next == null ? null : order.stills.last,
    };
    if (to != null) {
      still.current.value = to;
      return true;
    }
    final beyond = switch (direction) {
      PhotosLibraryStillDirection.next => order.hasNext,
      PhotosLibraryStillDirection.previous => order.hasPrevious,
      _ => false,
    };
    if (!beyond || still.reading?.direction == direction) return false;
    unawaited(
      _moveIntoMonth(
        still,
        direction,
        owner: owner,
        session: session,
        generation: generation,
      ),
    );
    return true;
  }

  /// Shows the nearest still of a neighboring month, reading months until one
  /// has a still. A failed read leaves the photo shown and says why; only
  /// another press reads again.
  Future<void> _moveIntoMonth(
    _OpenStill still,
    PhotosLibraryStillDirection direction, {
    required PhotosLibraryMonthLoader owner,
    required AccountSession session,
    required int generation,
  }) async {
    bool open() =>
        mounted &&
        identical(_still, still) &&
        !still.closed &&
        !still.retired &&
        identical(owner, _loader) &&
        identical(session, widget.session) &&
        generation == _loadGeneration &&
        _isCurrentSession();
    void stop(String Function(BuildContext context)? notice) {
      still
        ..reading = null
        ..notice = notice;
      _keepMonths();
      _notifyStillOrderChanged();
    }

    while (open()) {
      final key = _monthBeside(still, direction);
      if (key == null) {
        return stop((context) => ViewerWords.of(context).noMorePhotos);
      }
      void failed(MonthFault fault, [String? title]) => stop(
        (context) =>
            ViewerWords.of(context)
                .monthFailed(_monthLabel(context, key), fault, title),
      );
      var items = owner.loadedMonths[key];
      if (items == null) {
        if (_retryIsBlocked) {
          return failed(MonthFault.busy);
        }
        final read = still.reading = (key: key, direction: direction);
        still.notice = (context) =>
            ViewerWords.of(context).loadingMonth(_monthLabel(context, key));
        _notifyStillOrderChanged();
        _keepMonths();
        owner.resumeMonthReads();
        await owner.loadMonth(key);
        if (!open() || still.reading != read) return;
        items = owner.loadedMonths[key];
        if (items == null) {
          final error = owner.monthErrors[key];
          final fault = error == null ? null : _faultOf(error);
          return fault == null ? stop(null) : failed(fault.$1, fault.$2?.title);
        }
      }
      final stills = photosLibraryRenderedStills(items);
      final accepted = owner.captureAcceptedMonth(key);
      if (stills.isEmpty || accepted == null) {
        still.barren.add(key);
        continue;
      }
      still
        ..reading = null
        ..accepted = accepted;
      setState(() => _safeMonth = key);
      still.current.value = direction == PhotosLibraryStillDirection.next
          ? stills.first
          : stills.last;
      // The month left stays until the viewer no longer checks against it.
      WidgetsBinding.instance
        ..addPostFrameCallback((_) {
          if (mounted) _keepMonths();
        })
        ..ensureVisualUpdate();
      return;
    }
  }

  /// The month heading the grid shows for the month [key].
  String _monthLabel(BuildContext context, String key) =>
      MaterialLocalizations.of(context).formatMonthYear(_monthDate(key));

  static DateTime _monthDate(String key) =>
      DateTime(int.parse(key.substring(0, 4)), int.parse(key.substring(5, 7)));

  /// A viewer for [item], with every callback bound to that item alone.
  Widget _stillPreview({
    required _OpenStill still,
    required PhotosLibraryMonthLoader owner,
    required AccountSession session,
    required int generation,
    required PhotosLibraryPreviewClientFactory createClient,
    required PhotosLibraryStillOrder? order,
    required DateTime month,
    required bool Function(PhotosLibraryStillDirection direction) onMove,
    required VoidCallback onClose,
    required VoidCallback onRetire,
  }) {
    final item = still.current.value;
    final accepted = still.accepted;
    final hold = still.hold;
    return PhotosOpenPage(
      pages: widget.pages,
      path: '/asset/${item.id}',
      child: PhotosLibraryStillPreview(
        key: still.viewer,
        onClose: onClose,
        beside: still.route == null,
        // A page of its own covers the Library, which then counts as hidden.
        visible: still.route != null || _onScreen,
        session: session,
        item: item,
        onAutomaticRetire: onRetire,
        order: order,
        month: month,
        notice: still.notice,
        onMove: onMove,
        isSessionActive: widget.isSessionActive,
        ownershipChanges: _previewOwnership,
        isCurrent: () =>
            mounted &&
            !_disposedForPreview &&
            identical(owner, _loader) &&
            identical(session, widget.session) &&
            generation == _loadGeneration &&
            owner.containsAcceptedItem(still.followed(accepted), item),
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
              !owner.containsAcceptedItem(still.followed(accepted), item)) {
            return;
          }
          if (owner.removeAcceptedItem(still.followed(accepted), item)) {
            _thumbnailLoader.evict(item.id);
          }
        },
        onReauthenticationRequired: () {
          unawaited(
            _handleThumbnailReauthentication(owner, session, generation),
          );
        },
        onSignInAgain: widget.keepsContent ? widget.onReauthenticate : null,
      ),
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
    if (_keep(_refused, PhotosLibraryRequest.month)) return;
    _clearBeforeStatus(() {
      _reauthenticationRequired = true;
      _status = null;
    });
  }
}
