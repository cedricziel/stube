import 'dart:async';

import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_kept_notice.dart';
import 'photos_library_still_preview.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_search_albums_controller.dart';
import 'photos_search_albums_group.dart';
import 'photos_search_albums_host.dart';
import 'photos_search_controller.dart';
import 'photos_search_gate.dart';
import 'photos_search_retry_after.dart';
import 'photos_search_still_preview.dart';
import 'photos_video_page.dart';
import 'texts/album_words.dart';
import 'texts/library_words.dart';
import 'texts/search_words.dart';

/// Builds the account-bound client for one screen, reading [generation] as its search generation.
typedef PhotosSearchClientFactory = PhotosSearchClient Function(
  int Function() generation,
);

/// The Library's search screen (photos-online-search group 7).
///
/// It sends a query when a person presses Enter, or 200 ms after they stop typing at least two
/// characters, shows the results in the shared media grid and pages on scroll. The results of the
/// previous query stay, marked as updating, while a typed query loads. Results, queries and decoded images live in memory only and end
/// with this screen.
class PhotosSearchScreen extends StatefulWidget {
  /// Creates the screen for the account whose thumbnails are keyed by [accountKey].
  const PhotosSearchScreen({
    required this.accountKey,
    required this.createClient,
    required this.session,
    required this.createVideoClient,
    required this.identity,
    required this.snapshot,
    required this.snapshots,
    required this.onRetryAvailability,
    required this.onReauthenticate,
    this.now,
    this.foregroundStarted,
    this.foregroundConfirmed,
    this.gate,
    this.albums,
    this.focusLoadingOnOpen = false,
    this.focusQueryOnOpen = false,
    super.key,
  });

  /// Focus the field when the Library keyboard shortcut opens Search.
  final bool focusQueryOnOpen;

  /// Keys the thumbnail cache; changes only with the account.
  final String accountKey;

  /// Builds the client the controller and the thumbnails read through.
  final PhotosSearchClientFactory createClient;

  /// The account a video plays as; null when nobody is signed in, and then no video opens.
  final AccountSession? session;

  /// Builds the client a video is read through; it returns a 401 instead of ending the session.
  final PhotosLibraryPreviewClientFactory createVideoClient;

  /// The (origin, account) this screen searches as.
  final DiscoveryIdentity identity;

  /// The coordinator's current snapshot.
  final DiscoverySnapshot Function() snapshot;

  /// One event for every change of [snapshot].
  final Stream<DiscoverySnapshot> snapshots;

  /// Runs a discovery refresh as a manual retry; the screen reads the outcome from [snapshot].
  final Future<void> Function() onRetryAvailability;

  /// Opens sign-in again without ending the account's session.
  final VoidCallback onReauthenticate;

  /// The clock a Retry-After is judged by; defaults to [DateTime.now].
  final DateTime Function()? now;

  /// A return to the foreground has begun: the screen drops its results at once, keeping the query.
  final Stream<void>? foregroundStarted;

  /// One event each time a foreground return confirmed this identity and still lists
  /// `photos/asset`; null when the app sends none. The retained query is asked again, once.
  final Stream<void>? foregroundConfirmed;

  /// The app's availability gate: "cannot confirm" and the time a hold ends. Without one the
  /// screen reads the snapshot alone.
  final PhotosSearchGate? gate;

  /// What the screen needs to show matching albums above the photos; without it, and on a server
  /// that does not list the album source, the screen shows photos only.
  final PhotosSearchAlbumsHost? albums;

  /// Whether the screen opens because a session replacement removed the control that had focus:
  /// while the new bind is pending, focus goes once to the loading heading.
  final bool focusLoadingOnOpen;

  @override
  State<PhotosSearchScreen> createState() => _PhotosSearchScreenState();
}

class _PhotosSearchScreenState extends State<PhotosSearchScreen> {
  late final PhotosSearchController _controller;
  late final PhotosLibraryThumbnailLoader _thumbnails;

  /// The preview's own loader: one asset at a time, in memory, bound to this screen's search
  /// generation, so its bytes, its decoded image and its 429 wait end with the generation and
  /// are shared with nothing else, the Library included.
  late final PhotosLibraryThumbnailLoader _previews;

  /// The albums found for the query the photos are asked for, and the covers of their rows. Null
  /// without a host: such a screen shows photos only.
  PhotosSearchAlbumsController? _albums;
  PhotosLibraryThumbnailLoader? _covers;
  late final PhotosSearchClient _albumClient;
  Route<bool>? _albumRoute;

  /// The still preview or video that covers the results, if one is open.
  ({
    PhotosTimelineBucketItem item,
    Route<void> route,
    NavigatorState navigator,
    int generation,
  })?
  _preview;

  /// Assets a typed denial of either their thumbnail or their preview removed from the results,
  /// until the generation ends. Every later action on them is dropped.
  final _previewRemoved = <String>{};

  late final StreamSubscription<DiscoverySnapshot> _availability;
  final _field = TextEditingController();
  final _fieldFocus = FocusNode(debugLabel: 'photos-search-field');
  var _retryingAvailability = false;
  var _retrySequence = 0;
  late final PhotosSearchGate _gate = widget.gate ?? PhotosSearchGate();
  final _resultsHeading = FocusNode(
    debugLabel: 'photos-search-results-heading',
    skipTraversal: true,
  );
  final _loadingHeading = FocusNode(
    debugLabel: 'photos-search-loading-heading',
    skipTraversal: true,
  );
  final _cannotConfirmHeading = FocusNode(
    debugLabel: 'photos-search-cannot-confirm-heading',
    skipTraversal: true,
  );
  final _disabledHeading = FocusNode(
    debugLabel: 'photos-search-disabled-heading',
    skipTraversal: true,
  );
  final _bodyFocus = FocusNode(
    debugLabel: 'photos-search-body',
    canRequestFocus: false,
    skipTraversal: true,
  );
  _StateKind? _lastKind;
  var _focusResultsAfterRerun = false;
  ({FocusNode node, _StateKind kind})? _deferredFocus;

  /// Whether the body held focus when a foreground return cleared the results, so the loading
  /// heading takes it even if a frame passed and the focused control is already gone. It is
  /// consumed by the loading its own round brings and dropped by anything else that settles the
  /// return, by a new search, or by the person moving focus elsewhere.
  var _loadingFocusIntent = false;
  FocusNode? _intentOrigin;
  var _intentOriginGone = false;
  FocusNode? _intentBaseline;

  DateTime _now() => (widget.now ?? DateTime.now)();

  @override
  void initState() {
    super.initState();
    late final PhotosSearchController controller;
    final client = widget.createClient(() => controller.generation);
    controller = _controller = PhotosSearchController(
      client: client,
      now: _now,
      signInEnded: () {
        final session = widget.session;
        return session != null && photosSignInEnded(session);
      },
    );
    _thumbnails = PhotosLibraryThumbnailLoader(
      accountKey: widget.accountKey,
      retryAfterCap: photosSearchRetryAfterCap,
      automaticReloadLimit: null,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => client.getThumbnail(
            assetId: assetId,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
      now: widget.now,
    );
    _previews = PhotosLibraryThumbnailLoader(
      accountKey: widget.accountKey,
      maxInFlight: 1,
      retryAfterCap: photosSearchRetryAfterCap,
      automaticReloadLimit: null,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => client.getPreview(
            assetId: assetId,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
      now: widget.now,
    );
    _albumClient = client;
    if (widget.albums case final host?) {
      _albums = PhotosSearchAlbumsController(
        search: (query) => client.searchAlbums(query: query),
        lists: host.listAlbums,
        names: host.memberNames,
      )..addListener(_albumsChanged);
      _covers = PhotosLibraryThumbnailLoader(
        accountKey: widget.accountKey,
        retryAfterCap: photosSearchRetryAfterCap,
        automaticReloadLimit: null,
        fetch:
            ({
              required assetId,
              required thumbV,
              required transfer,
              required canSendRequest,
            }) => client.getThumbnail(
              assetId: assetId,
              transfer: transfer,
              canSendRequest: canSendRequest,
            ),
        now: widget.now,
      )..addListener(_albumsChanged);
    }
    _thumbnails.addListener(_thumbnailsChanged);
    _previews.addListener(_previewChanged);
    _controller.addListener(_changed);
    _wasReady = _availabilityNow == _Availability.ready;
    _lastKind = _kindNow;
    if (widget.focusLoadingOnOpen && _lastKind == _StateKind.loading) {
      _focusLater(_loadingHeading, _StateKind.loading);
    }
    _gate.addListener(_gateChanged);
    _availability = widget.snapshots.listen((_) => _availabilityChanged());
    _foregroundBegan = widget.foregroundStarted?.listen(
      (_) => _foregroundStart(),
    );
    _foreground = widget.foregroundConfirmed?.listen((_) => _rerun());
  }

  late bool _wasReady;
  StreamSubscription<void>? _foreground;
  StreamSubscription<void>? _foregroundBegan;

  /// A return to the foreground begins: everything shown, decoded or in flight goes at once and
  /// only the query text stays, so a round that discovery reuses cannot leave old results behind.
  void _foregroundStart() {
    if (!mounted) return;
    // An open preview goes first, before this return's refresh request is made: the person was
    // looking at a result, so the intent to land on the loading heading holds for it too.
    final bodyHadFocus = _bodyFocus.hasFocus || _preview != null;
    final origin = _preview == null ? FocusManager.instance.primaryFocus : null;
    _endPreview();
    _controller.clearResults();
    _clearImages();
    setState(() {});
    _track();
    // Only now: the state change above is not this return's own loading.
    if (bodyHadFocus) _holdLoadingFocus(origin);
  }

  void _holdLoadingFocus(FocusNode? origin) {
    if (!_loadingFocusIntent) FocusManager.instance.addListener(_focusMoved);
    _loadingFocusIntent = true;
    _intentOrigin ??= origin;
  }

  void _dropLoadingFocus() {
    if (_loadingFocusIntent) FocusManager.instance.removeListener(_focusMoved);
    _loadingFocusIntent = false;
    _intentOrigin = null;
    _intentOriginGone = false;
    _intentBaseline = null;
  }

  /// A person moving focus away ends the intent. While the focused control is still there, any
  /// move out of the body is theirs; once it is gone, the first change is the framework's own
  /// (focus falling back) and the next different one is theirs.
  void _focusMoved() {
    assert(mounted, 'a focus listener outlived its screen');
    if (!_loadingFocusIntent) return;
    final primary = FocusManager.instance.primaryFocus;
    final origin = _intentOrigin;
    if (origin != null && origin.context != null && !_intentOriginGone) {
      if (!_bodyFocus.hasFocus &&
          primary != null &&
          primary is! FocusScopeNode) {
        _dropLoadingFocus();
      }
      return;
    }
    if (!_intentOriginGone) {
      _intentOriginGone = true;
      _intentBaseline = primary;
      return;
    }
    if (primary != _intentBaseline) _dropLoadingFocus();
  }

  /// Losing the server's confirmation (a foreground return asking again, a failed refresh, a
  /// source that is no longer listed) drops every result, image and page at once and keeps only
  /// the query text; nothing of them returns when the server confirms again.
  void _availabilityChanged() {
    if (!mounted) return;
    final ready = _availabilityNow == _Availability.ready;
    if (_wasReady && !ready) {
      _controller.clearResults();
      _clearImages();
    }
    _wasReady = ready;
    if (_availabilityNow != _Availability.checking) _dropLoadingFocus();
    setState(() {});
    _track();
  }

  void _gateChanged() {
    if (!mounted) return;
    _availabilityChanged();
  }

  /// The retained query again, from the first page, once, after a confirming foreground return.
  void _rerun() {
    if (!mounted || _availabilityNow != _Availability.ready) return;
    _dropLoadingFocus();
    final before = _controller.generation;
    _focusResultsAfterRerun = true;
    _controller.rerun();
    if (_controller.generation != before) _clearImages();
  }

  @override
  void dispose() {
    _endPreview(whenIdle: true);
    _dropLoadingFocus();
    unawaited(_availability.cancel());
    unawaited(_foreground?.cancel());
    unawaited(_foregroundBegan?.cancel());
    _gate.removeListener(_gateChanged);
    if (widget.gate == null) _gate.dispose();
    for (final node in [
      _resultsHeading,
      _loadingHeading,
      _cannotConfirmHeading,
      _disabledHeading,
      _bodyFocus,
    ]) {
      node.dispose();
    }
    _controller
      ..removeListener(_changed)
      ..dispose();
    _thumbnails
      ..removeListener(_thumbnailsChanged)
      ..dispose();
    _previews
      ..removeListener(_previewChanged)
      ..dispose();
    _albums
      ?..removeListener(_albumsChanged)
      ..dispose();
    _covers
      ?..removeListener(_albumsChanged)
      ..dispose();
    _removeAlbumRoute();
    _field.dispose();
    _fieldFocus.dispose();
    super.dispose();
  }

  /// Drops every thumbnail and any preview with its wait: a new search generation starts with none.
  void _clearImages() {
    _thumbnails.clear();
    _endPreview();
    _previews.clear();
    _previewRemoved.clear();
  }

  /// Opens one `image/*` result in the still preview, over the results this screen keeps.
  void _openPreview(PhotosSearchHit hit) {
    if (_preview != null ||
        _previewRemoved.contains(hit.assetId) ||
        !_canOpen(hit) ||
        _availabilityNow != _Availability.ready ||
        _controller.phase != PhotosSearchPhase.results) {
      return;
    }
    final item = _bucketItem(hit);
    final video = _isVideo(hit);
    final generation = _controller.generation;
    final navigator = Navigator.of(context);
    final route = MaterialPageRoute<void>(
      builder: (_) => video
          ? _videoPage(hit.assetId, generation)
          : PhotosSearchStillPreview(
              title: hit.title,
              item: item,
              loader: _previews,
              onRetry: () => _previews.retry(item),
              now: widget.now,
            ),
    );
    _preview = (
      item: item,
      route: route,
      navigator: navigator,
      generation: generation,
    );
    if (!video) _previews.demand(item);
    unawaited(route.popped.then((_) => _previewPopped(route)));
    unawaited(navigator.push(route));
  }

  Widget _videoPage(String id, int generation) => PhotosVideoPage(
    assetId: id,
    session: widget.session!,
    isCurrent: () => mounted && generation == _controller.generation,
    createClient: widget.createVideoClient,
    onReauthenticationRequired: () {
      _endPreview();
      _controller.requireReauthentication(generation);
    },
    onDenied: () => _deny(id),
  );

  /// Back, or the system's back, closed the preview.
  void _previewPopped(Route<void> route) {
    if (_preview?.route == route) _endPreview(restoreFocus: true);
  }

  /// A typed denial of a thumbnail: the asset goes, whichever result it is.
  void _thumbnailsChanged() {
    if (!mounted) return;
    for (final outcome in _thumbnails.outcomes) {
      if (outcome.failure is PhotosThumbnailRemoved &&
          _thumbnails.markOutcomeHandled(outcome)) {
        _deny(outcome.item.id);
      }
    }
  }

  /// Removes [id] from the results, once, whichever of its two renditions was denied: both
  /// loaders forget it (bytes, decoded image, pending request, retry and 429 bookkeeping), and if
  /// it is the open preview that preview closes and focus goes to the results heading. A preview
  /// of another asset stays.
  void _deny(String id) {
    if (!_previewRemoved.add(id)) return;
    final open = _preview;
    _previews.evict(id);
    _thumbnails.evict(id);
    if (open != null && open.item.id == id) _endPreview(restoreFocus: true);
    if (mounted) setState(() {});
  }

  /// A denial or a 401 on the open preview: the asset goes, or the session asks to sign in.
  void _previewChanged() {
    final open = _preview;
    if (open == null || !mounted) return;
    switch (_previews.failureFor(open.item)) {
      case PhotosThumbnailRemoved():
        _deny(open.item.id);
      case PhotosThumbnailReauthenticate():
        _endPreview();
        _controller.requireReauthentication(open.generation);
      case _:
        break;
    }
  }

  /// Closes the preview, if one is open, at once: its route leaves and its bytes and decoded image
  /// go before the next frame, apart from the wait of a retryable failure. With [restoreFocus] the
  /// person lands on the opened tile, or on the results heading if it is gone. With [whenIdle],
  /// used while this screen is being disposed, the route leaves after the frame, and the loader's
  /// own disposal evicts what it holds.
  void _endPreview({bool restoreFocus = false, bool whenIdle = false}) {
    final open = _preview;
    if (open == null) return;
    _preview = null;
    if (whenIdle) {
      // The tree is being torn down, so the route leaves after this frame.
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (open.route.isActive) open.navigator.removeRoute(open.route);
      });
    } else {
      if (open.route.isActive) open.navigator.removeRoute(open.route);
      // Only a retryable failure's wait outlives the preview, and only until the generation ends.
      if (_previews.failureFor(open.item) is! PhotosThumbnailRetryable) {
        _previews.evict(open.item.id);
      }
    }
    if (restoreFocus) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focusOpenedTile(open.item.id);
      });
    }
  }

  /// Focus on the tile the preview was opened from, or on the results heading if it is gone.
  void _focusOpenedTile(String id) {
    if (!(ModalRoute.of(context)?.isCurrent ?? true)) return;
    FocusNode? tile;
    void visit(Element element) {
      if (tile != null) return;
      final widget = element.widget;
      if (widget is StubeMediaTile && widget.item.id == id) {
        late Element inner;
        void descend(Element e) {
          inner = e;
          if (e.widget is Container) return;
          e.visitChildren(descend);
        }

        element.visitChildren(descend);
        tile = Focus.of(inner);
        return;
      }
      element.visitChildren(visit);
    }

    (context as Element).visitChildren(visit);
    (tile ?? _resultsHeading).requestFocus();
  }

  /// The generation of the results the images belong to.
  var _imagesGeneration = 0;
  var _toldOfRefusal = false;

  /// An app that offers sign-in elsewhere is told of a refusal: this screen has no button to
  /// tell it with.
  void _tellOfRefusal() {
    final refused =
        _controller.refused ||
        _controller.phase == PhotosSearchPhase.reauthenticate;
    if (refused && !_toldOfRefusal && PhotosSignInElsewhere.of(context)) {
      scheduleMicrotask(widget.onReauthenticate);
    }
    _toldOfRefusal = refused;
  }

  /// Rebuilds, and drops every image of results that are gone.
  void _changed() {
    if (_controller.phase != PhotosSearchPhase.results &&
        _controller.phase != PhotosSearchPhase.loading) {
      _clearImages();
    }
    // Results that were replaced, such as by a typed query's answer, take their images with them.
    if (_controller.generation != _imagesGeneration) {
      _imagesGeneration = _controller.generation;
      _clearImages();
    }
    _syncAlbums();
    if (!mounted) return;
    _tellOfRefusal();
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      return;
    }
    setState(() {});
    _track();
  }

  /// Asks for the albums of the query the photos are asked for, and drops them with it.
  void _syncAlbums() {
    final albums = _albums;
    if (albums == null) return;
    final query = switch (_controller.phase) {
      PhotosSearchPhase.loading ||
      PhotosSearchPhase.results ||
      PhotosSearchPhase.noMatches =>
        _controller.pendingQuery ?? _controller.query,
      _ => '',
    };
    if (query.isEmpty || !_albumClient.canSearchAlbums) {
      albums.clear();
      _covers?.clear();
      return;
    }
    unawaited(albums.ask(query));
  }

  void _albumsChanged() {
    if (!mounted) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) setState(() {});
      });
      return;
    }
    setState(() {});
  }

  /// The covers of rows that are gone are dropped with them; a refused cover is the icon.
  ImageProvider? _coverOf(PhotosSearchAlbum row) {
    final covers = _covers;
    final id = row.coverAssetId;
    if (covers == null || id == null) return null;
    final item = PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id: id,
      kind: 'image',
      takenLocal: '',
      thumbV: '',
    );
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (mounted) covers.demand(item);
    });
    return covers.failureFor(item) == null ? covers.imageFor(item) : null;
  }

  /// The Albums group of the current query, or null when there is none to show.
  Widget? _albumsGroup() {
    final albums = _albums;
    if (albums == null || albums.rows.isEmpty) return null;
    return PhotosSearchAlbumsGroup(
      key: ValueKey(albums.query),
      rows: albums.rows,
      coverOf: _coverOf,
      onOpen: _openAlbum,
    );
  }

  /// Opens an album on a page of its own; Back returns here, to the same results.
  Future<void> _openAlbum(PhotosSearchAlbum row) async {
    final host = widget.albums;
    if (host == null || _albumRoute != null) return;
    final route = _albumRoute = host.albumRoute(row);
    final changed = await Navigator.of(context).push(route);
    if (identical(_albumRoute, route)) _albumRoute = null;
    if (changed == true && mounted) unawaited(_albums?.refresh());
  }

  /// An album page does not outlive the search it was opened from: a sign-out or another
  /// account removes the search, and with it the page.
  void _removeAlbumRoute() {
    final route = _albumRoute;
    _albumRoute = null;
    if (route == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (route.isActive) route.navigator?.removeRoute(route);
    });
  }

  /// [state] under the albums found, which scroll with it; just [state] without any.
  Widget _withAlbums(Widget state) {
    final group = _albumsGroup();
    if (group == null) return state;
    return CustomScrollView(
      slivers: <Widget>[
        SliverToBoxAdapter(child: group),
        SliverFillRemaining(hasScrollBody: false, child: state),
      ],
    );
  }

  _Availability get _availabilityNow {
    final snapshot = widget.snapshot();
    if (snapshot.identity != widget.identity) return _Availability.unavailable;
    return switch (snapshot.status) {
      DiscoveryStatus.pending => _Availability.checking,
      DiscoveryStatus.failed => _Availability.cannotConfirm,
      DiscoveryStatus.idle => _Availability.unavailable,
      DiscoveryStatus.succeeded =>
        !photosSearchSupported(snapshot, widget.identity)
            ? _Availability.unlisted
            : _gate.cannotConfirm
            ? _Availability.cannotConfirm
            : _Availability.ready,
    };
  }

  /// When a hold, or a failed round's Retry-After, ends: the gate's stored time, else the
  /// snapshot's `retryAt`; null for none.
  DateTime? get _heldUntil =>
      _gate.heldUntil ??
      (widget.snapshot().status == DiscoveryStatus.failed
          ? widget.snapshot().retryAt
          : null);

  /// What the body shows, for the focus rules.
  _StateKind get _kindNow {
    final availability = _availabilityNow;
    if (availability != _Availability.ready) {
      return switch (availability) {
        _Availability.checking => _StateKind.loading,
        _Availability.cannotConfirm => _StateKind.cannotConfirm,
        _ => _StateKind.disabled,
      };
    }
    return switch (_controller.phase) {
      PhotosSearchPhase.loading => _StateKind.loading,
      PhotosSearchPhase.results => _StateKind.results,
      PhotosSearchPhase.disabled => _StateKind.disabled,
      PhotosSearchPhase.idle => _StateKind.idle,
      _ => _StateKind.other,
    };
  }

  /// Moves focus once per change of state, to the one destination of that change.
  ///
  /// A pending round, a search or a bind that removes the control that had focus puts it on the
  /// loading heading; "cannot confirm" and the disabled state take it to their headings; a
  /// foreground recovery with a retained query takes it to the results heading.
  void _track() {
    final kind = _kindNow;
    final previous = _lastKind;
    if (kind == previous) return;
    _lastKind = kind;
    if (kind != _StateKind.loading && kind != _StateKind.results) {
      _focusResultsAfterRerun = false;
    }
    if (kind != _StateKind.loading) _dropLoadingFocus();
    switch (kind) {
      case _StateKind.loading:
        final fieldDisabled = _availabilityNow == _Availability.checking;
        // Only this return's own pending round consumes the intent; any other loading just
        // ends it.
        final intended = _loadingFocusIntent && fieldDisabled;
        _dropLoadingFocus();
        if (intended ||
            _bodyFocus.hasFocus ||
            (fieldDisabled && _fieldFocus.hasFocus)) {
          _focusLater(_loadingHeading, kind);
        }
      case _StateKind.cannotConfirm:
        _focusLater(_cannotConfirmHeading, kind);
      case _StateKind.disabled:
        _focusLater(_disabledHeading, kind);
      case _StateKind.results:
        if (_focusResultsAfterRerun) {
          _focusResultsAfterRerun = false;
          _focusLater(_resultsHeading, kind);
        }
      case _StateKind.idle || _StateKind.other:
        break;
    }
  }

  /// Focuses [node] after this frame, only if this instance is still in [kind] and nothing
  /// covers it; under a covering route (the reauthentication dialog) it waits for the route to
  /// go and is dropped if the state changed by then. Nothing is ever applied to another instance.
  void _focusLater(FocusNode node, _StateKind kind) {
    _deferredFocus = (node: node, kind: kind);
    SchedulerBinding.instance.addPostFrameCallback((_) => _applyFocus());
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  void _applyFocus() {
    final pending = _deferredFocus;
    if (pending == null || !mounted) return;
    if (_kindNow != pending.kind) {
      _deferredFocus = null;
      return;
    }
    if (!(ModalRoute.of(context)?.isCurrent ?? true)) return;
    _deferredFocus = null;
    if (pending.node.context?.mounted ?? false) pending.node.requestFocus();
  }

  void _editQuery() {
    if (_availabilityNow != _Availability.ready ||
        ModalRoute.isCurrentOf(context) == false) {
      return;
    }
    _deferredFocus = null;
    _field.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _field.text.length,
    );
    _fieldFocus.requestFocus();
  }

  /// The field changed: the controller sends the text after the pause, replacing what is in
  /// flight. Nothing typed on the way is kept.
  void _typed(String text) {
    if (_availabilityNow != _Availability.ready) return;
    _controller.typing(text);
  }

  void _submit(String text) {
    if (_availabilityNow != _Availability.ready) return;
    _dropLoadingFocus();
    final before = _controller.generation;
    _controller.submit(text);
    if (_controller.generation != before) _clearImages();
  }

  Future<void> _retryAvailability() async {
    if (_retryingAvailability) return;
    setState(() {
      _retryingAvailability = true;
      _retrySequence++;
    });
    try {
      await widget.onRetryAvailability();
    } finally {
      if (mounted) {
        setState(() => _retryingAvailability = false);
        // A Retry that recovers hands the person the field; it starts no search by itself.
        if (_availabilityNow == _Availability.ready) {
          _focusLater(_fieldFocus, _StateKind.idle);
        }
      }
    }
  }

  SearchWords get _says => SearchWords.of(context);

  @override
  Widget build(BuildContext context) {
    // A screen under a covering route (a reauthentication) waits; when the cover pops, this
    // build runs again and the one deferred move lands.
    if (_deferredFocus != null && (ModalRoute.isCurrentOf(context) ?? true)) {
      SchedulerBinding.instance.addPostFrameCallback((_) => _applyFocus());
    }
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final availability = _availabilityNow;
    final ready = availability == _Availability.ready;
    final screen = Scaffold(
      appBar: AppBar(title: Text(_says.title)),
      body: SafeArea(
        child: Column(
          children: <Widget>[
            Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: TextField(
                controller: _field,
                focusNode: _fieldFocus,
                autofocus: widget.focusQueryOnOpen && ready,
                enabled: ready,
                textInputAction: TextInputAction.search,
                onChanged: _typed,
                onSubmitted: _submit,
                decoration: InputDecoration(
                  labelText: _says.field,
                  border: const UnderlineInputBorder(),
                  prefixIcon: const StubeIcon('search'),
                  helperText: ready ? null : _whyDisabled(availability),
                ),
              ),
            ),
            Expanded(
              child: Focus(
                focusNode: _bodyFocus,
                child: Semantics(
                  container: true,
                  child: ready ? _body(context) : _unavailable(availability),
                ),
              ),
            ),
          ],
        ),
      ),
    );
    return photoFindShortcuts(
      onFind: ready ? _editQuery : null,
      autofocus: !widget.focusQueryOnOpen,
      child: screen,
    );
  }

  /// Why submit is off, in words, for the field's helper and its disabled semantics.
  String _whyDisabled(_Availability availability) => switch (availability) {
    _Availability.checking => _says.offWhileChecking,
    _Availability.cannotConfirm => _says.offUntilConfirmed,
    _Availability.unlisted => _says.offHere,
    _ => _says.offForNow,
  };

  /// "Try again after <time>", in the device's 12 or 24 hour preference, or null without a time.
  String? _tryAgainAfter(BuildContext context) {
    final until = photosSearchHeldUntilToShow(_heldUntil, _now());
    if (until == null) return null;
    final time = MaterialLocalizations.of(context).formatTimeOfDay(
      TimeOfDay.fromDateTime(until.toLocal()),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    return _says.tryAfter(time);
  }

  Widget _unavailable(_Availability availability) => switch (availability) {
    _Availability.checking => _Live(
      child: Focus(
        focusNode: _loadingHeading,
        skipTraversal: true,
        child: StubeLoading(label: _says.checking),
      ),
    ),
    _Availability.unlisted => _Live(
      child: Focus(
        focusNode: _disabledHeading,
        skipTraversal: true,
        child: StubeEmptyState(icon: 'search', title: _says.notAvailable),
      ),
    ),
    _Availability.unavailable => _Live(
      child: Focus(
        focusNode: _disabledHeading,
        skipTraversal: true,
        child: StubeEmptyState(icon: 'search', title: _says.notAvailable),
      ),
    ),
    _ => Builder(
      builder: (context) => _Live(
        key: ValueKey(('cannot-confirm', _retrySequence)),
        child: Focus(
          focusNode: _cannotConfirmHeading,
          skipTraversal: true,
          child: StubeEmptyState(
            icon: 'warning',
            title: _says.notChecked,
            description: _retryingAvailability
                ? _says.checkingAgain
                : _tryAgainAfter(context) ?? _says.sendsNothing,
            action: FilledButton.tonal(
              onPressed: _retryingAvailability ? null : _retryAvailability,
              child: Text(_says.retry),
            ),
          ),
        ),
      ),
    ),
  };

  Widget _body(BuildContext context) {
    final controller = _controller;
    return switch (controller.phase) {
      PhotosSearchPhase.idle => StubeEmptyState(
        icon: 'search',
        title: _says.start,
        description: _says.startMeaning,
      ),
      PhotosSearchPhase.loading => _withAlbums(
        _Live(
          child: Focus(
            focusNode: _loadingHeading,
            skipTraversal: true,
            child: StubeLoading(label: _says.searching),
          ),
        ),
      ),
      PhotosSearchPhase.noMatches => _withAlbums(
        _Live(
          child: _EmptyStatement(
            // Under three letters the server finds whole words only.
            shortQuery: controller.query.runes.length < 3,
            stillReading: controller.stillReading,
          ),
        ),
      ),
      PhotosSearchPhase.disabled => _Live(
        child: Focus(
          focusNode: _disabledHeading,
          skipTraversal: true,
          child: StubeEmptyState(
            title: LibraryWords.of(context).turnedOff,
            icon: 'lock',
            description: LibraryWords.of(context).turnedOffMeaning,
          ),
        ),
      ),
      PhotosSearchPhase.denied => StubeScrollWhenTall(
        child: _Live(
          child: StubeProblemView(
            problem: _problemOf(controller.failure!),
            words: _wordsOf(controller.failure!),
            now: _now,
          ),
        ),
      ),
      PhotosSearchPhase.reauthenticate => _Live(
        child: StubeEmptyState(
          icon: 'lock',
          title: PhotosSignInElsewhere.of(context)
              ? PhotosSignInElsewhere.whatHappened(context)
              : _says.signInAgain,
          description: _says.staysSignedIn,
          action: PhotosSignInElsewhere.of(context)
              ? null
              : FilledButton.tonal(
                  onPressed: widget.onReauthenticate,
                  child: Text(LibraryWords.of(context).signInAgain),
                ),
        ),
      ),
      PhotosSearchPhase.failed => StubeScrollWhenTall(
        child: _Live(child: _retryView(controller.failure!, controller.retry)),
      ),
      PhotosSearchPhase.results => _results(context),
    };
  }

  Widget _retryView(PhotosSearchFailure failure, VoidCallback retry) =>
      StubeProblemView(
        key: ObjectKey(failure),
        problem: _problemOf(failure),
        words: _wordsOf(failure),
        onRetry: failure.retryable ? retry : null,
        now: _now,
      );

  Widget _results(BuildContext context) {
    final controller = _controller;
    final generation = controller.generation;
    final hits = controller.hits;
    final byId = {for (final hit in hits) hit.assetId: hit};
    return ListenableBuilder(
      listenable: _thumbnails,
      builder: (context, _) {
        final items = <StubeMediaItem>[];
        for (final hit in hits) {
          final item = _bucketItem(hit);
          final failure = _thumbnails.failureFor(item);
          if (failure is PhotosThumbnailRemoved ||
              _previewRemoved.contains(hit.assetId)) {
            continue;
          }
          if (failure is PhotosThumbnailReauthenticate) {
            // Never while building; the person signs in again, nothing else is lost.
            SchedulerBinding.instance.addPostFrameCallback((_) {
              if (mounted) _controller.requireReauthentication(generation);
            });
          }
          items.add(
            StubeMediaItem(
              id: hit.assetId,
              caption: hit.title,
              thumb: _thumbnails.imageFor(item),
              video: _isVideo(hit),
              failed: failure is PhotosThumbnailRetryable,
            ),
          );
        }
        final updating = controller.pendingQuery != null;
        return Column(
          children: <Widget>[
            if (controller.refused)
              Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: Theme.of(context)
                      .extension<StubeTokens>()!
                      .space4,
                ),
                child: PhotosKeptNotice(
                  message: _says.signInAgain,
                  signIn: (
                    label: LibraryWords.of(context).signInAgain,
                    onPressed: widget.onReauthenticate,
                  ),
                  tryAgain: (
                    label: AlbumWords.of(context).tryAgain,
                    onPressed: controller.retry,
                  ),
                ),
              ),
            Padding(
              padding: EdgeInsets.symmetric(
                horizontal: Theme.of(context).extension<StubeTokens>()!.space4,
                vertical: Theme.of(context).extension<StubeTokens>()!.space2,
              ),
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: Focus(
                  focusNode: _resultsHeading,
                  skipTraversal: true,
                  // A live region: the heading is spoken when the results of a new text settle,
                  // once, not for every letter and without a number (a page is never a total).
                  child: Semantics(
                    header: true,
                    liveRegion: true,
                    child: Text(
                      _says.resultsFor(controller.query),
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                  ),
                ),
              ),
            ),
            if (controller.stillReading)
              Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: Theme.of(context)
                      .extension<StubeTokens>()!
                      .space4,
                ),
                child: Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: Text(
                    _says.stillReading,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              ),
            // The results are those of the previous text while the typed one loads.
            if (updating)
              LinearProgressIndicator(
                minHeight: 2,
                semanticsLabel: _says.updating,
              ),
            Expanded(
              child: NotificationListener<ScrollMetricsNotification>(
                onNotification: (notification) {
                  _maybeLoadMore(notification.metrics);
                  return false;
                },
                child: NotificationListener<ScrollNotification>(
                  onNotification: (notification) {
                    _maybeLoadMore(notification.metrics);
                    return false;
                  },
                  child: StubeMediaGrid(
                    header: _albumsGroup(),
                    sections: <StubeMediaSection>[
                      StubeMediaSection(title: '', items: items),
                    ],
                    focusableTiles: true,
                    canOpen: (item) => _canOpen(byId[item.id]),
                    onOpen: (item) {
                      final hit = byId[item.id];
                      if (hit == null ||
                          _previewRemoved.contains(hit.assetId)) {
                        return;
                      }
                      // A tile whose thumbnail failed asks for it again; a healthy one opens. A
                      // video plays either way: it doesn't need its thumbnail.
                      final failed = _thumbnails.failureFor(
                        _bucketItem(hit),
                      ) is PhotosThumbnailRetryable;
                      if (failed) _thumbnails.retry(_bucketItem(hit));
                      if (!failed || _isVideo(hit)) _openPreview(hit);
                    },
                    // A failed tile of an unknown type cannot open, so its retry is its own
                    // action; only a failure that can pass has one.
                    onRetry: (item) {
                      final hit = byId[item.id];
                      if (hit == null ||
                          _previewRemoved.contains(hit.assetId)) {
                        return;
                      }
                      _thumbnails.retry(_bucketItem(hit));
                    },
                    onItemShown: (item) {
                      // The tile was built for these results; a callback that outlives them
                      // asks for nothing.
                      final hit = byId[item.id];
                      if (hit == null ||
                          _previewRemoved.contains(hit.assetId) ||
                          !mounted ||
                          generation != _controller.generation) {
                        return;
                      }
                      _thumbnails.demand(_bucketItem(hit));
                    },
                  ),
                ),
              ),
            ),
            if (controller.loadingMore) StubeLoading(label: _says.loadingMore),
            if (controller.pageFailure case final failure?)
              _retryView(failure, controller.retry),
            if (controller.invalidCursor)
              Padding(
                padding: EdgeInsets.all(
                  Theme.of(context).extension<StubeTokens>()!.space2,
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    StubeMessageBlock.info(message: _says.noMore),
                    TextButton(
                      onPressed: _editQuery,
                      child: Text(_says.newSearch),
                    ),
                  ],
                ),
              ),
          ],
        );
      },
    );
  }

  void _maybeLoadMore(ScrollMetrics metrics) {
    if (metrics.extentAfter < _pagingDistance) {
      // Never while building: the controller's notification rebuilds this screen.
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) _controller.loadMore();
      });
    }
  }

  /// How far from the end, in logical pixels, the next page is asked for.
  static const _pagingDistance = 600.0;

  /// The loader keys by asset and thumbnail version; a hit has no version.
  static PhotosTimelineBucketItem _bucketItem(PhotosSearchHit hit) =>
      PhotosTimelineBucketItem(
        archived: false,
        favourite: false,
        hasMotion: false,
        id: hit.assetId,
        kind: _isVideo(hit) ? 'video' : 'image',
        takenLocal: '',
        thumbV: '',
      );

  bool _canOpen(PhotosSearchHit? hit) =>
      _isImage(hit) || (hit != null && _isVideo(hit) && widget.session != null);

  static bool _isImage(PhotosSearchHit? hit) =>
      hit?.mime?.toLowerCase().startsWith('image/') ?? false;

  static bool _isVideo(PhotosSearchHit hit) =>
      hit.mime?.toLowerCase().startsWith('video/') ?? false;

  /// What the screen says itself where the server reported no problem.
  ({String title, String? detail})? _wordsOf(PhotosSearchFailure failure) =>
      failure.cause is StubeProblem
      ? null
      : (
          title: failure.kind == PhotosSearchFailureKind.unavailable
              ? _says.unavailable
              : _says.failed,
          detail: null,
        );

  /// The server's problem for the failure, or a stand-in for a transport or decoding failure,
  /// with its Retry-After clamped so no wait outlives [photosSearchRetryAfterCap].
  static StubeProblem _problemOf(PhotosSearchFailure failure) {
    final cause = failure.cause;
    final problem = cause is StubeProblem
        ? cause
        : StubeProblem(
            type: failure.kind == PhotosSearchFailureKind.unavailable
                ? 'urn:stube:problem:unavailable'
                : 'about:blank',
            title: failure.kind == PhotosSearchFailureKind.unavailable
                ? 'Search is unavailable'
                : 'Something went wrong',
            status: failure.kind == PhotosSearchFailureKind.unavailable
                ? 503
                : 500,
          );
    return StubeProblem(
      type: problem.type,
      title: problem.title,
      status: problem.status,
      detail: problem.detail,
      extensions: problem.extensions,
      retryAfter: clampRetryAfter(failure.retryAfter ?? problem.retryAfter),
    );
  }
}

enum _Availability { ready, checking, cannotConfirm, unlisted, unavailable }

/// The kinds of state the body shows, for focus and announcements.
enum _StateKind { idle, loading, results, cannotConfirm, disabled, other }

/// Announces what it shows once it appears.
class _Live extends StatelessWidget {
  const _Live({required this.child, super.key});

  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Semantics(liveRegion: true, container: true, child: child);
}

class _EmptyStatement extends StatelessWidget {
  const _EmptyStatement({required this.shortQuery, required this.stillReading});

  /// Whether the query is too short for the server to match the start of a word.
  final bool shortQuery;

  /// Whether the photos are still being read, the likeliest reason for finding none.
  final bool stillReading;

  @override
  Widget build(BuildContext context) {
    final says = SearchWords.of(context);
    return StubeEmptyState(
      icon: 'search',
      title: says.empty,
      description: stillReading
          ? says.stillReading
          : shortQuery
          ? says.shortQuery
          : says.emptyHint,
    );
  }
}

/// Handles Find within the active photo surface without a global key listener.
Widget photoFindShortcuts({
  required VoidCallback? onFind,
  required Widget child,
  bool autofocus = true,
}) {
  return CallbackShortcuts(
    bindings: {
      if (onFind != null) ...{
        const SingleActivator(
          LogicalKeyboardKey.keyF,
          control: true,
          includeRepeats: false,
        ): onFind,
        const SingleActivator(
          LogicalKeyboardKey.keyF,
          meta: true,
          includeRepeats: false,
        ): onFind,
      },
    },
    // Receive shortcuts before the first tap without opening the keyboard.
    child: Focus(
      autofocus: autofocus,
      skipTraversal: true,
      includeSemantics: false,
      child: child,
    ),
  );
}
