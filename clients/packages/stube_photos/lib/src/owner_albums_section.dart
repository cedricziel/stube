import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_add.dart';
import 'album_contributions.dart';
import 'album_page.dart';
import 'album_suggestion_review.dart';
import 'left_behind_albums.dart';
import 'owner_album_contents_view.dart';
import 'people_page.dart';
import 'photos_album_card.dart';
import 'photos_album_cover_slot.dart';
import 'photos_album_feature_card.dart';
import 'photos_choice_pills.dart';
import 'photos_kept_notice.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_link_problem.dart';
import 'photos_map_page.dart';
import 'photos_new_album_action.dart';
import 'photos_new_albums.dart';
import 'photos_open_page.dart';
import 'photos_search_albums_controller.dart';
import 'photos_search_screen.dart' show photoFindShortcuts;
import 'photos_send_copy.dart';
import 'shared_links.dart';
import 'texts/album_words.dart';
import 'texts/map_words.dart';
import 'texts/people_words.dart';
import 'texts/viewer_words.dart';

/// A session-scoped view of the albums the active account owns and of those shared with it.
///
/// It loads when it is first on screen and refreshes when it, or the app, comes back. A host that
/// keeps it built behind another destination turns its [TickerMode] off, so nothing is requested
/// before the person opens it.
class OwnerAlbumsSection extends StatefulWidget {
  /// Creates the list for the active account and shared HTTP client.
  const OwnerAlbumsSection({
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.retryDeadline,
    required this.onRetryAfter,
    this.onReauthenticate,
    this.onSignInAgain,
    this.addAssetIds,
    this.addsVideo = false,
    this.onAdded,
    this.pickerBack,
    this.openAlbumId,
    this.newAlbums,
    this.reviewSuggestions = false,
    this.findRequests,
    this.copies,
    this.filledByBackup,
    this.contributions = const CoreAlbumContributions(),
    this.fillsPage = false,
    this.newAlbum,
    this.onBack,
    this.now,
    this.pages,
    super.key,
  });

  /// Hears which album or photo is open; none when null.
  final PhotosOpenPages? pages;

  /// The account whose token and server scope every request.
  final AccountSession session;

  /// The app's shared client for HTTP transport.
  final http.Client httpClient;

  /// Confirms requests and auth callbacks still belong to the active app session.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the expired account through the app's account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Current AppRoot-owned retry deadline for this canonical server/account.
  final DateTime? Function(AccountSession session) retryDeadline;

  /// Remembers the latest Retry-After for this canonical server/account.
  final void Function(AccountSession session, DateTime deadline) onRetryAfter;

  /// Signs in again without leaving the account. With it, a list that loads by itself never ends
  /// the session: it offers this instead of calling [onAuthenticationFailure].
  final VoidCallback? onReauthenticate;

  /// See [OwnerAlbumContentsView.onSignInAgain].
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// When present, offer destinations for these photos instead of opening albums.
  final List<String>? addAssetIds;

  /// Whether a video is among [addAssetIds].
  final bool addsVideo;

  /// Told which of [addAssetIds] the server did not put into the chosen album.
  final void Function(List<String> failed)? onAdded;

  /// Lets the host of the picker close the name editor before the picker.
  final AlbumInnerBack? pickerBack;

  /// The album a link names. It opens first, with the list behind its Back button.
  final String? openAlbumId;

  /// Counts the albums with something new, for the two switches; this section
  /// tells it when it read the list or saw an album. The host owns it.
  final PhotosNewAlbums? newAlbums;

  /// Enables explicit assistant review in Apple Hub's Albums list.
  final bool reviewSuggestions;

  /// Focuses the filter on each notification, for a host whose shortcut works outside this list.
  final Listenable? findRequests;

  /// Saves an opened photo to the device. Without it, or without its saver, saving is not offered.
  final PhotosSendCopyService? copies;

  /// Whether this device's backup puts new photos into an album; null where there is none.
  final Future<bool> Function(String album)? filledByBackup;

  /// Who may add to a shared album and who added what.
  final AlbumContributions contributions;

  /// Whether the host gives the section the height of a page. It then scrolls on its own, and an
  /// open album draws its own bar, which it tells the host with a [StubePageBarNotification].
  final bool fillsPage;

  /// Set by a host that draws **New album** in its own bar; the list then has no
  /// button of its own.
  final PhotosNewAlbumAction? newAlbum;

  /// What a system Back does from the album list; none leaves it to the page around it.
  final VoidCallback? onBack;

  /// Clock used by retry countdowns; apps use wall time.
  final DateTime Function()? now;

  @override
  State<OwnerAlbumsSection> createState() => _OwnerAlbumsSectionState();
}

class _OwnerAlbumsSectionState extends State<OwnerAlbumsSection>
    with WidgetsBindingObserver {
  /// Said when the list could not be read and no server said why.
  static const _notLoaded = StubeProblem(
    type: 'urn:stube:problem:internal',
    title: 'Could not load albums',
    status: 500,
  );

  AlbumWords get _says => AlbumWords.of(context);

  static const _pageSize = 50;

  /// From this many albums on, the list has a filter.
  static const _filterFrom = 12;
  final _albums = <PhotosAlbumSummary>[];

  /// Albums marked seen here, with how many list reads had been sent by then.
  /// Their mark stays hidden until a later read lists them again.
  final _seen = <String, int>{};

  /// The detail just read to open a linked album, for its page to use.
  PhotosAlbum? _opened;
  int _listReads = 0;

  /// Whether the list holds what others share instead of the account's own albums.
  bool _shared = false;

  /// Whether the first list is still to be chosen; a person's own choice settles it too.
  bool _choosesList = true;

  /// Display names by account id; empty until a shared album needs one.
  Map<String, String> _names = const {};

  /// Who the large card's album is shared with, by album id.
  final _audiences = <String, AlbumAudience?>{};

  /// The albums whose audience was asked for since the list was last read.
  final _audienceAsked = <String>{};

  /// The names of people who left the household, for the albums left behind.
  Map<String, String> _formerNames = const {};

  /// Shared albums of people who left, which only a household owner may read.
  List<PhotosLeftBehindAlbum> _leftBehind = const [];
  int _leftBehindRead = 0;
  bool _leftBehindOpen = false;
  final _leftBehindEntry = FocusNode();

  /// The links the account made to photos; the row to them shows while there is one.
  List<PhotoLink> _links = const [];
  int _linksRead = 0;
  bool _linksOpen = false;
  final _linksEntry = FocusNode();

  /// Whether the row to the people shows: Stube found somebody in photos the account sees, or
  /// the account can let it look for them.
  bool _hasPeople = false;
  int _peopleRead = 0;

  /// Whether the row to the map shows: the server has one.
  bool _hasMap = false;
  int _mapRead = 0;

  /// The open page of the people or the map.
  Route<void>? _pageRoute;
  String? _nextCursor;
  String? _failedCursor;
  bool _failedFirstPage = false;
  StubeProblem? _error;
  bool _started = false;
  late String? _linkedId = widget.openAlbumId;
  StubeProblem? _linkProblem;
  bool _loading = false;
  bool _loadingMore = false;
  int _generation = 0;
  PhotosAlbumSummary? _openAlbum;

  /// What the menu of [_openAlbum] asked its page to do.
  AlbumStep? _step;
  // Keep focus here while the editor buttons are disabled or the list is
  // reloading. A Tab away during either step takes precedence over restoration.
  final _sectionFocus = FocusNode();
  final _ownNewAlbum = FocusNode();
  FocusNode get _newAlbum => widget.newAlbum?.focusNode ?? _ownNewAlbum;
  final _albumRow = FocusNode();
  String? _albumRowId;
  final _filterFocus = FocusNode();
  final _filter = TextEditingController();
  bool _sortByName = false;
  final _nameFocus = FocusNode();
  final _name = TextEditingController();
  String? _editing;
  final _deleteButton = FocusNode();
  final _keepButton = FocusNode();
  bool _confirmDelete = false;
  final _description = TextEditingController();
  String? _photoOrder;
  ({String title, String description, String sort, int revision})? _original;
  AlbumText? _notice;
  bool _busy = false;
  bool _needsRefresh = false;

  /// A link opened an album, so the list behind it was never read.
  bool _listUnread = false;

  /// The list is due a quiet refresh that has not finished.
  bool _stale = false;

  /// Whether this section is on screen, not behind another destination or page.
  bool _shown = false;

  /// Whether it was on screen before, so a link is opened once only.
  bool _wasShown = false;
  Timer? _deadlineTimer;

  final _reviewButton = FocusNode();
  bool _reviewing = false;
  bool _coversBar = false;
  final _innerBack = AlbumInnerBack();

  /// Whether a page is open over the album list.
  bool get _pageOpen =>
      _reviewing ||
      _openAlbum != null ||
      _editing != null ||
      _creating ||
      _leftBehindOpen ||
      _linksOpen;

  /// Whether a system Back is for this section. The album picker sits on a page of its own.
  bool get _takesBack =>
      _shown &&
      widget.addAssetIds == null &&
      (_pageOpen || widget.onBack != null);

  /// A system Back: one step at a time, as the arrow or Cancel of what is open.
  void _back() {
    if (_reviewing) {
      final opener = _sectionFocus.hasFocus ? _reviewButton : null;
      if (opener != null) _sectionFocus.requestFocus();
      setState(() => _reviewing = false);
      _returnToList(opener);
      return;
    }
    if (_creating || _editing != null) return _leaveEditor();
    if (_openAlbum != null) {
      if (!_innerBack.close()) _returnToAlbums();
      return;
    }
    if (_leftBehindOpen) return _closeLeftBehind();
    if (_linksOpen) return _closeLinks();
    widget.onBack?.call();
  }

  /// The picker's step back: out of the name editor, which waits while it saves.
  bool _closePickerEditor() {
    if (!mounted || widget.addAssetIds == null || !_creating) return false;
    _leaveEditor();
    return true;
  }

  void _leaveEditor() {
    if (_confirmDelete) return _keepAlbum();
    if (_canCloseEditor) _closeEditor();
  }

  // The host has to drop or bring back its bar in the frame that shows the change, so it is told
  // here and not from build.
  @override
  void setState(VoidCallback fn) {
    super.setState(fn);
    final covers = _pageOpen;
    if (!widget.fillsPage || covers == _coversBar) return;
    _coversBar = covers;
    StubePageBarNotification(covers: covers).dispatch(context);
  }

  DateTime get _now => widget.now?.call() ?? DateTime.now();
  DateTime? get _activeDeadline => widget.retryDeadline(widget.session);
  Duration? get _remaining {
    final deadline = _activeDeadline;
    return deadline == null || !deadline.isAfter(_now)
        ? null
        : deadline.difference(_now);
  }

  void _watchDeadline({FocusNode? opener}) {
    if (!mounted) return;
    final session = widget.session;
    _deadlineTimer?.cancel();
    if (_remaining == null) return;
    _deadlineTimer = Timer.periodic(const Duration(seconds: 1), (timer) {
      if (!mounted) return timer.cancel();
      setState(() {});
      if (_remaining == null) {
        timer.cancel();
        if (_linkedId != null) {
          if (_linkProblem == null) unawaited(_openLinkedAlbum());
        } else if (_listMissing &&
            _shown &&
            identical(widget.session, session) &&
            widget.isSessionActive(session)) {
          unawaited(_loadFirstPage(opener: opener, asked: false));
        }
      }
    });
  }

  @override
  void initState() {
    super.initState();
    widget.pickerBack?.step = _closePickerEditor;
    widget.findRequests?.addListener(_findAlbum);
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown = TickerMode.valuesOf(context).enabled;
    if (shown == _shown) return;
    _shown = shown;
    if (shown) WidgetsBinding.instance.addPostFrameCallback((_) => _cameUp());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _cameUp();
  }

  bool get _listMissing =>
      !_started && _openAlbum == null && _editing == null && !_creating;

  /// Loads the list the first time it is on screen, and refreshes it quietly after that.
  void _cameUp() {
    if (!mounted || !_shown || !widget.isSessionActive(widget.session)) return;
    final first = !_wasShown;
    _wasShown = true;
    _watchDeadline();
    if (_linkedId != null) {
      if (first) unawaited(_openLinkedAlbum());
    } else if (_listMissing) {
      if (first && widget.addAssetIds != null) _sectionFocus.requestFocus();
      unawaited(_loadFirstPage(asked: false));
    } else if (widget.addAssetIds == null) {
      unawaited(_refreshQuietly());
    }
  }

  @override
  void didUpdateWidget(OwnerAlbumsSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.findRequests != widget.findRequests) {
      oldWidget.findRequests?.removeListener(_findAlbum);
      widget.findRequests?.addListener(_findAlbum);
    }
    if (oldWidget.newAlbum != widget.newAlbum) {
      oldWidget.newAlbum?.withdraw(this);
    }
    if (!identical(oldWidget.session, widget.session)) {
      // The next card reads them as the new account.
      _covers?.dispose();
      _covers = null;
      _previews?.dispose();
      _previews = null;
      _audiences.clear();
      _audienceAsked.clear();
      _linksRead++;
      _links = const [];
      _linksOpen = false;
      _peopleRead++;
      _hasPeople = false;
      _mapRead++;
      _hasMap = false;
      _leavePage();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    widget.findRequests?.removeListener(_findAlbum);
    widget.newAlbum?.withdraw(this);
    _deadlineTimer?.cancel();
    _reviewButton.dispose();
    _sectionFocus.dispose();
    _ownNewAlbum.dispose();
    _albumRow.dispose();
    _covers?.dispose();
    _previews?.dispose();
    _leftBehindEntry.dispose();
    _linksEntry.dispose();
    _filterFocus.dispose();
    _filter.dispose();
    _nameFocus.dispose();
    _deleteButton.dispose();
    _keepButton.dispose();
    _name.dispose();
    _description.dispose();
    _leavePage();
    if (_question case final question?) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (question.isActive) question.navigator?.removeRoute(question);
      });
    }
    super.dispose();
  }

  bool _current(int generation, AccountSession session) =>
      mounted &&
      generation == _generation &&
      identical(session, widget.session) &&
      widget.isSessionActive(session);

  /// Reads the first page. Without [asked], nobody asked for it: the list loads by itself.
  Future<void> _loadFirstPage({FocusNode? opener, bool asked = true}) async {
    final session = widget.session;
    if (_remaining != null) return;
    final generation = ++_generation;
    setState(() {
      _started = true;
      _needsRefresh = false;
      _listUnread = false;
      _stale = false;
      _failedCursor = null;
      _failedFirstPage = false;
      _error = null;
      _loading = true;
      _loadingMore = false;
    });
    await _requestPage(generation, null, replace: true, asked: asked);
    if (opener != null && _current(generation, session)) {
      _restoreOpener(opener);
    }
  }

  /// Reads the pages on screen again and swaps them in once all are there, so the list neither
  /// empties nor gets shorter. While something covers the list, it waits for the way back.
  Future<void> _refreshQuietly() async {
    if (_pageOpen) {
      _stale = true;
      return;
    }
    if (_loading || _loadingMore || _busy || _remaining != null) return;
    if (_albums.isEmpty && _error != null) return _loadFirstPage(asked: false);
    final session = widget.session;
    final generation = ++_generation;
    final wanted = _albums.length;
    final albums = <PhotosAlbumSummary>[];
    String? cursor;
    _stale = true;
    try {
      do {
        final page = await _readPage(generation, cursor, asked: false);
        if (!_current(generation, session)) return;
        albums.addAll(page.items);
        cursor = page.nextCursor;
      } while (cursor != null && albums.length < wanted);
      _stale = false;
      _showPage(albums, cursor, replace: true);
    } on Object catch (error) {
      if (_current(generation, session)) _pageFailed(error, null);
    }
  }

  void _showList({required bool shared}) {
    if (shared == _shared) return;
    _filter.clear();
    _sortByName = false;
    _shared = shared;
    _choosesList = false;
    _albums.clear();
    _nextCursor = null;
    unawaited(_loadFirstPage());
  }

  /// Albums name their owner by account id only. A name that cannot be read is left out.
  Future<void> _loadNames() async {
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    try {
      final members = await HouseholdMembersClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        // Nobody asked for the names, so they never end the session either.
        onAuthenticationFailure: widget.onReauthenticate == null
            ? widget.onAuthenticationFailure
            : (_) async {},
      ).listMembers();
      if (!current()) return;
      setState(
        () => _names = {
          for (final member in members) member.id: member.displayName,
        },
      );
    } on Object {
      // The album is useful without the name.
    }
  }

  /// Reads the albums left behind. Nobody asked for them, so a refusal, which everyone but a
  /// household owner gets, and any other failure only leave their entry out.
  Future<void> _loadLeftBehind() async {
    if (_leftBehindOpen) {
      _stale = true;
      return;
    }
    final session = widget.session;
    final read = ++_leftBehindRead;
    bool current() =>
        mounted &&
        read == _leftBehindRead &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    var albums = const <PhotosLeftBehindAlbum>[];
    try {
      albums = await LeftBehindAlbumsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: (_) async {},
      ).list();
    } on Object {
      // Left out.
    }
    if (!current()) return;
    setState(() => _leftBehind = albums);
    if (albums.isEmpty) return;
    bool sameAccount() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    try {
      final former = await HouseholdMembersClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: sameAccount,
        onAuthenticationFailure: (_) async {},
      ).listFormerMembers();
      if (!sameAccount()) return;
      setState(
        () => _formerNames = {
          for (final person in former) person.id: person.displayName,
        },
      );
    } on Object {
      // The page says "Someone who left" instead.
    }
  }

  void _openLeftBehind() {
    // An answer still under way would bring back what is deleted there.
    _leftBehindRead++;
    setState(() => _leftBehindOpen = true);
  }

  void _closeLeftBehind() {
    final opener = _sectionFocus.hasFocus
        ? (_leftBehind.isEmpty ? _newAlbum : _leftBehindEntry)
        : null;
    if (opener != null) _sectionFocus.requestFocus();
    setState(() => _leftBehindOpen = false);
    _returnToList(opener);
  }

  /// Reads the links for the row. Nobody asked for them, so a failure changes nothing.
  Future<void> _loadLinks() async {
    if (_linksOpen) return;
    final session = widget.session;
    final read = ++_linksRead;
    bool current() =>
        mounted &&
        read == _linksRead &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    try {
      final links = await SharingClient.forSession(
        session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: (_) async {},
      ).myPhotoLinks();
      if (current()) setState(() => _links = links);
    } on Object {
      // The row stays as it was.
    }
  }

  /// Asks whether there is somebody for the row. Nobody asked for it, so a refusal, as for a
  /// guest or by an older server, is no error.
  Future<void> _loadPeople() async {
    final session = widget.session;
    final read = ++_peopleRead;
    bool current() =>
        mounted &&
        read == _peopleRead &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    try {
      final client = PhotosPeopleClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: (_) async {},
      );
      final page = await client.list(limit: 1);
      if (!current()) return;
      final somebody =
          page.items.isNotEmpty || _mayLook(await client.recognition());
      if (current()) setState(() => _hasPeople = somebody);
    } on StubeProblem catch (problem) {
      if (current() && (problem.status == 403 || problem.status == 404)) {
        setState(() => _hasPeople = false);
      }
    } on Object {
      // The row stays as it was.
    }
  }

  /// Whether the account manages the household and the server can find people, or already tries.
  static bool _mayLook(PhotosIntelligence? found) {
    final faces = found?.faces;
    return faces?.data != null &&
        (faces!.enabled ||
            found?.worker?.state != PhotosWorkerState.notConfigured);
  }

  /// Asks whether the server has the map. As for the people, nobody asked for it.
  Future<void> _loadMap() async {
    final session = widget.session;
    final read = ++_mapRead;
    bool current() =>
        mounted &&
        read == _mapRead &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    try {
      final offered = await PhotosMapClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: (_) async {},
      ).isOffered();
      if (current()) setState(() => _hasMap = offered);
    } on Object {
      // The row stays as it was.
    }
  }

  Future<void> _openPeople() async {
    final session = widget.session;
    await _openPage(
      (isCurrent) => PeoplePage(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        copies: widget.copies,
        now: widget.now,
      ),
    );
    // Recognition can have been switched there.
    if (mounted) unawaited(_loadPeople());
  }

  Future<void> _openMap() {
    final session = widget.session;
    return _openPage(
      (isCurrent) => PhotosMapPage(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        copies: widget.copies,
        now: widget.now,
      ),
    );
  }

  /// Shows a page over the albums for as long as they belong to the same account.
  Future<void> _openPage(
    Widget Function(bool Function() isCurrent) page,
  ) async {
    if (_pageRoute != null) return;
    final session = widget.session;
    final route = _pageRoute = MaterialPageRoute<void>(
      builder: (_) => page(
        () =>
            mounted &&
            identical(session, widget.session) &&
            widget.isSessionActive(session),
      ),
    );
    await Navigator.of(context).push(route);
    if (identical(_pageRoute, route)) _pageRoute = null;
  }

  void _leavePage() {
    final route = _pageRoute;
    if (route == null) return;
    _pageRoute = null;
    // The tree is being built or torn down, so the route leaves after this frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (route.isActive) route.navigator?.removeRoute(route);
    });
  }

  void _openLinks() {
    // An answer still under way would bring back a link ended there.
    _linksRead++;
    setState(() => _linksOpen = true);
  }

  void _closeLinks() {
    final opener = _sectionFocus.hasFocus
        ? (_links.isEmpty ? _newAlbum : _linksEntry)
        : null;
    if (opener != null) _sectionFocus.requestFocus();
    setState(() => _linksOpen = false);
    _returnToList(opener);
  }

  void _showAlbumById(PhotosAlbumSummary album) {
    setState(() {
      _reviewing = false;
      _linkedId = null;
      _listUnread = true;
      _shared = album.shared;
      _openAlbum = album;
    });
    if (_shared) unawaited(_loadNames());
  }

  Future<void> _openLinkedAlbum() async {
    final id = _linkedId;
    final session = widget.session;
    if (id == null || _remaining != null) return;
    final generation = ++_generation;
    setState(() => _linkProblem = null);
    try {
      final detail = await OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: () => _current(generation, session),
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).album(id);
      if (!_current(generation, session)) return;
      _opened = detail;
      _showAlbumById(OwnerAlbumContentsClient.openingSummary(detail));
    } on Object catch (error) {
      if (!_current(generation, session)) return;
      final problem = error is StubeProblem ? error : null;
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(session, _now.add(delay));
        _watchDeadline();
      }
      setState(
        () => _linkProblem =
            problem ??
            const StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Could not open this album',
              status: 500,
            ),
      );
    }
  }

  void _leaveLinkedAlbum() {
    _linkedId = null;
    unawaited(_loadFirstPage());
  }

  Widget _linkedAlbum() {
    final problem = _linkProblem;
    if (problem == null && _remaining == null) {
      return StubeLoading(label: _says.opening);
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (problem != null)
          PhotosLinkProblem(
            thing: 'album',
            problem: problem,
            onRetry: _openLinkedAlbum,
            now: widget.now ?? DateTime.now,
          )
        else ...[
          Text(_says.tryLater),
          TextButton(
            onPressed: _remaining == null ? _openLinkedAlbum : null,
            child: Text(_says.reload),
          ),
        ],
        TextButton(
          onPressed: _remaining == null ? _leaveLinkedAlbum : null,
          child: Text(_says.showAlbums),
        ),
      ],
    );
  }

  void _openOwnerAlbum(PhotosAlbumSummary album, [AlbumStep? step]) {
    setState(() {
      _openAlbum = album;
      _step = step;
    });
  }

  /// [card] with the menu of its album: what the album's page offers.
  Widget _withMenu(PhotosAlbumSummary album, Widget card) {
    final owned = album.role == 'owner';
    StubeMenuAction step(
      String label,
      AlbumStep step, {
      bool destructive = false,
    }) => StubeMenuAction(
      label: label,
      destructive: destructive,
      onSelected: () => _openOwnerAlbum(album, step),
    );
    return StubeItemMenu(
      label: _says.actionsFor(album.title),
      hold: true,
      actions: () => [
        StubeMenuAction(
          label: _says.open,
          onSelected: () => _openOwnerAlbum(album),
        ),
        if (owned || album.role == 'contributor')
          step(_says.addPhotos, AlbumStep.add),
        if (owned) step(_says.shareAlbum, AlbumStep.share),
        if (owned && !_busy && !_loading && !_loadingMore && _remaining == null)
          StubeMenuAction(
            label: _says.editAlbum,
            onSelected: () => _edit(album.id),
          ),
        if (!owned) step(_says.leaveAlbum, AlbumStep.leave, destructive: true),
      ],
      child: card,
    );
  }

  void _returnToAlbums() {
    final opener = _sectionFocus.hasFocus ? _albumRow : null;
    if (opener != null) _sectionFocus.requestFocus();
    _albumRowId = _openAlbum?.id;
    setState(() => _openAlbum = null);
    _returnToList(opener);
    // Its photos may have been shared by link there.
    if (!_shared && widget.addAssetIds == null) unawaited(_loadLinks());
  }

  void _leftAlbum() {
    _needsRefresh = true;
    _returnToAlbums();
  }

  Future<void> _loadNextPage() async {
    if (_remaining != null || _loading || _loadingMore || _failedFirstPage) {
      return;
    }
    final cursor = _failedCursor ?? _nextCursor;
    if (cursor == null || _loadingMore) return;
    // A quiet refresh still under way would drop this page again.
    final generation = ++_generation;
    setState(() {
      _loadingMore = true;
      _error = null;
    });
    await _requestPage(generation, cursor);
  }

  Future<void> _requestPage(
    int generation,
    String? cursor, {
    bool replace = false,
    bool asked = true,
  }) async {
    final session = widget.session;
    if (_remaining != null) return;
    try {
      var page = await _readPage(generation, cursor, asked: asked);
      if (!_current(generation, session)) return;
      if (_choosesList) {
        final shared = await _sharedInstead(page, generation);
        if (!_current(generation, session)) return;
        _choosesList = false;
        if (shared != null) {
          _shared = true;
          page = shared;
        }
      }
      _showPage(page.items, page.nextCursor, replace: replace);
    } on Object catch (error) {
      if (_current(generation, session)) _pageFailed(error, cursor);
    }
  }

  /// What others share, for a person whose first look at their own albums finds none.
  Future<PhotosAlbumPage?> _sharedInstead(
    PhotosAlbumPage own,
    int generation,
  ) async {
    if (_shared || own.items.isNotEmpty || widget.addAssetIds != null) {
      return null;
    }
    try {
      final shared = await _readPage(
        generation,
        null,
        asked: false,
        shared: true,
      );
      return shared.items.isEmpty ? null : shared;
    } on Object {
      // Their own empty list is a true answer without it.
      return null;
    }
  }

  Future<PhotosAlbumPage> _readPage(
    int generation,
    String? cursor, {
    required bool asked,
    bool? shared,
  }) {
    final session = widget.session;
    final read = ++_listReads;
    return OwnerAlbumListClient(
          session: session,
          httpClient: widget.httpClient,
          isCurrent: () => _current(generation, session),
          onAuthenticationFailure: asked || widget.onReauthenticate == null
              ? widget.onAuthenticationFailure
              : (_) async {},
        )
        .listAlbums(cursor: cursor, limit: _pageSize, shared: shared ?? _shared)
        .then((page) {
          // Sent after the mark, so it says what is new now.
          for (final album in page.items) {
            if ((_seen[album.id] ?? read) < read) _seen.remove(album.id);
          }
          return page;
        });
  }

  void _showPage(
    List<PhotosAlbumSummary> albums,
    String? nextCursor, {
    required bool replace,
  }) {
    // Who an album is shared with may have changed with it.
    if (replace) _audienceAsked.clear();
    setState(() {
      if (replace) _albums.clear();
      _albums.addAll(albums);
      _nextCursor = nextCursor;
      _failedCursor = null;
      _failedFirstPage = false;
      _error = null;
      _loading = false;
      _loadingMore = false;
    });
    if (_shared && replace && _albums.isNotEmpty) unawaited(_loadNames());
    if (replace && widget.addAssetIds == null) {
      unawaited(widget.newAlbums?.refresh());
    }
    if (replace && widget.addAssetIds != null) {
      unawaited(_loadTargets());
    }
    if (!_shared && replace && widget.addAssetIds == null) {
      unawaited(_loadLeftBehind());
      unawaited(_loadLinks());
      unawaited(_loadPeople());
      unawaited(_loadMap());
    }
  }

  void _pageFailed(Object error, String? cursor) {
    final problem = error is StubeProblem ? error : _notLoaded;
    final accessDenied = problem.type == 'urn:stube:problem:forbidden';
    // Where the person can sign in again from here, only an ended sign-in removes the list.
    final authenticationFailed = widget.onSignInAgain == null
        ? problem.status == 401
        : photosSignInEnded(widget.session);
    final retryAfter = problem.retryAfter;
    if (retryAfter != null && retryAfter > Duration.zero) {
      widget.onRetryAfter(widget.session, _now.add(retryAfter));
      WidgetsBinding.instance.addPostFrameCallback((_) => _watchDeadline());
    }
    setState(() {
      if (accessDenied || authenticationFailed) {
        _filter.clear();
        _sortByName = false;
        _albums.clear();
        _nextCursor = null;
        _failedCursor = null;
        _failedFirstPage = false;
      } else {
        if (cursor == null) {
          _failedFirstPage = true;
          _failedCursor = null;
        } else {
          _failedFirstPage = false;
          _failedCursor = cursor;
        }
      }
      _error = problem;
      _loading = false;
      _loadingMore = false;
    });
  }

  String? _addingTo;

  /// Shared albums the picker may add to, after the account's own.
  List<PhotosAlbumSummary> _targets = const [];
  int _targetsRead = 0;
  bool _targetsFailed = false;

  /// The question asked before anything is added to a shared album. It is a page of its own, so
  /// Back leaves only the question.
  Route<bool>? _question;

  bool _creating = false;
  AlbumCreation? _creation;
  String? _createdId;
  bool _added = false;

  Future<void> _add([PhotosAlbumSummary? album]) async {
    if (_busy || _remaining != null || _added) return;
    if (album == null ? !_creating : !_mayAddTo(album)) return;
    if (_creating && _sectionFocus.hasFocus) _sectionFocus.requestFocus();
    final title = album?.title ?? _name.text.trim();
    final session = widget.session;
    final assets = widget.addAssetIds;
    final generation = ++_generation;
    bool current() =>
        _current(generation, session) && listEquals(widget.addAssetIds, assets);
    setState(() {
      _busy = true;
      _notice = null;
      _addingTo = album?.id;
    });
    try {
      final client = OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      );
      if (album == null && _createdId == null) {
        final description = _description.text.isEmpty
            ? null
            : _description.text;
        if (_creation?.title != title ||
            _creation?.description != description) {
          _creation = AlbumCreation(title, description: description);
        }
        _needsRefresh = true;
        final id = await client.createAlbum(_creation!);
        if (!current()) return;
        _createdId = id;
        _filter.clear();
      }
      if (assets == null) {
        _closeEditor();
        return;
      }
      final result = await client.addPhotosToAlbum(
        album?.id ?? _createdId!,
        assets,
      );
      if (!current()) return;
      _added = _creating && !result.contains(AlbumAddResult.unavailable);
      widget.onAdded?.call([
        for (final (index, outcome) in result.indexed)
          if (outcome == AlbumAddResult.unavailable) assets[index],
      ]);
      _notice = (says) => says.added(result, title, video: widget.addsVideo);
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : null;
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(session, _now.add(delay));
        _watchDeadline();
      }
      if (_creating && _createdId == null) {
        if (problem != null &&
            problem.status >= 400 &&
            problem.status < 500 &&
            problem.status != 409 &&
            problem.status != 429) {
          _creation = null;
        }
        _notice = (says) => says.failure(problem, says.creationUnknown);
      } else {
        _notice = (says) => says.notAdded(
          problem,
          assets?.length ?? 0,
          video: widget.addsVideo,
        );
      }
    } finally {
      if (current()) setState(() => _busy = false);
    }
  }

  Future<void> _ask(PhotosAlbumSummary album) async {
    if (_question != null) return;
    setState(() => _addingTo = null);
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    final question = DialogRoute<bool>(
      context: context,
      barrierLabel: StubeTranslated.materialOf(context)
          .modalBarrierDismissLabel,
      builder: (dialog) => StubeTranslated(
        child: Dialog(
          child: SingleChildScrollView(
            child: AlbumAddConfirm(
              album: album,
              count: widget.addAssetIds!.length,
              video: widget.addsVideo,
              session: session,
              httpClient: widget.httpClient,
              isCurrent: current,
              onAuthenticationFailure: widget.onAuthenticationFailure,
              contributions: widget.contributions,
              onAdd: () => Navigator.pop(dialog, true),
              onCancel: () => Navigator.pop(dialog, false),
            ),
          ),
        ),
      ),
    );
    _question = question;
    final add = await Navigator.of(context, rootNavigator: true).push(question);
    _question = null;
    if ((add ?? false) && current()) await _add(album);
  }

  static bool _mayAddTo(PhotosAlbumSummary album) =>
      album.role == 'owner' || album.role == 'contributor';

  /// Reads every shared album the account may add to, for the picker.
  Future<void> _loadTargets() async {
    final session = widget.session;
    final read = ++_targetsRead;
    bool current() =>
        mounted &&
        read == _targetsRead &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    final client = OwnerAlbumListClient(
      session: session,
      httpClient: widget.httpClient,
      isCurrent: current,
      onAuthenticationFailure: widget.onAuthenticationFailure,
    );
    if (_targetsFailed) setState(() => _targetsFailed = false);
    try {
      final targets = <PhotosAlbumSummary>[];
      String? cursor;
      do {
        final page = await client.listAlbums(
          cursor: cursor,
          limit: _pageSize,
          shared: true,
        );
        if (!current()) return;
        targets.addAll(page.items.where((a) => a.role == 'contributor'));
        cursor = page.nextCursor;
      } while (cursor != null);
      setState(() => _targets = targets);
      if (targets.isNotEmpty) unawaited(_loadNames());
    } on Object {
      if (current()) setState(() => _targetsFailed = true);
    }
  }

  void _closeEditor({bool deleted = false}) {
    final opener = _sectionFocus.hasFocus
        ? (_creating || deleted ? _newAlbum : _albumRow)
        : null;
    if (_editing != null) _albumRowId = _editing;
    if (opener != null) _sectionFocus.requestFocus();
    if (_needsRefresh) _openAlbum = null;
    setState(() {
      _creating = false;
      _createdId = null;
      _creation = null;
      _added = false;
      _addingTo = null;
      _editing = null;
      _confirmDelete = false;
      _name.clear();
      _description.clear();
      _notice = null;
      _original = null;
      _busy = false;
    });
    if (_openAlbum == null) _returnToList(opener);
  }

  void _returnToList(FocusNode? opener) {
    if (_needsRefresh || _listUnread) {
      _needsRefresh = true;
      _albums.clear();
      _nextCursor = null;
      _started = false;
      if (_remaining != null) {
        _watchDeadline(opener: opener);
      } else {
        unawaited(_loadFirstPage(opener: opener));
      }
      return;
    }
    if (_stale) unawaited(_refreshQuietly());
    if (opener != null) _restoreOpener(opener);
  }

  void _restoreOpener(FocusNode opener) {
    final session = widget.session;
    final generation = _generation;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_current(generation, session) &&
          _sectionFocus.hasPrimaryFocus &&
          opener.context != null &&
          opener.canRequestFocus) {
        opener.requestFocus();
      }
    });
  }

  Future<void> _edit(String id, {bool save = false}) async {
    if (_busy || _remaining != null) return;
    if (save && _sectionFocus.hasFocus) _sectionFocus.requestFocus();
    final session = widget.session;
    final generation = ++_generation;
    bool current() => _current(generation, session) && _editing == id;
    setState(() {
      _editing = id;
      _busy = true;
      _notice = null;
    });
    final client = OwnerAlbumContentsClient(
      session: session,
      httpClient: widget.httpClient,
      isCurrent: current,
      onAuthenticationFailure: widget.onAuthenticationFailure,
    );
    try {
      if (save) {
        _needsRefresh = true;
        try {
          await client.updateAlbumDetails(
            id,
            _original!.revision,
            title: _changedTitle,
            description: _changedDescription,
            sort: _changedOrder,
          );
          if (current()) {
            _filter.clear();
            _closeEditor();
          }
          return;
        } on StubeProblem catch (problem) {
          if (!current()) return;
          if (problem.status != 412) rethrow;
          _original = null;
          _name.clear();
          _description.clear();
        }
      }
      final original = await client.albumDetails(id);
      if (!current()) return;
      setState(() {
        _original = original;
        _photoOrder = original.sort;
        _name.text = original.title;
        _description.text = original.description;
        if (save) _notice = (says) => says.changedElsewhere;
      });
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : null;
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(session, _now.add(delay));
        _watchDeadline();
      }
      setState(() {
        _notice = (says) => says.failure(problem, says.notUpdated);
        if (problem?.status == 403 || problem?.status == 404) {
          _original = null;
          _name.clear();
          _description.clear();
          _needsRefresh = true;
        }
      });
    } finally {
      if (current()) setState(() => _busy = false);
    }
  }

  void _askToDelete() {
    setState(() {
      _confirmDelete = true;
      _notice = null;
    });
    _keepButton.requestFocus();
  }

  void _keepAlbum() {
    if (_busy) return;
    setState(() {
      _confirmDelete = false;
      _notice = null;
    });
    _deleteButton.requestFocus();
  }

  Future<void> _delete() async {
    final id = _editing;
    if (id == null || !_confirmDelete || _busy || _remaining != null) return;
    // The confirmation buttons leave the tree while the request runs.
    if (_sectionFocus.hasFocus) _sectionFocus.requestFocus();
    final session = widget.session;
    final generation = ++_generation;
    bool current() => _current(generation, session) && _editing == id;
    setState(() {
      _busy = true;
      _notice = null;
      _needsRefresh = true;
    });
    try {
      await OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).deleteAlbum(id);
      if (!current()) return;
      _filter.clear();
      _closeEditor(deleted: true);
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : null;
      // Gone already, as after a lost answer: the refreshed list is the truth.
      if (problem?.status == 404) return _closeEditor(deleted: true);
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(session, _now.add(delay));
        _watchDeadline();
      }
      setState(() {
        _busy = false;
        _notice = (says) => says.failure(problem, says.notDeleted);
        if (problem?.status == 403) {
          _confirmDelete = false;
          _original = null;
          _name.clear();
          _description.clear();
        }
      });
      if (_confirmDelete) _restoreOpener(_keepButton);
    }
  }

  bool get _canCloseEditor => !_busy || (!_creating && _original == null);

  bool get _invalidName {
    final title = _name.text.trim();
    return title.isEmpty || title.runes.length > 200;
  }

  String? get _changedTitle =>
      _name.text.trim() == _original!.title.trim() ? null : _name.text.trim();
  String? get _changedDescription =>
      _description.text == _original!.description ? null : _description.text;
  String? get _changedOrder =>
      _photoOrder == _original!.sort ? null : _photoOrder;
  bool get _invalidDescription => _description.text.runes.length > 2000;

  VoidCallback? get _submitName {
    if (_busy ||
        _confirmDelete ||
        _remaining != null ||
        _invalidName ||
        _invalidDescription) {
      return null;
    }
    if (_creating) return _added ? null : () => _add();
    if (_original == null ||
        (_changedTitle == null &&
            _changedDescription == null &&
            _changedOrder == null)) {
      return null;
    }
    return () => _edit(_editing!, save: true);
  }

  Widget _editor(String? id) {
    final creatingEmpty = _creating && widget.addAssetIds == null;
    final photos = widget.addAssetIds?.length ?? 0;
    final says = _says;

    final enabled = !_busy && !_confirmDelete && _remaining == null;
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final title = _creating ? says.newAlbum : says.editAlbum;
    final form = Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space5,
        vertical: tokens.space4,
      ),
      child: Column(
        spacing: tokens.space3,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (!widget.fillsPage) Text(title, style: theme.textTheme.titleLarge),
          if (_busy)
            StubeLoading(
              label: creatingEmpty
                  ? says.creating
                  : _creating
                  ? (_createdId == null
                        ? says.creatingFor(photos)
                        : says.adding(photos))
                  : _original == null
                  ? says.loadingAlbum
                  : _confirmDelete
                  ? says.deletingAlbum
                  : says.savingAlbum,
            ),
          if (_notice != null)
            Semantics(liveRegion: true, child: Text(_notice!(says))),
          if (_createdId != null && !_added && !_busy)
            Text(says.createdWithout(_name.text.trim(), photos)),
          if ((_creating && _createdId == null) || _original != null) ...[
            TextField(
              controller: _name,
              focusNode: _nameFocus,
              autofocus: true,
              textInputAction: TextInputAction.done,
              onSubmitted: (_) => _submitName?.call(),
              enabled: enabled,
              onChanged: (_) => setState(() {
                if (_creating) _notice = null;
              }),
              decoration: InputDecoration(
                labelText: says.albumName,
                errorText: _invalidName && (!_creating || _name.text.isNotEmpty)
                    ? says.nameLimit
                    : null,
              ),
            ),
            TextField(
              controller: _description,
              enabled: enabled,
              maxLines: 3,
              minLines: 1,
              onChanged: (_) => setState(() {
                if (_creating) _notice = null;
              }),
              decoration: InputDecoration(
                labelText: says.description,
                errorText: _invalidDescription ? says.descriptionLimit : null,
              ),
            ),
          ],
          if (_original != null)
            RadioGroup<String>(
              groupValue: _photoOrder,
              onChanged: (value) {
                if (enabled && value != null) {
                  setState(() => _photoOrder = value);
                }
              },
              child: StubeSettingsGroup(
                title: says.photoOrder,
                children: [
                  for (final (value, label) in [
                    ('taken_desc', says.newestFirst),
                    ('taken_asc', says.oldestFirst),
                    ('added_desc', says.addedFirst),
                  ])
                    RadioListTile<String>(
                      value: value,
                      enabled: enabled,
                      title: Text(label),
                    ),
                ],
              ),
            ),
          if (_confirmDelete) ...[
            Text(
              says.deleteQuestion(_original!.title),
              style: Theme.of(context).textTheme.bodyStrong,
            ),
            if (!_busy)
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: tokens.space2,
                children: [
                  FilledButton(
                    style: FilledButton.styleFrom(
                      backgroundColor: theme.colorScheme.error,
                      foregroundColor: theme.colorScheme.onError,
                    ),
                    onPressed: _remaining == null ? _delete : null,
                    child: Text(says.delete),
                  ),
                  TextButton(
                    focusNode: _keepButton,
                    onPressed: _keepAlbum,
                    child: Text(says.cancel),
                  ),
                ],
              ),
          ] else
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: tokens.space2,
              children: [
                if (_creating) ...[
                  if (!_added)
                    FilledButton(
                      onPressed: _submitName,
                      child: Text(
                        _notice != null
                            ? says.retry
                            : creatingEmpty
                            ? says.create
                            : says.createAndAdd,
                        textAlign: TextAlign.center,
                      ),
                    ),
                ] else if (_original != null)
                  FilledButton(onPressed: _submitName, child: Text(says.save))
                else if (!_busy)
                  FilledButton(
                    onPressed: enabled ? () => _edit(id!) : null,
                    child: Text(says.reload),
                  ),
                TextButton(
                  onPressed: _canCloseEditor ? _closeEditor : null,
                  child: Text(_createdId == null ? says.cancel : says.done),
                ),
                if (!_creating && _original != null)
                  Padding(
                    // Apart from the buttons that keep the album.
                    padding: EdgeInsets.only(
                      top: tokens.space6 - tokens.space2,
                    ),
                    child: TextButton(
                      style: TextButton.styleFrom(
                        foregroundColor: theme.colorScheme.error,
                      ),
                      focusNode: _deleteButton,
                      onPressed: enabled ? _askToDelete : null,
                      child: Text(says.deleteAlbum),
                    ),
                  ),
              ],
            ),
        ],
      ),
    );
    if (!widget.fillsPage) return form;
    return AlbumPage(
      fills: true,
      bar: StubePageBar(
        title: title,
        backLabel: _openAlbum == null || _needsRefresh
            ? says.backToAlbums
            : says.backToAlbum,
        onBack: _canCloseEditor ? _leaveEditor : null,
      ),
      children: [form],
    );
  }

  List<PhotosAlbumSummary> get _listed =>
      widget.addAssetIds == null ? _albums : [..._albums, ..._targets];

  List<PhotosAlbumSummary> _matches(String query) => _listed
      .where(
        (album) =>
            query.isEmpty ||
            album.title.toLowerCase().contains(query) ||
            album.description.toLowerCase().contains(query),
      )
      .toList();

  bool get _canSubmitFilter =>
      widget.addAssetIds == null &&
      !_busy &&
      !_loading &&
      !_loadingMore &&
      !_creating &&
      _editing == null &&
      _openAlbum == null &&
      _remaining == null;

  bool get _showFilter =>
      _listed.length >= (widget.addAssetIds == null ? _filterFrom : 2) ||
      _nextCursor != null ||
      _filter.text.isNotEmpty;

  bool get _canFind =>
      !_reviewing &&
      _showFilter &&
      _started &&
      !_busy &&
      !_creating &&
      _editing == null &&
      _openAlbum == null &&
      !_leftBehindOpen &&
      !_linksOpen &&
      (_listed.isNotEmpty || (!_loading && _error == null));

  void _findAlbum() {
    if (!_canFind) return;
    _filterFocus.requestFocus();
    _filter.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _filter.text.length,
    );
  }

  Widget _albumFilter(String query, List<PhotosAlbumSummary> matches) {
    final session = widget.session;
    final generation = _generation;
    final target = query.isNotEmpty && matches.length == 1
        ? matches.single
        : null;
    return StubeFilterField(
      focusNode: _filterFocus,
      controller: _filter,
      enabled: !_busy,
      slim: widget.addAssetIds == null,
      label: _says.find,
      clearTooltip: _says.clearSearch,
      onChanged: () => setState(() {}),
      onSubmitted: target == null || !_canSubmitFilter
          ? null
          : (value) {
              if (!_current(generation, session) ||
                  !_canSubmitFilter ||
                  value != _filter.text ||
                  value.trim().toLowerCase() != query) {
                return;
              }
              // A newly loaded page can turn one match into several.
              final current = _matches(query);
              if (current.length == 1 && identical(current.single, target)) {
                _openOwnerAlbum(target);
              }
            },
    );
  }

  bool get _canStartAlbum =>
      !_loading && !_loadingMore && !_busy && _remaining == null;

  void _startAlbum() {
    if (!mounted || !_canStartAlbum) return;
    final filter = _filter.text.trim();
    setState(() {
      if (_nextCursor == null && _matches(filter.toLowerCase()).isEmpty) {
        _name.text = filter;
      }
      _creating = true;
      _nameFocus.requestFocus();
      _notice = null;
      _addingTo = null;
    });
  }

  /// Tells a host's bar what this list offers, once the frame is done.
  void _offerNewAlbum() {
    final action = widget.newAlbum;
    if (action == null || widget.addAssetIds != null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final shown = !_creating && _editing == null && _openAlbum == null;
      action.offer(
        owner: this,
        offered: !_shared && _error == null,
        onPressed: shown && !_leftBehindOpen && !_linksOpen && _canStartAlbum
            ? _startAlbum
            : null,
      );
    });
  }

  bool get _canRefresh =>
      !_busy && !_loading && !_loadingMore && _remaining == null;

  /// Whether the list itself is on screen, so that pulling it down reads it again.
  bool get _onList =>
      _started &&
      widget.addAssetIds == null &&
      !_creating &&
      _editing == null &&
      _openAlbum == null &&
      _linkedId == null &&
      !_leftBehindOpen &&
      !_linksOpen;

  Future<void> _pullToRefresh() async {
    if (_canRefresh) await _loadFirstPage();
  }

  Widget _refreshButton(StubeProblem? error) => Align(
    alignment: AlignmentDirectional.centerEnd,
    child: IconButton(
      tooltip: _says.refresh,
      onPressed: _canRefresh && error == null ? _loadFirstPage : null,
      icon: const Icon(Icons.refresh),
    ),
  );

  /// The list's own line: what it holds, how it is sorted and what else it can do.
  Widget _heading(StubeProblem? error) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return Padding(
      padding: EdgeInsetsDirectional.only(
        start: tokens.space5,
        end: tokens.space2,
      ),
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          Semantics(
            header: true,
            child: Text(
              _shared ? _says.sharedWithYou : _says.yours,
              style: theme.textTheme.titleSmall,
            ),
          ),
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (_listed.length > 1 || _sortByName)
                // Large text can make the order's name longer than the line.
                Flexible(
                  child: PopupMenuButton<bool>(
                    tooltip: _says.sort,
                    enabled: !_busy,
                    initialValue: _sortByName,
                    onSelected: (byName) =>
                        setState(() => _sortByName = byName),
                    itemBuilder: (_) => [
                      for (final byName in const [false, true])
                        CheckedPopupMenuItem(
                          value: byName,
                          checked: byName == _sortByName,
                          child: Text(byName ? _says.name : _says.recent),
                        ),
                    ],
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        minHeight: kMinInteractiveDimension,
                        minWidth: kMinInteractiveDimension,
                      ),
                      child: Center(
                        widthFactor: 1,
                        heightFactor: 1,
                        child: Text(
                          _says.sortedBy(name: _sortByName),
                          style: theme.textTheme.labelLarge?.copyWith(
                            color: theme.colorScheme.primary,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              PopupMenuButton<void>(
                tooltip: _says.listOptions,
                itemBuilder: (_) => [
                  PopupMenuItem(
                    enabled: _canRefresh && error == null,
                    onTap: _loadFirstPage,
                    child: Text(_says.refresh),
                  ),
                ],
              ),
            ],
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      if (_reviewing) const SingleActivator(LogicalKeyboardKey.escape): _back,
      if (_creating || _editing != null)
        const SingleActivator(LogicalKeyboardKey.escape): _leaveEditor,
    },
    child: photoFindShortcuts(
      onFind: _canFind ? _findAlbum : null,
      child: Focus(
        focusNode: _sectionFocus,
        skipTraversal: true,
        child: PopScope<void>(
          canPop: !_takesBack,
          onPopInvokedWithResult: (didPop, _) {
            // Every handler of the page hears of a Back that another one held.
            if (!didPop && _takesBack) _back();
          },
          child: _page(),
        ),
      ),
    ),
  );

  Widget? _albumSubtitle(PhotosAlbumSummary album) {
    final details = _albumDetails(album);
    if (details.isEmpty) return null;
    return Text(details, maxLines: 2, overflow: TextOverflow.ellipsis);
  }

  /// Nothing while a destination is chosen: that is about adding.
  String? _newMark(PhotosAlbumSummary album) =>
      widget.addAssetIds != null || _seen.containsKey(album.id)
      ? null
      : _says.newMark(album);

  /// Shows the cover the server took, before the list is read again.
  void _coverChanged(String id, String? cover) {
    if (!mounted) return;
    PhotosAlbumSummary changed(PhotosAlbumSummary album) => album.id != id
        ? album
        : PhotosAlbumSummary(
            count: album.count,
            cover: cover,
            description: album.description,
            id: album.id,
            neverOpened: album.neverOpened,
            newCount: album.newCount,
            owner: album.owner,
            role: album.role,
            shared: album.shared,
            title: album.title,
            updatedAt: album.updatedAt,
          );
    setState(() {
      for (var i = 0; i < _albums.length; i++) {
        _albums[i] = changed(_albums[i]);
      }
      if (_openAlbum case final open?) _openAlbum = changed(open);
    });
  }

  void _sawAlbum(String id) {
    widget.newAlbums?.saw(id);
    if (mounted) setState(() => _seen[id] = _listReads);
  }

  String _albumDetails(PhotosAlbumSummary album) {
    final description = album.description.trim();
    final details = [
      if (_names[album.owner] case final name? when album.role != 'owner')
        _says.sharedBy(name),
      if (widget.addAssetIds == null) ...[
        _says.count(album.count),
        if (album.shared && album.role == 'owner') _says.shared,
      ],
      if (description.isNotEmpty) description,
    ];
    return details.join(' · ');
  }

  /// The album that stands large above the grid: of my shared albums with a
  /// cover the one changed last, where there is room for it.
  PhotosAlbumSummary? _featured(
    List<PhotosAlbumSummary> matches,
    String query,
  ) {
    if (widget.addAssetIds != null ||
        _shared ||
        query.isNotEmpty ||
        MediaQuery.sizeOf(context).width < StubeScaffold.railBreakpoint) {
      return null;
    }
    PhotosAlbumSummary? latest;
    for (final album in matches) {
      if (!album.shared || albumCoverAssetId(album.cover) == null) continue;
      if (latest == null || album.updatedAt.isAfter(latest.updatedAt)) {
        latest = album;
      }
    }
    return latest;
  }

  Widget _featureCard(PhotosAlbumSummary album) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    if (_remaining == null && _audienceAsked.add(album.id)) {
      unawaited(_readAudience(album.id));
    }
    final audience = _audiences[album.id];
    final people = [
      if (audience != null && !audience.everyone)
        for (final id in audience.accounts)
          if (_names.isNotEmpty) _says.person(_names, id),
    ];
    return Padding(
      padding: EdgeInsets.only(
        left: tokens.space5,
        top: tokens.space3,
        right: tokens.space5,
        // Large text leaves the list's line no room of its own above it.
        bottom: tokens.space2,
      ),
      child: _withSharpCover(
        album,
        ValueKey(('featured', album.id)),
        (context, cover) => _withMenu(
          album,
          PhotosAlbumFeatureCard(
            focusNode: album.id == _albumRowId ? _albumRow : null,
            title: album.title,
            sharedWith: _says.sharedWith(audience, people),
            count: _says.count(album.count),
            people: people,
            newMark: _newMark(album),
            cover: cover,
            onOpen: () => _openOwnerAlbum(album),
          ),
        ),
      ),
    );
  }

  /// Nobody asked for this, so a failure says nothing and ends no session.
  Future<void> _readAudience(String album) async {
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    if (_names.isEmpty) unawaited(_loadNames());
    try {
      final client = OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onReauthenticate == null
            ? widget.onAuthenticationFailure
            : (_) async {},
      );
      final audience = await widget.contributions.audience(
        () => client.album(album),
      );
      if (current()) setState(() => _audiences[album] = audience);
    } on Object {
      // The card says Shared, which the list already told.
    }
  }

  /// The albums as covers: two to a line on a phone, one with large text, three where there
  /// is room.
  Widget _grid(List<PhotosAlbumSummary> albums) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final seen = <String>{};
    final tablet =
        MediaQuery.sizeOf(context).width >= StubeScaffold.railBreakpoint;
    return LayoutBuilder(
      builder: (context, constraints) {
        // Two covers beside large text leave no room for an album's name.
        final columns = constraints.maxWidth >= tokens.breakpointCompact
            ? 3
            : stubeLargeText(context)
            ? 1
            : 2;
        return Padding(
          // Clear of the filter's underline above.
          padding: EdgeInsets.only(
            left: tokens.space5,
            top: tokens.space3,
            right: tokens.space5,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (var first = 0; first < albums.length; first += columns)
                Padding(
                  padding: EdgeInsets.only(
                    bottom: tablet ? tokens.space5 : tokens.space4,
                  ),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      for (var i = 0; i < columns; i++) ...[
                        if (i > 0)
                          SizedBox(
                            width: tablet ? tokens.space4 : tokens.space3,
                          ),
                        Expanded(
                          child: first + i < albums.length
                              ? _card(albums[first + i], seen)
                              : const SizedBox.shrink(),
                        ),
                      ],
                    ],
                  ),
                ),
            ],
          ),
        );
      },
    );
  }

  Widget _card(PhotosAlbumSummary album, Set<String> seen) {
    // The card keeps its focus through a refresh. Pages can repeat an album.
    final key = seen.add(album.id) ? ValueKey(album.id) : ObjectKey(album);
    Widget card(BuildContext context, ImageProvider? cover) => _withMenu(
      album,
      PhotosAlbumCard(
        focusNode: album.id == _albumRowId ? _albumRow : null,
        title: album.title,
        details: _albumDetails(album),
        newMark: _newMark(album),
        cover: cover,
        onOpen: () => _openOwnerAlbum(album),
      ),
    );
    return _withCover(album, key, card);
  }

  /// [card] with the album's cover, read once it is near the screen.
  Widget _withCover(
    PhotosAlbumSummary album,
    Key key,
    Widget Function(BuildContext context, ImageProvider? cover) card, {
    bool preview = false,
  }) {
    final id = albumCoverAssetId(album.cover);
    if (id == null) return KeyedSubtree(key: key, child: card(context, null));
    return PhotosAlbumCoverSlot(
      key: key,
      loader: preview
          ? _previews ??= _coverLoader(widget.session, variant: 'preview')
          : _covers ??= _coverLoader(widget.session),
      item: PhotosTimelineBucketItem(
        archived: false,
        favourite: false,
        hasMotion: false,
        id: id,
        kind: 'image',
        takenLocal: '',
        thumbV: '',
      ),
      waiting: _remaining != null,
      builder: card,
    );
  }

  /// [_withCover] for a card too large for a thumbnail: the preview replaces
  /// it once it is there, and it stays if the preview cannot be read.
  Widget _withSharpCover(
    PhotosAlbumSummary album,
    Key key,
    Widget Function(BuildContext context, ImageProvider? cover) card,
  ) => _withCover(
    album,
    key,
    (context, thumbnail) => _withCover(
      album,
      ValueKey(('preview', album.id)),
      (context, preview) => card(context, preview ?? thumbnail),
      preview: true,
    ),
  );

  /// The cover pictures of this account; each card reads its own.
  PhotosLibraryThumbnailLoader? _covers;

  /// The larger renditions, for the one card that needs them.
  PhotosLibraryThumbnailLoader? _previews;

  PhotosLibraryThumbnailLoader _coverLoader(
    AccountSession session, {
    String variant = 'thumb',
  }) {
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    final client = OwnerAlbumContentsClient(
      session: session,
      httpClient: widget.httpClient,
      isCurrent: current,
      // Nobody asked for a cover, so it never ends the session.
      onAuthenticationFailure: (_) async {},
    );
    return PhotosLibraryThumbnailLoader(
      accountKey: session.record.accountId,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => client.getAssetThumbnail(
            assetId: assetId,
            variant: variant,
            canSendRequest: canSendRequest,
            isFresh: current,
            transfer: transfer,
          ),
      now: widget.now,
    );
  }

  Widget _page() {
    if (!widget.fillsPage || _coversBar) return _body();
    return RefreshIndicator(
      onRefresh: _pullToRefresh,
      notificationPredicate: (notice) => _onList && notice.depth == 0,
      child: SingleChildScrollView(
        key: const PageStorageKey<String>('owner-albums-scroll'),
        primary: true,
        // A short list can be pulled down as well.
        physics: const AlwaysScrollableScrollPhysics(),
        child: _body(),
      ),
    );
  }

  Widget _body() {
    _offerNewAlbum();
    if (_reviewing) {
      return AlbumSuggestionReview(
        session: widget.session,
        httpClient: widget.httpClient,
        active: (session) => _reviewing && widget.isSessionActive(session),
        cancel: _back,
        open: _showAlbumById,
      );
    }
    final editing = _editing;
    if (_creating || editing != null) return _editor(editing);
    final openAlbum = _openAlbum;
    if (openAlbum != null) {
      // Handed over once: the page keeps it, and any later page reads again.
      final opened = _opened?.id == openAlbum.id ? _opened : null;
      _opened = null;
      return PhotosOpenPage(
        pages: widget.pages,
        path: '/album/${openAlbum.id}',
        child: OwnerAlbumContentsView(
          pages: widget.pages,
          key: ValueKey((ObjectKey(widget.session), openAlbum.id)),
          album: openAlbum,
          session: widget.session,
          httpClient: widget.httpClient,
          isSessionActive: widget.isSessionActive,
          onAuthenticationFailure: widget.onAuthenticationFailure,
          onSignInAgain: widget.onSignInAgain,
          retryDeadline: widget.retryDeadline,
          onRetryAfter: widget.onRetryAfter,
          now: widget.now,
          onMembershipChanged: () => _needsRefresh = true,
          ownerName: _names[openAlbum.owner],
          onLeft: _leftAlbum,
          step: _step,
          copies: widget.copies,
          filledByBackup: widget.filledByBackup,
          fillsPage: widget.fillsPage,
          innerBack: _innerBack,
          focusBackOnOpen:
              _sectionFocus.hasFocus &&
              FocusManager.instance.highlightMode ==
                  FocusHighlightMode.traditional,
          onBack: _returnToAlbums,
          onSeen: () => _sawAlbum(openAlbum.id),
          onCoverChanged: (cover) => _coverChanged(openAlbum.id, cover),
          opened: opened,
          contributions: widget.contributions,
          onEdit: _loading || _loadingMore ? null : () => _edit(openAlbum.id),
        ),
      );
    }
    if (_linkedId != null) return _linkedAlbum();
    final remaining = _remaining;
    if (_leftBehindOpen) {
      return LeftBehindAlbums(
        albums: _leftBehind,
        names: _formerNames,
        session: widget.session,
        httpClient: widget.httpClient,
        isSessionActive: widget.isSessionActive,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onRetryAfter: (delay) {
          widget.onRetryAfter(widget.session, _now.add(delay));
          _watchDeadline();
        },
        onDeleted: (id) => setState(
          () => _leftBehind = [
            for (final album in _leftBehind)
              if (album.id != id) album,
          ],
        ),
        onBack: _closeLeftBehind,
        enabled: remaining == null,
        fillsPage: widget.fillsPage,
      );
    }
    if (_linksOpen) {
      return SharedLinks(
        key: ObjectKey(widget.session),
        session: widget.session,
        httpClient: widget.httpClient,
        isSessionActive: widget.isSessionActive,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onRetryAfter: (delay) {
          widget.onRetryAfter(widget.session, _now.add(delay));
          _watchDeadline();
        },
        thumbnails: _covers ??= _coverLoader(widget.session),
        onChanged: (links) => setState(() => _links = links),
        onBack: _closeLinks,
        enabled: remaining == null,
        fillsPage: widget.fillsPage,
        now: widget.now,
      );
    }
    if (!_started) {
      if (remaining == null) return StubeLoading(label: _says.loading);
      return Padding(
        padding: AlbumPage.inset(context),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(_says.tryLater),
            TextButton(onPressed: null, child: Text(_says.reload)),
          ],
        ),
      );
    }
    if (widget.addAssetIds != null) return _list(remaining);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListenableBuilder(
          listenable: widget.newAlbums ?? const AlwaysStoppedAnimation(0),
          builder: (context, _) => PhotosChoicePills<bool>(
            key: const PageStorageKey('photos-album-lists'),
            choices: const [false, true],
            selected: _shared,
            label: (shared) => shared ? _says.sharedWithMe : _says.mine,
            onSelected: _busy || remaining != null
                ? null
                : (shared) => _showList(shared: shared),
            newCount: widget.addAssetIds != null
                ? null
                : (shared) => widget.newAlbums?.count(shared: shared) ?? 0,
          ),
        ),
        if (widget.reviewSuggestions)
          TextButton(
            focusNode: _reviewButton,
            onPressed: _canRefresh && _error == null
                ? () => setState(() => _reviewing = true)
                : null,
            child: Text(_says.review),
          ),
        _list(remaining),
      ],
    );
  }

  /// The app's own words for [_notLoaded]; the server's problems have theirs.
  ({String title, String? detail})? _own(StubeProblem error) =>
      identical(error, _notLoaded)
      ? (title: _says.notLoaded, detail: null)
      : null;

  Widget _list(Duration? remaining) {
    if (_loading && _albums.isEmpty) {
      return StubeLoading(label: _says.loading);
    }
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final error = _error;
    final ended =
        widget.onSignInAgain != null && photosSignInEnded(widget.session);
    final asksToSignIn =
        widget.onReauthenticate != null &&
        error != null &&
        (error.status == 401 || ended);
    void again() =>
        unawaited(_failedCursor == null ? _loadFirstPage() : _loadNextPage());
    final keeps = widget.onSignInAgain != null;
    final notice = asksToSignIn
        ? PhotosKeptNotice(
            message: _albums.isEmpty
                ? _says.signInToView
                : ViewerWords.of(context).signInToGoOn,
            signIn: (
              label: _says.signInAgain,
              onPressed: widget.onReauthenticate,
            ),
            // Only where content is kept, and an ended sign-in cannot be retried.
            tryAgain: keeps && !ended
                ? (label: _says.tryAgain, onPressed: again)
                : null,
          )
        : keeps &&
              error != null &&
              error.retryAfter == null &&
              _albums.isNotEmpty
        ? PhotosKeptNotice(
            message:
                _own(error)?.title ??
                StubeTexts.ofScreen(context)
                    .problem(
                      error.type,
                      title: error.title,
                      detail: error.detail,
                    )
                    .title,
            isError: true,
            tryAgain: (label: _says.tryAgain, onPressed: again),
          )
        : null;
    // With nothing to show the message stands alone; otherwise it heads the list.
    if (asksToSignIn && _albums.isEmpty) {
      return Padding(
        padding: AlbumPage.inset(context)
            .add(EdgeInsets.symmetric(vertical: tokens.space4)),
        child: notice,
      );
    }
    if (_albums.isEmpty && error != null) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          StubeProblemView(
            problem: error,
            words: _own(error),
            onRetry: _loadFirstPage,
            now: widget.now ?? DateTime.now,
          ),
          if (error.type == 'urn:stube:problem:forbidden')
            TextButton(
              onPressed: remaining == null ? _loadFirstPage : null,
              child: Text(_says.reload),
            ),
        ],
      );
    }
    final query = _filter.text.trim().toLowerCase();
    final matches = _matches(query);
    if (_sortByName) {
      matches.sort((a, b) {
        final order = a.title.toLowerCase().compareTo(b.title.toLowerCase());
        return order == 0 ? a.id.compareTo(b.id) : order;
      });
    }
    final featured = _featured(matches, query);
    final list = AlbumPage.rows(
      context,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_loading) StubeLoading(label: _says.refreshing),
          if (_loadingMore) StubeLoading(label: _says.loadingMore),
          if (notice != null)
            Padding(padding: AlbumPage.inset(context), child: notice),
          if (widget.newAlbum == null && error == null && !_shared)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: Padding(
                padding: EdgeInsetsDirectional.only(start: tokens.space2),
                child: TextButton.icon(
                  focusNode: _newAlbum,
                  onPressed: _canStartAlbum ? _startAlbum : null,
                  icon: const Icon(Icons.add),
                  label: Text(_says.newAlbum),
                ),
              ),
            ),
          if (widget.addAssetIds == null) ...[
            const Divider(height: 1),
            if (!_shared)
              for (final (title, open) in [
                if (_hasPeople) (PeopleWords.of(context).title, _openPeople),
                if (_hasMap) (MapWords.of(context).title, _openMap),
              ]) ...[
                ListTile(
                  contentPadding: AlbumPage.inset(context),
                  title: Text(title),
                  trailing: const Icon(Icons.chevron_right),
                  onTap: open,
                ),
                const Divider(height: 1),
              ],
            // Keeps its place without a card, so what is typed below keeps focus.
            featured == null ? const SizedBox.shrink() : _featureCard(featured),
            _heading(error),
            if (_showFilter)
              Padding(
                padding: AlbumPage.inset(context),
                child: _albumFilter(query, matches),
              ),
          ] else
            Padding(
              padding: EdgeInsetsDirectional.only(end: tokens.space2),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  if (_showFilter)
                    Expanded(
                      child: Padding(
                        padding: EdgeInsetsDirectional.only(
                          start: tokens.space5,
                        ),
                        child: _albumFilter(query, matches),
                      ),
                    ),
                  if (_listed.length > 1 || _sortByName)
                    IconButton(
                      tooltip: _sortByName
                          ? _says.showRecentFirst
                          : _says.sortByName,
                      icon: Icon(
                        _sortByName ? Icons.undo : Icons.sort_by_alpha,
                      ),
                      onPressed: _busy
                          ? null
                          : () => setState(() => _sortByName = !_sortByName),
                    ),
                  _refreshButton(error),
                ],
              ),
            ),
          // What is not loaded yet cannot be found, so say how far it looked.
          if (query.isNotEmpty && _nextCursor != null)
            Padding(
              padding: AlbumPage.inset(context),
              child: Semantics(
                liveRegion: true,
                child: Text(_says.matchesOf(_listed.length)),
              ),
            ),
          if (_listed.isEmpty)
            _shared
                ? StubeEmptyState(
                    title: _says.nothingShared,
                    description: _says.nothingSharedMeaning,
                  )
                : StubeEmptyState(
                    title: _says.noAlbums,
                    description: _says.noAlbumsMeaning,
                  ),
          if (_listed.isNotEmpty && matches.isEmpty)
            Padding(
              padding: AlbumPage.inset(context),
              child: Semantics(liveRegion: true, child: Text(_says.noMatch)),
            ),
          if (widget.addAssetIds != null)
            for (final album in matches)
              if (_mayAddTo(album))
                ListTile(
                  key: ObjectKey(album),
                  title: Text(album.title),
                  subtitle: _addingTo != album.id
                      ? _albumSubtitle(album)
                      : _busy
                      ? StubeLoading(
                          label: _says.adding(widget.addAssetIds!.length),
                        )
                      : Semantics(
                          liveRegion: true,
                          child: Text(_notice!(_says)),
                        ),
                  trailing: TextButton(
                    onPressed:
                        _busy || _loading || _loadingMore || remaining != null
                        ? null
                        : album.role == 'owner'
                        ? () => _add(album)
                        : () => _ask(album),
                    child: Text(
                      _says.add,
                      semanticsLabel: _says.addTo(
                        album.title,
                        album.description.trim(),
                      ),
                    ),
                  ),
                ),
          if (widget.addAssetIds == null) ...[
            _grid([
              for (final album in matches)
                if (!identical(album, featured)) album,
            ]),
          ],
          if (_targetsFailed && widget.addAssetIds != null) ...[
            Text(_says.sharedNotLoaded),
            TextButton(onPressed: _loadTargets, child: Text(_says.tryAgain)),
          ],
          if (error != null && notice == null)
            StubeProblemView(
              problem: error,
              words: _own(error),
              onRetry: _failedFirstPage ? _loadFirstPage : _loadNextPage,
              now: widget.now ?? DateTime.now,
            ),
          if (error == null &&
              remaining == null &&
              !_busy &&
              !_loading &&
              !_loadingMore &&
              (_nextCursor != null || _failedCursor != null))
            TextButton(onPressed: _loadNextPage, child: Text(_says.loadMore)),
          if (_links.isNotEmpty &&
              !_shared &&
              query.isEmpty &&
              widget.addAssetIds == null)
            ListTile(
              focusNode: _linksEntry,
              contentPadding: AlbumPage.inset(context),
              title: Text(
                '${ViewerWords.of(context).sharedLinks} (${_links.length})',
              ),
              textColor: Theme.of(context).colorScheme.onSurfaceVariant,
              trailing: const Icon(Icons.chevron_right),
              onTap: _openLinks,
            ),
          if (_leftBehind.isNotEmpty &&
              !_shared &&
              query.isEmpty &&
              widget.addAssetIds == null)
            ListTile(
              focusNode: _leftBehindEntry,
              contentPadding: AlbumPage.inset(context),
              title: Text('${_says.leftBehind} (${_leftBehind.length})'),
              textColor: Theme.of(context).colorScheme.onSurfaceVariant,
              trailing: const Icon(Icons.chevron_right),
              onTap: _openLeftBehind,
            ),
        ],
      ),
    );
    return StubeFilterField.withEscape(
      controller: _filter,
      enabled: !_busy,
      onChanged: () => setState(() {}),
      child: list,
    );
  }
}
