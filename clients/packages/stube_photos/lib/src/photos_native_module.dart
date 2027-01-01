import 'dart:async';
import 'dart:math' show max;

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart';
import 'package:stube_ui/stube_ui.dart';

import 'owner_albums_section.dart';
import 'photos_library_go_to_month.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_read_signal.dart';
import 'photos_library_screen.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_library_visibility.dart';
import 'photos_linked_person.dart';
import 'photos_linked_photo.dart';
import 'photos_new_albums.dart';
import 'photos_new_mark.dart';
import 'photos_open_page.dart';
import 'photos_row_as_bar.dart';
import 'photos_search_albums_host.dart';
import 'photos_search_gate.dart';
import 'photos_search_offer.dart';
import 'photos_search_screen.dart';
import 'photos_send_copy.dart';
import 'texts/album_words.dart';
import 'texts/library_words.dart';

/// The Photos module as a native module for the General app (mobile-apps task 21.2a).
///
/// One instance is built for one account session and the household that session was bound to.
/// [build] shows the household's [PhotosLibraryScreen] only for a context that names that account
/// and household and has not ended; every read goes through [session] and stops being current the
/// moment the context ends or the session's household changes, so a late answer shows nothing.
final class PhotosNativeModule implements NativeModule {
  /// Creates the module for [session], reading through [httpClient].
  ///
  /// [onSignInAgain] is told when a read is refused or the sign-in ended; the host then offers
  /// to sign in, and what is shown stays.
  PhotosNativeModule({
    required this.session,
    required this.httpClient,
    this.onSignInAgain,
    this.openSourceFile,
    this.sendCopy,
    this.discovery,
  }) : householdId = session.tokens.household;

  /// The account whose library is shown.
  final AccountSession session;

  /// The household the session was bound to when the module was made, or null for a token that
  /// names none; such a module shows nothing.
  final String? householdId;

  /// The transport every read uses.
  final http.Client httpClient;

  /// Told when the person has to sign in again to read.
  final VoidCallback? onSignInAgain;

  /// Enables the shared viewer's copy actions when supplied by the app.
  final PhotosSendCopyService? sendCopy;

  /// Opens a source file while the requesting panel is current, when hosted in Hub.
  final SourceFileOpener? openSourceFile;

  /// Availability coordinator dedicated to this mount. Without one Search stays hidden.
  final DiscoveryAvailability? discovery;

  @override
  String get id => 'photos';

  @override
  String get contract => '^1';

  @override
  Widget build(BuildContext context, NativeModuleContext ctx) =>
      _PhotosLibraryHost(key: ValueKey(ctx), module: this, ctx: ctx);

  bool _belongsTo(NativeModuleContext ctx) =>
      householdId != null &&
      ctx.module.id == id &&
      ctx.session.accountId == session.record.accountId &&
      ctx.session.householdId == householdId &&
      session.tokens.household == householdId;
}

class _PhotosLibraryHost extends StatefulWidget {
  const _PhotosLibraryHost({
    required this.module,
    required this.ctx,
    super.key,
  });

  final PhotosNativeModule module;
  final NativeModuleContext ctx;

  @override
  State<_PhotosLibraryHost> createState() => _PhotosLibraryHostState();
}

class _PhotosLibraryHostState extends State<_PhotosLibraryHost>
    with WidgetsBindingObserver {
  var _ended = false;

  /// True once a context that was already over when it arrived has had its say, so the library
  /// never starts a read for it.
  var _armed = false;
  var _generation = 0;

  PhotosNativeModule get _module => widget.module;

  AccountSession get _session => _module.session;

  bool get _live =>
      mounted &&
      !_ended &&
      _module._belongsTo(widget.ctx) &&
      _session.tokens.household == _module.householdId;

  /// Whether a read may still say that it was refused. An ended sign-in names no household any
  /// more, and still has to be reported.
  bool get _reports =>
      mounted &&
      !_ended &&
      (_live || _session.tokens.serverConfirmedRevocation);

  Future<void> _refused([AccountSession? _]) async {
    if (_reports) _module.onSignInAgain?.call();
  }

  /// [_refused] for a view that keeps what it shows only when it can offer to sign in.
  Future<void> Function(AccountSession session)? get _signInAgain =>
      _module.onSignInAgain == null ? null : _refused;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _read.addListener(_bindSearch);
    _routes = widget.ctx.routeChanges.listen(_openRoute);
    unawaited(
      widget.ctx.disposed.then((_) {
        _ended = true;
        if (mounted) _endLibraryRoutes();
        if (mounted) setState(() {});
      }),
    );
    scheduleMicrotask(() {
      if (!mounted || _ended) return;
      setState(() => _armed = true);
      if (_live && _module._belongsTo(widget.ctx)) {
        _newAlbums =
            PhotosNewAlbums(
                session: _session,
                httpClient: _module.httpClient,
                isCurrent: () => _live,
              )
              ..addListener(_reportNewAlbums)
              ..start();
      }
      _openRoute(widget.ctx.route);
    });
  }

  /// Shows the albums, or the album, photo or person, a link names; any other path leaves the Library as it is.
  void _openRoute(ModuleRoute route) {
    const album = '/album/';
    const asset = '/asset/';
    const person = '/person/';
    final path = route.path;
    final isAlbum = path.startsWith(album);
    final isAlbums = path == _albumsPath;
    final isPerson = path.startsWith(person);
    if (!_armed ||
        !_live ||
        !(isAlbum || isAlbums || isPerson || path.startsWith(asset))) {
      return;
    }
    final open = _route;
    _route = null;
    if (open != null && open.isActive) open.navigator?.removeRoute(open);
    unawaited(
      isAlbums
          ? _openAlbums()
          : isAlbum
          ? _openAlbums(path.substring(album.length))
          : isPerson
          ? _openPerson(path.substring(person.length))
          : _openPhoto(path.substring(asset.length)),
    );
  }

  OwnerAlbumContentsClient _previewClient({
    required AccountSession session,
    required bool Function() isCurrent,
  }) => OwnerAlbumContentsClient(
    session: session,
    httpClient: _module.httpClient,
    isCurrent: () => _reports && isCurrent(),
    onAuthenticationFailure: (_) async {},
    endSessionOnAuthenticationFailure: false,
    onReauthenticationRequired: _refused,
  );

  Future<void> _openPhoto(String assetId) async {
    final session = _session;
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      builder: (_) => PhotosOpenPage(
        pages: _pages,
        path: '/asset/$assetId',
        child: PhotosLinkedPhoto(
          assetId: assetId,
          session: session,
          isSessionActive: (account) =>
              _live && identical(account, session) && identical(_route, route),
          createClient: _previewClient,
          onReauthenticationRequired: () => unawaited(_refused()),
          onSignInAgain: _signInAgain == null
              ? null
              : () => unawaited(_refused()),
          openSourceFile: _module.openSourceFile,
          sendCopy: _module.sendCopy,
        ),
      ),
    );
    _route = route;
    await Navigator.of(context).push(route);
    if (identical(_route, route)) _route = null;
  }

  Future<void> _openPerson(String id) async {
    final session = _session;
    late final Route<void> route;
    route = MaterialPageRoute<void>(
      builder: (_) => PhotosOpenPage(
        pages: _pages,
        path: '/person/$id',
        child: PhotosLinkedPerson(
          id: id,
          session: session,
          httpClient: _module.httpClient,
          isCurrent: () => _live && identical(_route, route),
          onAuthenticationFailure: _refused,
          onSignInAgain: _signInAgain,
          copies: _albumCopies,
        ),
      ),
    );
    _route = route;
    await Navigator.of(context).push(route);
    if (identical(_route, route)) _route = null;
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) {
    final says = LibraryWords.of(context);
    if (_ended || !_armed) return const SizedBox.shrink();
    if (!_module._belongsTo(widget.ctx)) {
      return StubeEmptyState(
        title: says.notOpened,
        icon: 'error',
        description: says.notOpenedWhy,
      );
    }
    final session = _session;
    final client = PhotosLibraryClient(
      session: session,
      httpClient: _module.httpClient,
      isCurrent: () => _reports,
      refreshGeneration: () => _generation,
      onReauthenticationRequired: _refused,
    );
    final library = PhotosLibraryScreen(
      pages: _pages,
      readSucceeded: _read,
      openSourceFile: _module.openSourceFile,
      sendCopy: _module.sendCopy,
      session: session,
      createLoader: (active) => PhotosLibraryMonthLoader(
        readBuckets: client.listTimelineBuckets,
        readMonth: (key) => client.getTimelineBucket(key: key),
        isSessionCurrent: () => identical(active, session) && _live,
        refreshGeneration: () => _generation,
      ),
      isSessionActive: (active) => identical(active, session) && _live,
      createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
        accountKey: active.record.accountId,
        fetch:
            ({
              required assetId,
              required thumbV,
              required transfer,
              required canSendRequest,
            }) => client.getAssetThumbnail(
              assetId: assetId,
              thumbV: thumbV,
              transfer: transfer,
              canSendRequest: canSendRequest,
            ),
      ),
      createPreviewClient: _previewClient,
      onRefreshStarted: () => _generation++,
      onDestinationVisibilityChanged: (visible) {
        if (!visible) _generation++;
      },
      onReauthenticate: _module.onSignInAgain,
      keepsContent: _module.onSignInAgain != null,
    );
    final offer = _offer;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final host = PhotosRowAsBar.maybeOf(context);
    final asBar = (host?.replacesBar ?? false) ? host : null;
    _claimBar(asBar != null);
    _frame = context.dependOnInheritedWidgetOfExactType<StubeSelectionHost>();
    return ListenableBuilder(
      listenable: offer ?? _read,
      child: library,
      builder: (_, child) {
        final shown = offer?.value == true;
        return photoFindShortcuts(
          onFind: shown ? () => unawaited(_openSearch(focusQuery: true)) : null,
          child: StubeSelectionHost(
            changed: _selectionChanged,
            child: Column(
              children: [
                // As the bar of the tab, the row gives way to that of a selection.
                if (asBar != null && _selections > 0)
                  const SizedBox.shrink()
                else
                  SafeArea(
                    top: asBar != null,
                    bottom: false,
                    left: false,
                    right: false,
                    child: ConstrainedBox(
                      constraints: BoxConstraints(
                        minHeight: asBar == null ? 0 : kToolbarHeight,
                      ),
                      child: LayoutBuilder(
                        builder: (context, row) => Row(
                          children: [
                            Expanded(
                              child: Padding(
                                padding: EdgeInsetsDirectional.only(
                                  start: tokens.space5,
                                ),
                                child: _OpenMonth(_monthTitle),
                              ),
                            ),
                            ConstrainedBox(
                              // The icons keep their size; at large text the word gives way.
                              constraints: BoxConstraints(
                                maxWidth: max(
                                  0,
                                  row.maxWidth -
                                      kMinInteractiveDimension *
                                          (2 + (asBar?.actions.length ?? 0)),
                                ),
                              ),
                              child: TextButton(
                                onPressed: _openAlbums,
                                child: ListenableBuilder(
                                  listenable:
                                      _newAlbums ??
                                      const AlwaysStoppedAnimation(0),
                                  builder: (context, _) => FittedBox(
                                    fit: BoxFit.scaleDown,
                                    child: Row(
                                      mainAxisSize: MainAxisSize.min,
                                      children: [
                                        Text(says.albums),
                                        PhotosNewCount(_newAlbums?.value ?? 0),
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                            ),
                            PhotosLibraryGoToMonthAction(title: _monthTitle),
                            if (shown)
                              IconButton(
                                tooltip: says.search,
                                icon: const StubeIcon('search'),
                                onPressed: _openSearch,
                              ),
                            ...?asBar?.actions,
                          ],
                        ),
                      ),
                    ),
                  ),
                Expanded(
                  // The row above has already kept clear of the status bar.
                  child: MediaQuery.removePadding(
                    context: context,
                    removeTop: asBar != null && _selections == 0,
                    child: PhotosLibraryMonthTitle(
                      title: _monthTitle,
                      child: child!,
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }

  /// The frame around the tab, which hears of a selection too.
  StubeSelectionHost? _frame;
  var _selections = 0;

  void _selectionChanged(int change) {
    _frame?.changed(change);
    if (mounted) setState(() => _selections += change);
  }

  var _claimsBar = false;

  /// Tells the host that the row above the Library is, or no longer is, the bar of this tab.
  void _claimBar(bool claim) {
    if (claim == _claimsBar) return;
    _claimsBar = claim;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) StubePageBarNotification(covers: claim).dispatch(context);
    });
  }

  final _read = PhotosLibraryReadSignal();
  final _monthTitle = PhotosLibraryMonthName();
  final _gate = PhotosSearchGate();
  final _started = StreamController<void>.broadcast(sync: true);
  final _confirmed = StreamController<void>.broadcast();
  PhotosSearchOffer? _offer;

  /// Tells the host the count too, for its own way into Photos.
  void _reportNewAlbums() => widget.ctx.window.setBadge(_newAlbums?.value);

  /// The counts for the Albums button and switches.
  PhotosNewAlbums? _newAlbums;
  Route<void>? _route;

  /// Tells the app which album or photo is open.
  late final _pages = PhotosOpenPages((path) {
    if (!_ended) widget.ctx.navigate(path);
  });
  late final StreamSubscription<ModuleRoute> _routes;
  late final _identity = DiscoveryIdentity(
    origin: _session.server.origin,
    accountKey: _session.record.accountKey,
  );

  void _bindSearch() {
    final discovery = _module.discovery;
    if (!_live || !_read.value || discovery == null || _offer != null) return;
    _offer = PhotosSearchOffer(
      identity: _identity,
      snapshot: () => discovery.snapshot,
      snapshots: discovery.snapshots,
      libraryRead: _read,
    );
    setState(() {});
    unawaited(discovery.bind(_identity, trigger: DiscoveryTrigger.launch));
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && _live && _offer != null) {
      _started.add(null);
      unawaited(_refresh(DiscoveryTrigger.foreground));
    }
  }

  Future<void> _refresh(DiscoveryTrigger reason) async {
    final discovery = _module.discovery!;
    final trigger = _gate.begin();
    final result = await discovery.refresh(reason);
    if (!_live) return;
    final outcome = _gate.apply(
      trigger,
      result,
      listed: photosSearchSupported(discovery.snapshot, _identity),
    );
    if (reason == DiscoveryTrigger.foreground &&
        outcome == PhotosSearchGateOutcome.recovered) {
      _confirmed.add(null);
    }
  }

  // Hosts without archive saving retain their existing album actions.
  PhotosSendCopyService? get _albumCopies =>
      _module.sendCopy?.archiveDialog == null ? null : _module.sendCopy;

  DateTime? _albumRetryAfter;

  static const _albumsPath = '/albums';

  Future<void> _openAlbums([String? albumId]) async {
    if (!_live || _route != null) return;
    final session = _session;
    late final Route<void> route;
    bool active(AccountSession account) =>
        _live &&
        identical(account, session) &&
        identical(_route, route) &&
        route.isActive;
    route = MaterialPageRoute<void>(
      builder: (context) => StubeTranslated(
        child: PhotosOpenPage(
          pages: _pages,
          path: _albumsPath,
          child: _AlbumsRoute(
            child: OwnerAlbumsSection(
              copies: _albumCopies,
              fillsPage: true,
              openAlbumId: albumId,
              pages: _pages,
              newAlbums: _newAlbums,
              reviewSuggestions: switch (Theme.of(context).platform) {
                TargetPlatform.iOS || TargetPlatform.macOS => true,
                _ => false,
              },
              session: session,
              httpClient: _module.httpClient,
              isSessionActive: active,
              onAuthenticationFailure: (account) async {
                if (active(account)) await _refused();
              },
              onReauthenticate: _module.onSignInAgain,
              onSignInAgain: _signInAgain,
              retryDeadline: (_) => _albumRetryAfter,
              onRetryAfter: (account, deadline) {
                if (active(account) &&
                    (_albumRetryAfter?.isBefore(deadline) ?? true)) {
                  _albumRetryAfter = deadline;
                }
              },
            ),
          ),
        ),
      ),
    );
    _route = route;
    await Navigator.of(context).push(route);
    if (identical(_route, route)) _route = null;
  }

  Future<void> _openSearch({bool focusQuery = false}) async {
    if (ModalRoute.isCurrentOf(context) == false) return;
    final discovery = _module.discovery!;
    if (!_live ||
        _route != null ||
        _offer?.value != true ||
        !photosSearchSupported(discovery.snapshot, _identity)) {
      return;
    }
    final route = MaterialPageRoute<void>(
      builder: (_) => StubeTranslated(
        child: PhotosSearchScreen(
          focusQueryOnOpen: focusQuery,
          accountKey: _session.record.accountId,
          session: _session,
          createVideoClient: _previewClient,
          identity: _identity,
          snapshot: () => discovery.snapshot,
          snapshots: discovery.snapshots,
          gate: _gate,
          albums: PhotosSearchAlbumsHost(
            copies: _albumCopies,
            session: _session,
            httpClient: _module.httpClient,
            isSessionActive: (account) => _live && identical(account, _session),
            onAuthenticationFailure: (account) async {
              if (identical(account, _session)) await _refused();
            },
            onSignInAgain: _signInAgain,
            retryDeadline: (_) => _albumRetryAfter,
            onRetryAfter: (account, deadline) {
              if (_live &&
                  identical(account, _session) &&
                  (_albumRetryAfter?.isBefore(deadline) ?? true)) {
                _albumRetryAfter = deadline;
              }
            },
          ),
          foregroundStarted: _started.stream,
          foregroundConfirmed: _confirmed.stream,
          createClient: (generation) => PhotosSearchClient(
            session: _session,
            httpClient: _module.httpClient,
            isCurrent: () => _live,
            searchGeneration: generation,
            snapshot: () => discovery.snapshot,
          ),
          onRetryAvailability: () => _refresh(DiscoveryTrigger.manualRetry),
          onReauthenticate: () => unawaited(_refused()),
        ),
      ),
    );
    _route = route;
    await Navigator.of(context).push(route);
    if (identical(_route, route)) _route = null;
  }

  void _endLibraryRoutes() {
    final route = _route;
    if (route != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
    _offer?.dispose();
    _offer = null;
    _module.discovery?.unbind(reason: DiscoveryUnbind.signOut);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_routes.cancel());
    _endLibraryRoutes();
    _newAlbums?.dispose();
    _read.dispose();
    _monthTitle.dispose();
    _gate.dispose();
    unawaited(_started.close());
    unawaited(_confirmed.close());
    super.dispose();
  }
}

/// The open month in the row, in as many letters as fit. A screen reader hears it in full.
class _OpenMonth extends StatelessWidget {
  const _OpenMonth(this.title);

  final PhotosLibraryMonthName title;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: title,
    builder: (context, month, _) {
      if (month == null) return const SizedBox.shrink();
      final style = DefaultTextStyle.of(context).style
          .merge(Theme.of(context).textTheme.titleMedium);
      final scaler = MediaQuery.textScalerOf(context);
      final direction = Directionality.of(context);
      return LayoutBuilder(
        builder: (context, room) {
          bool fits(String name) {
            final painter = TextPainter(
              text: TextSpan(text: name, style: style),
              textDirection: direction,
              textScaler: scaler,
              maxLines: 1,
            )..layout();
            final width = painter.width;
            painter.dispose();
            return width <= room.maxWidth;
          }

          final names = [month, ...title.shorter];
          return Text(
            names.firstWhere(fits, orElse: () => names.last),
            semanticsLabel: month,
            style: style,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          );
        },
      );
    },
  );
}

/// The Albums page of a host without tabs: its bar gives way to that of an open album.
class _AlbumsRoute extends StatefulWidget {
  const _AlbumsRoute({required this.child});

  final Widget child;

  @override
  State<_AlbumsRoute> createState() => _AlbumsRouteState();
}

class _AlbumsRouteState extends State<_AlbumsRoute> {
  bool _covered = false;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: _covered
        ? null
        : AppBar(title: Text(AlbumWords.of(context).albums)),
    body: NotificationListener<StubePageBarNotification>(
      onNotification: (notice) {
        setState(() => _covered = notice.covers);
        return true;
      },
      child: widget.child,
    ),
  );
}
