import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_area_page.dart';
import 'photos_kept_notice.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_map_cluster.dart';
import 'photos_map_view.dart';
import 'photos_send_copy.dart';
import 'photos_world.dart';
import 'photos_world_painter.dart';
import 'texts/album_words.dart';
import 'texts/map_words.dart';

/// Where the photos of the library were taken, on a map of the world.
class PhotosMapPage extends StatefulWidget {
  /// Creates the page.
  const PhotosMapPage({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.onSignInAgain,
    this.copies,
    this.now,
    super.key,
  });

  /// The account that looks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Asks the person to sign in again; null where the app cannot.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos; null where the app cannot.
  final PhotosSendCopyService? copies;

  /// Where the page reads the time.
  final DateTime Function()? now;

  @override
  State<PhotosMapPage> createState() => _PhotosMapPageState();
}

class _PhotosMapPageState extends State<PhotosMapPage>
    with SingleTickerProviderStateMixin {
  /// A cluster whose photos lie closer together than this at the closest zoom is not split.
  static const _together = 160.0;

  /// How long the map rests before its photos are read.
  static const _rest = Duration(milliseconds: 250);

  PhotosWorld? _world;

  /// What the map shows; null while nobody knows where the photos are.
  PhotosMapView? _view;
  Size _size = Size.zero;
  List<PhotosMapCluster>? _clusters;
  Object? _failure;

  /// The clusters on the screen are those of an earlier view.
  bool _stale = false;
  int _reads = 0;

  /// What the clusters on the screen answer.
  ({String bbox, int zoom})? _answered;
  Timer? _soon;
  Route<void>? _areaRoute;

  PhotosWorldNames? _names;

  /// The view that the map is on its way from and to.
  (PhotosMapView, PhotosMapView)? _way;
  late final AnimationController _moving;

  /// How far apart the fingers were in the last frame, as a share of where they began.
  double _spread = 1;

  bool get _current => mounted && widget.isCurrent();

  late final _client = PhotosMapClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  late final _pictures = OwnerAlbumContentsClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    // Nobody asked for a picture, so it never ends the session.
    onAuthenticationFailure: (_) async {},
  );

  late final _covers = PhotosLibraryThumbnailLoader(
    accountKey: widget.session.record.accountId,
    fetch:
        ({
          required assetId,
          required thumbV,
          required transfer,
          required canSendRequest,
        }) => _pictures.getAssetThumbnail(
          assetId: assetId,
          variant: 'thumb',
          version: thumbV,
          transfer: transfer,
          canSendRequest: canSendRequest,
        ),
    now: widget.now,
  );

  @override
  void initState() {
    super.initState();
    _moving = AnimationController(vsync: this)..addListener(_onTheWay);
    unawaited(_start());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final theme = Theme.of(context);
    final style = theme.textTheme.bodySmall!.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final halo = theme.colorScheme.surfaceContainerLowest;
    final scaler = MediaQuery.textScalerOf(context);
    final names = _names;
    if (names?.style == style &&
        names?.halo == halo &&
        names?.scaler == scaler) {
      return;
    }
    names?.dispose();
    _names = PhotosWorldNames(style: style, halo: halo, scaler: scaler);
  }

  @override
  void dispose() {
    _soon?.cancel();
    _moving.dispose();
    _covers.dispose();
    _names?.dispose();
    if (_areaRoute case final route?) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
    super.dispose();
  }

  /// Starts with the whole world, where the most photos were taken in its middle.
  Future<void> _start() async {
    final mine = ++_reads;
    setState(() => _failure = null);
    try {
      final (world, all) = await (
        _readWorld(),
        _client.clusters(bbox: '-180,-90,180,90', zoom: 0),
      ).wait;
      if (!_current || mine != _reads) return;
      setState(() {
        _world = world;
        _clusters = all;
        // These are for the whole world, and the view may be a closer one.
        _answered = null;
        if (all.firstOrNull case final most?) {
          _view ??= PhotosMapView(
            photosMapSpot(most.longitude, most.latitude),
            0,
          );
        }
      });
      _readSoon();
    } on ParallelWaitError<Object?, (AsyncError?, AsyncError?)> catch (error) {
      if (!_current || mine != _reads) return;
      final (world, clusters) = error.errors;
      setState(() => _failure = (clusters ?? world)!.error);
    }
  }

  Future<PhotosWorld> _readWorld() async =>
      _world ?? await PhotosWorld.read(await _client.basemap());

  /// Reads the clusters of the view once the map rests.
  void _readSoon() {
    _soon?.cancel();
    _soon = Timer(_answered == null ? Duration.zero : _rest, _read);
  }

  Future<void> _read({bool again = false}) async {
    final view = _view;
    if (view == null || _size.isEmpty || !_current) return;
    final asked = view.settledIn(_size).question(_size);
    // An answer still on its way is for a view that was left.
    final mine = ++_reads;
    if (asked == _answered && !again) return;
    try {
      final now = await _client.clusters(bbox: asked.bbox, zoom: asked.zoom);
      if (!_current || mine != _reads) return;
      setState(() {
        _clusters = now;
        _answered = asked;
        _stale = false;
      });
    } on Object catch (error) {
      if (!_current || mine != _reads) return;
      setState(() {
        if (error is StubeProblem && error.status == 401) {
          _failure = error;
        } else {
          _stale = true;
        }
      });
    }
  }

  void _show(PhotosMapView view) {
    setState(() => _view = view);
    _readSoon();
  }

  /// Takes a view at once, in place of one that the map was on its way to.
  void _take(PhotosMapView view) {
    _moving.stop();
    _show(view);
  }

  void _onTheWay() {
    if (_way case (final from, final to)?) {
      final motion = Theme.of(context).extension<StubeTokens>()!.motion;
      _show(
        from
            .toward(to, motion.standard.transform(_moving.value))
            .settledIn(_size),
      );
    }
  }

  /// Goes to another view, in a moment unless the person wants less motion.
  void _go(PhotosMapView to) {
    final from = _view;
    if (from == null || MediaQuery.disableAnimationsOf(context)) {
      return _take(to);
    }
    _way = (from.settledIn(_size), to);
    final motion = Theme.of(context).extension<StubeTokens>()!.motion;
    _moving
      ..duration = motion.slow
      ..forward(from: 0);
  }

  void _zoom(double steps) {
    if (_view case final view?) {
      _go(view.settledIn(_size).zoomed(steps, _size));
    }
  }

  void _dragged(ScaleUpdateDetails details) {
    final view = _view;
    if (view == null) return;
    final step = math.log(details.scale / _spread) / math.ln2;
    _spread = details.scale;
    _take(
      view
          .settledIn(_size)
          .moved(details.focalPointDelta, _size)
          .zoomed(
            step.isFinite ? step : 0,
            _size,
            focus: details.localFocalPoint - _size.center(Offset.zero),
          ),
    );
  }

  void _wheel(PointerSignalEvent event) {
    final view = _view;
    if (event is! PointerScrollEvent || view == null) return;
    GestureBinding.instance.pointerSignalResolver.register(
      event,
      (_) => _take(
        view
            .settledIn(_size)
            .zoomed(
              (event.scrollDelta.dy * -0.003).clamp(-1, 1),
              _size,
              focus: event.localPosition - _size.center(Offset.zero),
            ),
      ),
    );
  }

  void _choose(PhotosMapCluster cluster) {
    final area = PhotosMapArea.tryParse(cluster.area);
    final view = _view?.settledIn(_size);
    if (view == null || area == null) return;
    final to = PhotosMapView.fitting(area, _size);
    if (cluster.count == 1 ||
        area.closestExtent < _together ||
        to.zoom <= view.zoom + 0.1) {
      unawaited(_open(cluster));
    } else {
      _go(to);
    }
  }

  Future<void> _open(PhotosMapCluster cluster) async {
    if (_areaRoute != null || !_current) return;
    final route = _areaRoute = MaterialPageRoute<void>(
      builder: (_) => PhotosAreaPage(
        cluster: cluster,
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        copies: widget.copies,
        now: widget.now,
      ),
    );
    await Navigator.of(context).push(route);
    _areaRoute = null;
    // Photos can have been hidden or deleted there.
    if (mounted) unawaited(_read(again: true));
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) => Scaffold(
    appBar: StubePageBar(
      title: MapWords.of(context).title,
      backLabel: AlbumWords.of(context).backToAlbums,
      autofocusBack: true,
      onBack: () => Navigator.pop(context),
    ),
    body: _content(MapWords.of(context)),
  );

  Widget _content(MapWords says) {
    final world = _world;
    final clusters = _clusters;
    return switch (_failure) {
      StubeProblem(status: 401) when widget.onSignInAgain != null =>
        PhotosViewerRefusal(
          onSignIn: () => unawaited(widget.onSignInAgain!(widget.session)),
          onTryAgain: _start,
        ),
      final StubeProblem problem => StubeScrollWhenTall(
        child: StubeProblemView(
          problem: problem,
          unanswered: says.failed,
          onRetry: _start,
          now: widget.now ?? DateTime.now,
        ),
      ),
      final _? => StubeEmptyState(
        icon: 'error',
        title: says.failed,
        action: OutlinedButton(onPressed: _start, child: Text(says.tryAgain)),
      ),
      null when world == null || clusters == null => Center(
        child: StubeLoading(label: says.loading),
      ),
      null when _view == null => StubeEmptyState(
        icon: 'map',
        title: says.none,
        description: says.noneMeaning,
      ),
      null => LayoutBuilder(
        builder: (context, constraints) {
          final size = constraints.biggest;
          if (size != _size) {
            _size = size;
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (mounted) _readSoon();
            });
          }
          return _map(context, world!, clusters!, _view!.settledIn(size));
        },
      ),
    };
  }

  Widget _map(
    BuildContext context,
    PhotosWorld world,
    List<PhotosMapCluster> clusters,
    PhotosMapView view,
  ) {
    final says = MapWords.of(context);
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final scheme = theme.colorScheme;
    final shown = (Offset.zero & _size).inflate(tokens.space12);
    final marks = [
      for (final cluster in clusters)
        if (view.onScreen(
              photosMapSpot(cluster.longitude, cluster.latitude),
              _size,
            )
            case final at when shown.contains(at))
          (cluster: cluster, at: at),
    ];
    return Stack(
      fit: StackFit.expand,
      children: [
        Listener(
          onPointerSignal: _wheel,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onScaleStart: (_) => _spread = 1,
            onScaleUpdate: _dragged,
            child: ClipRect(
              child: Semantics(
                container: true,
                explicitChildNodes: true,
                label: says.map,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    RepaintBoundary(
                      child: CustomPaint(
                        painter: PhotosWorldPainter(
                          world: world,
                          view: view,
                          names: _names!,
                          german:
                              StubeTranslated.languageOf(context) !=
                              StubeLanguage.english,
                          taken: [
                            for (final mark in marks)
                              PhotosMapClusterMark.boxAt(mark.at, tokens),
                          ],
                          sea: scheme.surfaceContainerLow,
                          land: scheme.surfaceContainerLowest,
                          line: scheme.outline,
                        ),
                      ),
                    ),
                    // The biggest comes first, and lies on top.
                    for (final (:cluster, :at) in marks.reversed)
                      Positioned.fromRect(
                        key: ValueKey(cluster.cover.id),
                        rect: PhotosMapClusterMark.boxAt(at, tokens),
                        child: PhotosMapClusterMark(
                          cluster: cluster,
                          covers: _covers,
                          onTap: () => _choose(cluster),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
        SafeArea(
          top: false,
          child: Stack(
            children: [
              if (_stale)
                Align(
                  alignment: AlignmentDirectional.topStart,
                  child: Padding(
                    padding: EdgeInsetsDirectional.only(
                      start: tokens.space3,
                      top: tokens.space3,
                      end: tokens.space3 * 2 + tokens.touchTarget,
                    ),
                    child: _plate(
                      scheme,
                      tokens,
                      Padding(
                        padding: EdgeInsets.all(tokens.space3),
                        child: PhotosKeptNotice(
                          message: says.stale,
                          isError: true,
                          tryAgain: (
                            label: says.tryAgain,
                            onPressed: () => unawaited(_read(again: true)),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              Align(
                alignment: AlignmentDirectional.topEnd,
                child: Padding(
                  padding: EdgeInsets.all(tokens.space3),
                  child: _plate(scheme, tokens, _controls(says, view)),
                ),
              ),
              Align(
                alignment: AlignmentDirectional.bottomEnd,
                child: IgnorePointer(
                  child: ColoredBox(
                    color: scheme.surfaceContainerLowest,
                    child: Padding(
                      padding: EdgeInsets.symmetric(
                        horizontal: tokens.space2,
                        vertical: tokens.space1,
                      ),
                      child: Text(
                        says.credit,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  /// Something that lies on the map.
  Widget _plate(ColorScheme scheme, StubeTokens tokens, Widget child) =>
      Material(
        color: scheme.surfaceContainerLowest,
        shape: RoundedRectangleBorder(
          side: BorderSide(color: scheme.outline),
          borderRadius: BorderRadius.circular(tokens.radiusMd),
        ),
        clipBehavior: Clip.antiAlias,
        child: child,
      );

  Widget _controls(MapWords says, PhotosMapView view) {
    final whole = view.zoom <= PhotosMapView.leastZoom(_size);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          tooltip: says.zoomIn,
          icon: const StubeIcon('plus'),
          onPressed: view.zoom >= PhotosMapView.maxZoom ? null : () => _zoom(1),
        ),
        IconButton(
          tooltip: says.zoomOut,
          icon: const StubeIcon('minimize'),
          onPressed: whole ? null : () => _zoom(-1),
        ),
        IconButton(
          tooltip: says.world,
          icon: const StubeIcon('map'),
          onPressed: whole ? null : () => _zoom(-PhotosMapView.maxZoom),
        ),
      ],
    );
  }
}
