import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_add.dart';
import 'album_contributions.dart';
import 'album_cover_header.dart';
import 'album_cover_sheet.dart';
import 'album_page.dart';
import 'album_selection.dart';
import 'album_share_view.dart';
import 'owner_albums_section.dart';
import 'photo_capture_time.dart';
import 'photos_archive_save.dart';
import 'photos_kept_notice.dart';
import 'photos_library_still_preview.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_open_page.dart';
import 'photos_people_initials.dart';
import 'photos_search_albums_controller.dart' show albumCoverAssetId;
import 'photos_selection_action.dart' show PhotosSelectionKind;
import 'photos_send_copy.dart';
import 'photos_share_several_panel.dart';
import 'photos_sheet_over.dart';
import 'photos_video_page.dart';
import 'shared_album_leave.dart';
import 'texts/album_page_words.dart';
import 'texts/album_words.dart';
import 'texts/library_words.dart';
import 'texts/viewer_words.dart';

/// What an album's page does as soon as its contents are there, asked for from the album's menu.
enum AlbumStep {
  /// Adds photos to the album.
  add,

  /// Opens who it is shared with.
  share,

  /// Asks whether to leave a shared album.
  leave,
}

/// Lets a host's Back close what is open inside an album or the album picker first.
class AlbumInnerBack {
  /// Set by the view inside.
  bool Function()? step;

  /// Goes back one step inside, or holds a Back that has to wait. False when nothing is open
  /// inside, so the host takes the Back itself.
  bool close() => step?.call() ?? false;
}

/// A session-scoped view of one album's contents. Only its owner gets the actions that change it.
class OwnerAlbumContentsView extends StatefulWidget {
  /// Creates the contents view for a deliberately selected album.
  const OwnerAlbumContentsView({
    required this.album,
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.retryDeadline,
    required this.onRetryAfter,
    required this.onBack,
    this.onSignInAgain,
    this.onSeen,
    this.opened,
    this.onEdit,
    this.focusBackOnOpen = false,
    this.step,
    this.onMembershipChanged,
    this.onCoverChanged,
    this.ownerName,
    this.onLeft,
    this.copies,
    this.filledByBackup,
    this.contributions = const CoreAlbumContributions(),
    this.fillsPage = false,
    this.innerBack,
    this.backLabel,
    this.now,
    this.pages,
    super.key,
  });

  /// Hears which album or photo is open; none when null.
  final PhotosOpenPages? pages;

  /// The album selected from this session's lists.
  final PhotosAlbumSummary album;

  /// The account and server whose data is displayed.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests and auth callbacks still belong to this session.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Asks the person to sign in again after something they opened was refused, or signs them
  /// out if the sign-in has ended. Without it, [onAuthenticationFailure] is told instead.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// AppRoot-owned retry deadline for this canonical server/account.
  final DateTime? Function(AccountSession session) retryDeadline;

  /// Remembers a server Retry-After for this account and server.
  final void Function(AccountSession session, DateTime deadline) onRetryAfter;

  /// Returns to the owner list.
  final VoidCallback onBack;

  /// The server took it that the album was seen, so nothing in it is new.
  final VoidCallback? onSeen;

  /// The album's detail where the caller just read it to open this page.
  final PhotosAlbum? opened;

  /// Opens the owner list's revision-checked editor.
  final VoidCallback? onEdit;

  /// Carry keyboard focus from the album list into its contents.
  final bool focusBackOnOpen;

  /// What to do as soon as the contents are there, where the person may do it.
  final AlbumStep? step;

  /// Requests fresh counts and permissions when the member returns.
  final VoidCallback? onMembershipChanged;

  /// The server took a new cover, the global id of which is given; the album list shows it.
  final void Function(String? cover)? onCoverChanged;

  /// The name of the person who shared the album, when it is known.
  final String? ownerName;

  /// Called when the person left an album that was shared with them. Without it leaving is not
  /// offered.
  final VoidCallback? onLeft;

  /// Saves an opened photo to the device. Without it, or without its saver, saving is not offered.
  final PhotosSendCopyService? copies;

  /// Whether this device's backup puts new photos into an album; null where there is none.
  final Future<bool> Function(String album)? filledByBackup;

  /// Who may add to this album and who added what.
  final AlbumContributions contributions;

  /// Whether the view has the height of a page to itself and scrolls on its own. Otherwise it
  /// lies in a page that scrolls.
  final bool fillsPage;

  /// What the page's Back says it returns to; the album list unless a search opened the album.
  final String? backLabel;

  /// Lets the host close what is open inside the album before the album itself.
  final AlbumInnerBack? innerBack;

  /// Clock used by retry countdowns; apps use wall time.
  final DateTime Function()? now;

  @override
  State<OwnerAlbumContentsView> createState() => _OwnerAlbumContentsViewState();
}

class _OwnerAlbumContentsViewState extends State<OwnerAlbumContentsView> {
  static const _pageSize = 50;
  bool _favouritesOnly = false;
  final _assets = <PhotosTimelineBucketItem>[];
  final _thumbnails = <String, ImageProvider>{};

  /// Reads the larger rendition of the cover, for the header of a phone.
  PhotosLibraryThumbnailLoader? _cover;
  final _requestedThumbnails = <String, int>{};
  // Kept through same-view access resets, then discarded with this view.
  final _deniedBeforePageRequest = <String, int>{};
  final _previewDeniedAssets = <String, int>{};
  final _deniedThumbnailThroughPageRequest = <String, int>{};
  final _awaitingThumbnailAuthorization = <String>{};
  final _deferredThumbnails =
      <
        String,
        ({PhotosTimelineBucketItem asset, int generation, int pageRequestId})
      >{};
  bool _loading = true;
  bool _loadingMore = false;
  bool _waitingForDeadline = false;
  bool _hasLoadedContents = false;
  bool _showDescription = false;
  bool _accessLost = false;

  /// Whether something in this album was refused until the person signs in again.
  bool _signInNeeded = false;
  bool _sharing = false;

  /// Whether the person is asked to leave the shared album.
  bool _leaving = false;

  /// Whether the shares are being ended now; nothing closes the question meanwhile.
  bool _leaveRunning = false;
  String? _nextCursor;
  String? _failedCursor;
  bool _failedFirstPage = false;
  StubeProblem? _error;
  int _generation = 0;
  int _pageRequestId = 0;
  Timer? _deadlineTimer;
  final _gridFocus = FocusNode(skipTraversal: true);
  final _albumsBack = FocusNode();
  final _shareButton = FocusNode();
  final _gridScroller = StubeMediaGridScroller();

  /// As many as one request about several photos takes.
  static const _selectionLimit = 500;

  /// The photos being chosen; null while a tap opens a photo.
  Set<String>? _chosen;

  /// The chosen photos being shared.
  List<PhotosSendItem>? _sharingChosen;

  /// The chosen photos being saved as a ZIP.
  List<String>? _savingChosen;

  /// Whether the person is asked to take the chosen photos out, and whether that is running.
  bool _askingRemoval = false;
  bool _removingChosen = false;
  String Function(AlbumPageWords says)? _removalProblem;

  /// The page that chooses another album for the chosen photos.
  Route<void>? _pickerRoute;

  /// The photo whose own menu asked for a share or a removal, beside the chosen ones.
  String? _single;

  late AlbumStep? _step = widget.step;
  final _pickerBack = AlbumInnerBack();

  /// Holds the keyboard while photos are chosen, so Escape ends it.
  final _cancelSelection = FocusNode();

  /// The space the grid has, to tell whether the window changed behind a photo.
  BoxConstraints? _gridSpace;

  /// The photo open in the viewer, over this page.
  PhotosTimelineBucketItem? _viewed;
  Route<void>? _viewerRoute;

  /// Rebuilds the viewer, which lies on a page of its own.
  final _viewerChanges = ValueNotifier<int>(0);
  final _viewerOwnership = ValueNotifier<int>(0);

  /// The photo in the viewer and the others by their distance from it, from when the album last
  /// held it.
  List<String> _around = const [];

  /// Reads the album again after a removal.
  Future<void>? _reload;

  /// Whether the person asked for the photo after the last loaded one.
  bool _advance = false;
  Route<void>? _videoRoute;

  /// The video open on its page.
  String? _videoId;
  Route<AlbumText>? _addRoute;
  Route<void>? _coverRoute;

  /// The cover as this page changed it, until the caller's [OwnerAlbumContentsView.album]
  /// says something else.
  ({String? id})? _coverNow;
  String? get _coverId =>
      _coverNow == null ? widget.album.cover : _coverNow!.id;

  /// What happened to photos, worded where it is shown.
  String Function(BuildContext context)? _removalNotice;

  /// Who can see the album, when the account may add to it.
  AlbumAudience? _audience;

  /// Whether [_audience] is what the last read said. An older answer still
  /// says whether the person may add, but not who sees the album.
  bool _audienceCurrent = false;
  int _audienceReads = 0;

  /// Whether sharing was open, after which the list's word on it is old.
  bool _sharingSeen = false;

  /// The account that added each loaded photo; empty where the server does not say.
  final _addedBy = <String, String>{};

  /// The household's names by account id, once they were read.
  Map<String, String>? _names;
  bool _readingNames = false;

  DateTime get _now => widget.now?.call() ?? DateTime.now();
  DateTime? get _activeDeadline => widget.retryDeadline(widget.session);
  Duration? get _remaining {
    final deadline = _activeDeadline;
    return deadline == null || !deadline.isAfter(_now)
        ? null
        : deadline.difference(_now);
  }

  /// [OwnerAlbumContentsView.opened], until the first page used it.
  late PhotosAlbum? _opened = widget.opened;

  /// The loaded photos that are new to the person.
  final _new = <String>{};

  /// The look [_new] counts from, sent back so that the visit keeps it.
  String? _newSince;
  bool? _neverOpened;
  int _newCount = 0;

  @override
  void initState() {
    super.initState();
    widget.innerBack?.step = _closeInner;
    if (widget.focusBackOnOpen) _albumsBack.requestFocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (_remaining != null) {
        setState(() {
          _loading = false;
          _waitingForDeadline = true;
        });
        _watchDeadline();
      } else {
        unawaited(_loadPage());
      }
    });
  }

  @override
  void dispose() {
    for (final page in <Route<Object?>>[
      ?_coverRoute,
      ?_videoRoute,
      ?_addRoute,
      ?_pickerRoute,
    ]) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (page.isActive) page.navigator?.removeRoute(page);
      });
    }
    _gridFocus.dispose();
    _albumsBack.dispose();
    _shareButton.dispose();
    _cancelSelection.dispose();
    ++_generation;
    _deadlineTimer?.cancel();
    _cover?.dispose();
    // An open viewer retires and leaves with the page it was opened from.
    _viewerOwnership
      ..value += 1
      ..dispose();
    _viewerChanges.dispose();
    super.dispose();
  }

  bool _current(int generation) =>
      mounted &&
      generation == _generation &&
      widget.isSessionActive(widget.session);

  void _watchDeadline() {
    if (!mounted) return;
    _deadlineTimer?.cancel();
    if (_remaining == null) {
      _resumeDeferredThumbnails();
      return;
    }
    _deadlineTimer = Timer.periodic(const Duration(seconds: 1), (timer) {
      if (!mounted) return timer.cancel();
      setState(() {});
      if (_remaining == null) {
        timer.cancel();
        _resumeDeferredThumbnails();
      }
    });
  }

  void _resumeDeferredThumbnails() {
    if (!mounted || _remaining != null || _deferredThumbnails.isEmpty) return;
    final deferred = _deferredThumbnails.values.toList();
    _deferredThumbnails.clear();
    for (final request in deferred) {
      if (!_currentThumbnailAttempt(
        request.asset,
        request.generation,
        request.pageRequestId,
      )) {
        if (_requestedThumbnails[request.asset.id] == request.pageRequestId) {
          _requestedThumbnails.remove(request.asset.id);
        }
        continue;
      }
      if (_requestedThumbnails[request.asset.id] == request.pageRequestId) {
        _requestedThumbnails.remove(request.asset.id);
      }
      unawaited(
        _loadThumbnail(
          request.asset,
          request.generation,
          pageRequestId: request.pageRequestId,
        ),
      );
    }
  }

  /// The album's detail, read once for a first page: who sees it and the time
  /// to mark it seen with. The photos do not wait for it.
  ({Future<PhotosAlbum> album, Future<DateTime?> seenThrough}) _readDetail() {
    final session = widget.session;
    final isSessionActive = widget.isSessionActive;
    final opened = _opened;
    _opened = null;
    final watch = Stopwatch()..start();
    final album = opened != null
        ? Future.value(opened)
        : OwnerAlbumContentsClient(
            session: session,
            httpClient: widget.httpClient,
            isCurrent: () => isSessionActive(session),
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ).album(widget.album.id);
    return (
      album: album,
      // Read alongside the photos, it may be answered after them: taking off
      // the time it took leaves what arrived meanwhile new. A server without
      // marks sends no time, and a failure is told by the photos.
      seenThrough: album.then(
        (detail) => detail.readAt?.subtract(
          opened == null ? watch.elapsed : Duration.zero,
        ),
        onError: (Object _) => null,
      ),
    );
  }

  /// Sent even when the person has already gone back: they saw the photos.
  Future<void> _markSeen(Future<DateTime?> seenThrough) async {
    final session = widget.session;
    final isSessionActive = widget.isSessionActive;
    final onSeen = widget.onSeen;
    final httpClient = widget.httpClient;
    final onAuthenticationFailure = widget.onAuthenticationFailure;
    final albumId = widget.album.id;
    try {
      final through = await seenThrough;
      if (through == null) return;
      await OwnerAlbumContentsClient(
        session: session,
        httpClient: httpClient,
        isCurrent: () => isSessionActive(session),
        onAuthenticationFailure: onAuthenticationFailure,
      ).markAlbumSeen(albumId, through);
      onSeen?.call();
    } on Object {
      // The mark stays until the album is opened again.
    }
  }

  /// A page of photos. The visit's later first pages count what is new from
  /// the same look, or from now on where the server no longer takes it.
  Future<PhotosAlbumAssetPage> _listAssets(
    OwnerAlbumContentsClient client,
    String? cursor,
  ) async {
    Future<PhotosAlbumAssetPage> read(String? newSince) =>
        client.listAlbumAssets(
          albumId: widget.album.id,
          cursor: cursor,
          limit: _pageSize,
          newSince: newSince,
        );
    final since = cursor == null ? _newSince : null;
    try {
      return await read(since);
    } on StubeProblem catch (problem) {
      final errors = problem.extensions['errors'];
      final refused =
          since != null &&
          errors is List &&
          errors.any((e) => e is Map && e['pointer'] == '/new_since');
      if (!refused) rethrow;
      _newSince = null;
      return read(null);
    }
  }

  void _countNew(PhotosAlbumTotals? totals) {
    _neverOpened ??= totals?.neverOpened;
    _newSince ??= totals?.newSince;
    _newCount = totals?.new_ ?? 0;
  }

  /// What the header says is new, for the length of the visit.
  String? get _newLabel => _accessLost
      ? null
      : AlbumWords.of(context)
            .newWords(neverOpened: _neverOpened ?? false, count: _newCount);

  Future<void> _loadPage({String? cursor, bool replace = true}) async {
    if (_remaining != null) {
      setState(() {
        _loading = false;
        _waitingForDeadline = true;
      });
      _watchDeadline();
      return;
    }
    if (_loading && (_assets.isNotEmpty || _hasLoadedContents)) return;
    final detail = cursor == null ? _readDetail() : null;
    if (detail != null) unawaited(_readAudience(detail.album));
    final generation = _generation;
    final pageRequestId = ++_pageRequestId;
    setState(() {
      _loading = true;
      _loadingMore = !replace && _assets.isNotEmpty;
      _waitingForDeadline = false;
      _error = null;
    });
    try {
      final client = OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current(generation),
        onAuthenticationFailure: widget.onAuthenticationFailure,
      );
      final page = await _listAssets(client, cursor);
      if (!_current(generation)) return;
      final pageCandidates = page.items.where((item) {
        final previewDeniedAt = _previewDeniedAssets[item.id];
        if (previewDeniedAt != null && pageRequestId <= previewDeniedAt) {
          return false;
        }
        final deniedAt = _deniedBeforePageRequest[item.id];
        final attemptFence = _deniedThumbnailThroughPageRequest[item.id];
        return (deniedAt == null || pageRequestId > deniedAt) &&
            (attemptFence == null || pageRequestId > attemptFence);
      }).toList();
      final knownIds = replace
          ? <String>{}
          : _assets.map((item) => item.id).toSet();
      final newItems = pageCandidates
          .where((item) => knownIds.add(item.id))
          .toList();
      final awaitingThumbnails = newItems
          .where(
            (item) =>
                _deniedBeforePageRequest.containsKey(item.id) ||
                _previewDeniedAssets.containsKey(item.id) ||
                _deniedThumbnailThroughPageRequest.containsKey(item.id),
          )
          .map((item) => item.id)
          .toSet();
      final thumbnailGeneration = replace ? ++_generation : _generation;
      setState(() {
        if (replace) {
          _assets
            ..clear()
            ..addAll(newItems);
          _addedBy.clear();
          // Where a refusal keeps pictures, those still listed stay until their new ones arrive.
          final staying = _keeps
              ? knownIds.difference(awaitingThumbnails)
              : const <String>{};
          _thumbnails.removeWhere((id, _) => !staying.contains(id));
          _requestedThumbnails.clear();
          _deferredThumbnails.clear();
          _awaitingThumbnailAuthorization
            ..clear()
            ..addAll(awaitingThumbnails);
        } else {
          _assets.addAll(newItems);
          _awaitingThumbnailAuthorization.addAll(awaitingThumbnails);
        }
        _addedBy.addAll(widget.contributions.addedBy(page));
        if (replace) _new.clear();
        _new.addAll([
          for (final item in page.items)
            if (item.new_ ?? false) item.id,
        ]);
        if (cursor == null) _countNew(page.totals);
        _hasLoadedContents = true;
        _error = null;
        _accessLost = false;
        _signInNeeded = false;
        _loading = false;
        _loadingMore = false;
        _nextCursor = page.nextCursor;
        _failedCursor = null;
        _failedFirstPage = false;
      });
      for (final asset in newItems) {
        unawaited(
          _loadThumbnail(
            asset,
            thumbnailGeneration,
            pageRequestId: pageRequestId,
          ),
        );
      }
      if (_addedBy.isNotEmpty) unawaited(_loadNames());
      _pageArrived(repeated: page.nextCursor == cursor);
      if (detail != null) unawaited(_markSeen(detail.seenThrough));
    } on Object catch (error) {
      if (!_current(generation)) return;
      final problem = error is StubeProblem
          ? error
          : error is http.ClientException || error is TimeoutException
          ? _noAnswer
          : _notLoaded;
      final accessLost =
          _ended ||
          problem.type == 'urn:stube:problem:forbidden' ||
          problem.type == 'urn:stube:problem:not-found' ||
          problem.status == 401 && !_refusal(problem) ||
          problem.status == 403 ||
          problem.status == 404;
      if (accessLost) {
        _clearContents();
        // A share that ended also leaves the list this album was opened from.
        if (!_owned) widget.onMembershipChanged?.call();
      }
      final retryAfter = problem.retryAfter;
      if (retryAfter != null && retryAfter > Duration.zero) {
        widget.onRetryAfter(widget.session, _now.add(retryAfter));
        WidgetsBinding.instance.addPostFrameCallback((_) => _watchDeadline());
      }
      setState(() {
        _accessLost = accessLost;
        _error = problem;
        _loading = false;
        _loadingMore = false;
        if (accessLost) {
          _nextCursor = null;
          _failedCursor = null;
          _failedFirstPage = false;
        } else if (cursor == null) {
          _failedFirstPage = true;
          _failedCursor = null;
        } else {
          _failedFirstPage = false;
          _failedCursor = cursor;
        }
      });
    }
  }

  /// The header's cover: the preview, else the thumbnail of the same picture among the
  /// loaded ones.
  ImageProvider? _coverPicture() {
    var key = _coverId;
    // Without a cover the album shows its first photo.
    if (key == null && _hasLoadedContents && _assets.isNotEmpty) {
      key = _assets
          .firstWhere((a) => a.kind == 'photo', orElse: () => _assets.first)
          .id;
    }
    final id = albumCoverAssetId(key);
    if (id == null || _accessLost || _previewDeniedAssets.containsKey(id)) {
      return null;
    }
    final item = _coverItem(id);
    final loader = _cover ??= _coverLoader();
    if (_remaining == null) loader.demand(item);
    final preview = loader.failureFor(item) == null
        ? loader.imageFor(item)
        : null;
    return preview ?? _thumbnails[key];
  }

  PhotosTimelineBucketItem _coverItem(String id) => PhotosTimelineBucketItem(
    archived: false,
    favourite: false,
    hasMotion: false,
    id: id,
    kind: 'image',
    takenLocal: '',
    thumbV: '',
  );

  PhotosLibraryThumbnailLoader _coverLoader() {
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    final client = OwnerAlbumContentsClient(
      session: session,
      httpClient: widget.httpClient,
      isCurrent: current,
      // An album without loaded pictures has nothing else to report it.
      onAuthenticationFailure: widget.onAuthenticationFailure,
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
            variant: 'preview',
            canSendRequest: canSendRequest,
            isFresh: current,
            transfer: transfer,
          ),
      now: widget.now,
    )..addListener(() {
      // A demand made while building may answer at once.
      WidgetsBinding.instance
        ..addPostFrameCallback((_) {
          if (mounted) setState(() {});
        })
        ..ensureVisualUpdate();
    });
  }

  /// Who sees the album, from [detail] where it is being read already.
  Future<void> _readAudience([Future<PhotosAlbum>? detail]) async {
    final session = widget.session;
    final read = ++_audienceReads;
    bool current() =>
        mounted &&
        read == _audienceReads &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    AlbumAudience? audience;
    try {
      final client = OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      );
      audience = await widget.contributions.audience(
        () => detail ?? client.album(widget.album.id),
      );
    } on Object {
      // Nothing is claimed about who sees it; what the person may do stays.
      if (current()) setState(() => _audienceCurrent = false);
      return;
    }
    if (!current()) return;
    setState(() {
      _audience = audience;
      _audienceCurrent = audience != null;
    });
    // They are named under the cover.
    if (audience != null && audience.accounts.isNotEmpty) {
      unawaited(_loadNames());
    }
  }

  Future<void> _loadNames() async {
    if (_names != null || _readingNames) return;
    _readingNames = true;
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
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).listMembers();
      if (!current()) return;
      setState(
        () => _names = {
          for (final member in members) member.id: member.displayName,
        },
      );
    } on Object {
      // Without the list nobody is named; the next read of the album asks again.
    } finally {
      _readingNames = false;
    }
  }

  bool _mine(String assetId) =>
      _addedBy[assetId] == widget.session.record.accountId;

  /// Who added the photo, in words. An owner's own photos carry none.
  ViewerText? _attribution(String assetId) {
    final adder = _addedBy[assetId];
    if (adder == null) return null;
    if (_mine(assetId)) return _owned ? null : (says) => says.addedByYou;
    final names = _names;
    return names == null ? null : (says) => says.addedBy(names[adder]);
  }

  ViewerText _removalQuestion(PhotosTimelineBucketItem asset) {
    final adder = _addedBy[asset.id];
    final names = _names;
    return (says) => says.removalQuestion(
      album: widget.album.title,
      video: asset.kind == 'video',
      clip: asset.hasMotion,
      others: adder != null && !_mine(asset.id),
      names: names != null,
      adder: names?[adder],
    );
  }

  /// Whether photos can be put into this album from here.
  bool get _mayAdd => switch (_audience) {
    null => false,
    _ => widget.album.role == 'contributor' || _owned,
  };

  Future<void> _openAdd() async {
    if (_addRoute != null || !widget.isSessionActive(widget.session)) return;
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    var sent = false;
    final route = MaterialPageRoute<AlbumText>(
      builder: (_) => AlbumAddPage(
        album: widget.album,
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        retryDeadline: () => widget.retryDeadline(session),
        onRetryAfter: (deadline) {
          widget.onRetryAfter(session, deadline);
          _watchDeadline();
        },
        contributions: widget.contributions,
        onSent: () => sent = true,
        now: () => _now,
      ),
    );
    _addRoute = route;
    final notice = await Navigator.of(context).push(route);
    _addRoute = null;
    if (!sent || !current()) return;
    widget.onMembershipChanged?.call();
    setState(() {
      _clearContents();
      _removalNotice = notice == null
          ? null
          : (context) => notice(AlbumWords.of(context));
    });
    unawaited(_loadPage());
  }

  Future<void> _loadThumbnail(
    PhotosTimelineBucketItem asset,
    int generation, {
    required int pageRequestId,
  }) async {
    if (!_currentThumbnailAttempt(asset, generation, pageRequestId) ||
        _requestedThumbnails[asset.id] == pageRequestId) {
      return;
    }
    _requestedThumbnails[asset.id] = pageRequestId;
    if (_remaining != null) {
      _deferThumbnail(asset, generation, pageRequestId);
      return;
    }
    try {
      final stream =
          await OwnerAlbumContentsClient(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: () =>
                _currentThumbnailAttempt(asset, generation, pageRequestId),
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ).getAssetThumbnail(
            assetId: asset.id,
            variant: 'thumb',
            version: asset.thumbV,
            canSendRequest: () =>
                _remaining == null &&
                _currentThumbnailAttempt(asset, generation, pageRequestId),
          );
      if (!_currentThumbnailAttempt(asset, generation, pageRequestId)) {
        await _discardStream(stream);
        return;
      }
      final bytes = BytesBuilder(copy: false);
      await for (final chunk in stream) {
        if (!_currentThumbnailAttempt(asset, generation, pageRequestId)) {
          return;
        }
        bytes.add(chunk);
      }
      if (!_currentThumbnailAttempt(asset, generation, pageRequestId)) {
        return;
      }
      setState(() {
        _deniedBeforePageRequest.remove(asset.id);
        _previewDeniedAssets.remove(asset.id);
        _awaitingThumbnailAuthorization.remove(asset.id);
        _thumbnails[asset.id] = MemoryImage(bytes.takeBytes());
      });
    } on OwnerAlbumThumbnailRequestDeferred {
      _deferThumbnail(asset, generation, pageRequestId);
    } on Object catch (error) {
      if (!_currentThumbnailAttempt(asset, generation, pageRequestId)) return;
      final problem = error is StubeProblem ? error : null;
      if (problem == null) return;
      if (_ended || _refusal(problem)) {
        _requestedThumbnails.remove(asset.id);
        setState(() {
          if (_ended) {
            _clearContents();
            _accessLost = true;
          }
          _loading = false;
          _loadingMore = false;
          _waitingForDeadline = false;
          _error = problem;
        });
      } else if (problem.type == 'urn:stube:problem:derivative-unavailable' &&
          problem.status == 404) {
        // The authorized asset exists; only this derived representation is pending.
        // Keep any prior authorization quarantine until a successful thumbnail read.
      } else if (problem.status == 401 ||
          problem.status == 403 ||
          problem.status == 404 ||
          problem.type == 'urn:stube:problem:forbidden' ||
          problem.type == 'urn:stube:problem:not-found') {
        if (problem.status == 401) {
          setState(() {
            _clearContents();
            _loading = false;
            _loadingMore = false;
            _waitingForDeadline = false;
            _accessLost = true;
            _error = problem;
          });
        } else {
          _deniedBeforePageRequest[asset.id] = _pageRequestId;
          _fenceThumbnailAttempts(asset.id);
          final thumbnail = _thumbnails.remove(asset.id);
          if (thumbnail is MemoryImage) unawaited(_evictImage(thumbnail));
          setState(() {
            if (_viewed?.id == asset.id) _removalNotice = _goneNotice;
            _awaitingThumbnailAuthorization.remove(asset.id);
            _assets.removeWhere((item) => item.id == asset.id);
            if (_requestedThumbnails[asset.id] == pageRequestId) {
              _requestedThumbnails.remove(asset.id);
            }
            _deferredThumbnails.remove(asset.id);
          });
        }
      } else if (problem.retryAfter case final delay?
          when delay > Duration.zero) {
        widget.onRetryAfter(widget.session, _now.add(delay));
        WidgetsBinding.instance.addPostFrameCallback((_) => _watchDeadline());
        if (mounted) setState(() {});
      }
    }
  }

  bool _currentThumbnailAttempt(
    PhotosTimelineBucketItem asset,
    int generation,
    int pageRequestId,
  ) {
    final previewDeniedAt = _previewDeniedAssets[asset.id];
    final thumbnailDeniedAt = _deniedBeforePageRequest[asset.id];
    return _current(generation) &&
        (previewDeniedAt == null || pageRequestId > previewDeniedAt) &&
        (thumbnailDeniedAt == null || pageRequestId > thumbnailDeniedAt) &&
        pageRequestId > (_deniedThumbnailThroughPageRequest[asset.id] ?? -1);
  }

  void _deferThumbnail(
    PhotosTimelineBucketItem asset,
    int generation,
    int pageRequestId,
  ) {
    if (!_currentThumbnailAttempt(asset, generation, pageRequestId)) {
      if (_requestedThumbnails[asset.id] == pageRequestId) {
        _requestedThumbnails.remove(asset.id);
      }
      return;
    }
    if (_remaining == null) {
      if (_requestedThumbnails[asset.id] == pageRequestId) {
        _requestedThumbnails.remove(asset.id);
      }
      unawaited(
        _loadThumbnail(asset, generation, pageRequestId: pageRequestId),
      );
      return;
    }
    _deferredThumbnails[asset.id] = (
      asset: asset,
      generation: generation,
      pageRequestId: pageRequestId,
    );
    _watchDeadline();
  }

  bool _matchesFilter(PhotosTimelineBucketItem asset) =>
      !_favouritesOnly || asset.favourite;

  bool _eligible(PhotosTimelineBucketItem asset) =>
      _matchesFilter(asset) &&
      asset.kind == 'photo' &&
      !_awaitingThumbnailAuthorization.contains(asset.id) &&
      !_previewDeniedAssets.containsKey(asset.id) &&
      !_deniedBeforePageRequest.containsKey(asset.id);

  @override
  void setState(VoidCallback fn) {
    if (_viewed case final viewed? when _holds(viewed)) {
      _around = _nearestFirst(viewed.id);
    }
    super.setState(fn);
    // At once: the next page can bring the same photo back before a frame is built.
    if (_viewed case final viewed? when !_holds(viewed)) {
      if (!_accessLost && !_assets.any((item) => item.id == viewed.id)) {
        _removalNotice ??= _goneNotice;
      }
      _viewerOwnership.value++;
    }
    _viewerChanges.value++;
  }

  List<String> _nearestFirst(String id) {
    final ids = [
      for (final item in _assets)
        if (item.id == id || _eligible(item)) item.id,
    ];
    final at = ids.indexOf(id);
    if (at < 0) return [id];
    return [
      id,
      for (var step = 1; step < ids.length; step++) ...[
        if (at + step < ids.length) ids[at + step],
        if (at - step >= 0) ids[at - step],
      ],
    ];
  }

  /// Whether the album still shows this very picture.
  bool _holds(PhotosTimelineBucketItem asset) =>
      _assets.any((item) => item.id == asset.id && item.thumbV == asset.thumbV);

  @override
  void didUpdateWidget(OwnerAlbumContentsView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.album.cover != oldWidget.album.cover) _coverNow = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _viewerChanges.value++;
    });
  }

  PhotosLibraryStillOrder _viewedOrder(PhotosTimelineBucketItem viewed) =>
      PhotosLibraryStillOrder(
        _assets.where(_eligible).toList(),
        viewed,
        moreAfter: _nextCursor != null,
        totalKnown: _nextCursor == null,
      );

  bool _moveViewer(PhotosLibraryStillDirection direction) {
    final viewed = _viewed;
    if (viewed == null || !_current(_generation)) return false;
    final order = _viewedOrder(viewed);
    final target = switch (direction) {
      _ when order.index < 0 => null,
      PhotosLibraryStillDirection.previous => order.previous,
      PhotosLibraryStillDirection.next => order.next,
      PhotosLibraryStillDirection.first => order.stills.first,
      PhotosLibraryStillDirection.last => order.stills.last,
    };
    if (target == null) {
      if (direction != PhotosLibraryStillDirection.next || !order.moreAfter) {
        return false;
      }
      setState(() => _advance = true);
      if (!_loading) _failedCursor == null ? _loadMore() : _retry();
      return true;
    }
    if (target.id == viewed.id) return false;
    setState(() {
      _viewed = target;
      _advance = false;
    });
    _loadAhead();
    return true;
  }

  /// Loads the next page once the viewer shows the last photo of the ones loaded.
  void _loadAhead() {
    final viewed = _viewed;
    if (viewed == null) return;
    final order = _viewedOrder(viewed);
    if (order.index >= 0 && order.next == null) _loadMore();
  }

  /// Goes on after a page without an error: to the photo asked for, else to the next page, since
  /// one can hold no further photo. [repeated] says that the server gave the same cursor again.
  void _pageArrived({required bool repeated}) {
    final viewed = _viewed;
    if (viewed == null) return;
    final order = _viewedOrder(viewed);
    if (_advance && order.next != null) {
      _moveViewer(PhotosLibraryStillDirection.next);
      return;
    }
    if (_advance && (order.index < 0 || !order.moreAfter)) {
      setState(() => _advance = false);
    }
    if (!repeated) _loadAhead();
  }

  /// What decides where the tile of [id] is while nobody scrolls: the grid's space and the number
  /// of tiles before it.
  (BoxConstraints?, int) _placeOf(String id) => (
    _gridSpace,
    _assets.where(_matchesFilter).toList().indexWhere((item) => item.id == id),
  );

  void _openStill(String assetId) {
    final asset = _assets.where((item) => item.id == assetId).firstOrNull;
    if (!mounted ||
        !widget.isSessionActive(widget.session) ||
        _accessLost ||
        _viewerRoute != null ||
        asset == null ||
        !_eligible(asset)) {
      return;
    }
    final place = _placeOf(assetId);
    final session = widget.session;
    setState(() {
      _viewed = asset;
      _advance = false;
      _removalNotice = null;
      // If this one is refused too, it asks again.
      _signInNeeded = false;
    });
    var shown = asset;
    final route = MaterialPageRoute<void>(
      builder: (_) => ListenableBuilder(
        listenable: _viewerChanges,
        builder: (context, _) => PhotosOpenPage(
          pages: widget.pages,
          path: '/asset/${(shown = _viewed ?? shown).id}',
          child: _viewer(session, shown),
        ),
      ),
    );
    _viewerRoute = route;
    unawaited(
      Navigator.of(context)
          .push(route)
          .whenComplete(() => _viewerClosed(route, assetId, place)),
    );
    _loadAhead();
  }

  void _viewerClosed(
    Route<void> route,
    String openerId,
    (BoxConstraints?, int) place,
  ) {
    if (!mounted || !identical(route, _viewerRoute)) return;
    _viewerRoute = null;
    setState(() => _viewed = null);
    unawaited(_returnTo(_around, openerId, place));
  }

  /// Goes back to the first of [ids] the album still holds, else to the bar.
  Future<void> _returnTo(
    List<String> ids,
    String openerId,
    (BoxConstraints?, int) place,
  ) async {
    bool valid() =>
        mounted &&
        _viewerRoute == null &&
        widget.isSessionActive(widget.session);
    String? target() {
      final held = {for (final item in _assets.where(_eligible)) item.id};
      return ids.where(held.contains).firstOrNull;
    }

    if (_reload case final reload? when _loading) {
      _albumsBack.requestFocus();
      await reload;
      // The person went on meanwhile.
      if (!valid() || !_albumsBack.hasFocus) return;
    }
    // A tile out of view has no focus node until the grid was laid out at its new place.
    for (var pass = 0; pass < 3; pass++) {
      await WidgetsBinding.instance.endOfFrame;
      if (!valid()) return;
      final id = target();
      if (id == null) break;
      if (id != openerId || place != _placeOf(id)) _gridScroller.reveal(id);
      final node = _gridFocus.traversalDescendants
          .where((node) => _tileId(node) == id)
          .firstOrNull;
      if (node != null) return node.requestFocus();
    }
    if (valid()) _albumsBack.requestFocus();
  }

  Widget _viewer(AccountSession session, PhotosTimelineBucketItem asset) {
    return PhotosLibraryStillPreview(
      session: session,
      item: asset,
      isSessionActive: widget.isSessionActive,
      isCurrent: () =>
          mounted && identical(session, widget.session) && _holds(asset),
      ownershipChanges: _viewerOwnership,
      createClient: _viewerClient,
      onAssetDenied: () => _quarantineAsset(asset),
      onReauthenticationRequired: () => _refused(session),
      onSignInAgain: _viewerSignIn(session),
      retryDeadline: () => widget.retryDeadline(session),
      onRetryAfter: (deadline) {
        widget.onRetryAfter(session, deadline);
        _watchDeadline();
      },
      sendCopy: widget.copies,
      order: _viewedOrder(asset),
      monthLabel: widget.album.title,
      place: ViewerPlace.album,
      // Someone else's photo is not in this library, so it is only looked at.
      viewOnly: _addedBy.containsKey(asset.id) ? !_mine(asset.id) : !_owned,
      removal: _owned || _mine(asset.id)
          ? (question: _removalQuestion(asset), run: () => _remove(asset))
          : null,
      onSetCover: _owned ? () => _setCover(asset) : null,
      attribution: _attribution(asset.id),
      // Loading ahead stays quiet: nobody asked for those photos yet.
      notice: !_advance
          ? null
          : _loadingMore
          ? (context) => ViewerWords.of(context).loadingMore
          : (context) => ViewerWords.of(context).moreFailed,
      onMove: _moveViewer,
      now: () => _now,
    );
  }

  /// What an open photo or video offers instead of closing; null without the app's callback.
  VoidCallback? _viewerSignIn(AccountSession session) {
    final signIn = widget.onSignInAgain;
    return signIn == null ? null : () => unawaited(signIn(session));
  }

  void _refused(AccountSession session) {
    final signIn = widget.onSignInAgain;
    if (signIn == null) {
      unawaited(widget.onAuthenticationFailure(session));
      return;
    }
    if (mounted) setState(() => _signInNeeded = true);
    unawaited(signIn(session));
  }

  /// A client for the pages over the album, which end the session themselves.
  OwnerAlbumContentsClient _viewerClient({
    required AccountSession session,
    required bool Function() isCurrent,
  }) => OwnerAlbumContentsClient(
    session: session,
    httpClient: widget.httpClient,
    isCurrent: isCurrent,
    onAuthenticationFailure: (_) async {},
    endSessionOnAuthenticationFailure: false,
  );

  void _openVideo(String assetId) {
    final asset = _assets.where((item) => item.id == assetId).firstOrNull;
    if (!mounted ||
        !widget.isSessionActive(widget.session) ||
        _accessLost ||
        _videoRoute != null ||
        asset == null) {
      return;
    }
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    final route = MaterialPageRoute<void>(
      builder: (_) => PhotosVideoPage(
        assetId: asset.id,
        session: session,
        isCurrent: current,
        createClient: _viewerClient,
        onReauthenticationRequired: () => _refused(session),
        onSignInAgain: _viewerSignIn(session),
        onDenied: () => _quarantineAsset(asset),
        attribution: _attribution(asset.id),
        copies: widget.copies,
        removal: _owned || _mine(asset.id)
            ? (question: _removalQuestion(asset), run: () => _remove(asset))
            : null,
        onSetCover: _owned ? () => _setCover(asset) : null,
      ),
    );
    _videoRoute = route;
    _videoId = asset.id;
    setState(() => _signInNeeded = false);
    unawaited(
      Navigator.of(context).push(route).whenComplete(() {
        _videoRoute = null;
        _videoId = null;
      }),
    );
  }

  /// The sheet that shows the cover before and after [asset], and saves it.
  void _setCover(PhotosTimelineBucketItem asset) {
    final session = widget.session;
    final isSessionActive = widget.isSessionActive;
    if (!mounted || !isSessionActive(session) || _coverRoute != null) return;
    final messenger = ScaffoldMessenger.of(context);
    final albumId = widget.album.id;
    // Kept apart from this page: Undo may be chosen after it closed.
    final client = OwnerAlbumContentsClient(
      session: session,
      httpClient: widget.httpClient,
      isCurrent: () => isSessionActive(session),
      onAuthenticationFailure: widget.onAuthenticationFailure,
    );
    final onCoverChanged = widget.onCoverChanged;
    final says = AlbumPageWords.of(context);
    final shared = StubeTexts.ofScreen(context);
    void changed(PhotosAlbum album) {
      onCoverChanged?.call(album.cover);
      if (mounted) setState(() => _coverNow = (id: album.cover));
    }

    Future<void> undo(int revision, String? previous) async {
      try {
        changed(await client.setAlbumCover(albumId, revision, previous));
      } on Object {
        if (!messenger.mounted || !isSessionActive(session)) return;
        showStubeToast(
          messenger,
          says.coverNotRestored,
          kind: StubeToastKind.error,
          says: shared,
        );
      }
    }

    final route = StubeSheetRoute<void>(
      context: context,
      enableDrag: false,
      builder: (_) => StubeTranslated(
        child: AlbumCoverSheet(
          title: widget.album.title,
          assetId: asset.id,
          shared:
              widget.album.shared ||
              (_audience?.everyone ?? false) ||
              (_audience?.accounts.isNotEmpty ?? false),
          read: () => client.album(albumId),
          save: (revision, cover) =>
              client.setAlbumCover(albumId, revision, cover),
          pictureOf: _pictureOf,
          pictures: _viewerChanges,
          onRetryAfter: _retryAfter,
          onSaved: (before, after) {
            changed(after);
            if (!messenger.mounted || !isSessionActive(session)) return;
            showStubeToast(
              messenger,
              says.coverChanged,
              kind: StubeToastKind.success,
              says: shared,
              // Without knowing whether the cover before was chosen there is nothing to
              // go back to.
              action: before.coverChosen == null
                  ? null
                  : (
                      label: says.undo,
                      onPressed: () => unawaited(
                        undo(
                          after.revision,
                          before.coverChosen! ? before.cover : null,
                        ),
                      ),
                    ),
            );
          },
        ),
      ),
    );
    _coverRoute = route;
    unawaited(
      Navigator.of(context).push(route).whenComplete(() => _coverRoute = null),
    );
  }

  void _closeCoverSheet() {
    final route = _coverRoute;
    if (route != null && route.isActive) route.navigator?.removeRoute(route);
  }

  /// The loaded tile of [assetId], else the larger rendition once it is read.
  ImageProvider? _pictureOf(String? assetId) {
    final id = albumCoverAssetId(assetId);
    if (id == null || _accessLost || _previewDeniedAssets.containsKey(id)) {
      return null;
    }
    if (_thumbnails[assetId] case final loaded?) return loaded;
    final item = _coverItem(id);
    final loader = _cover ??= _coverLoader();
    if (_remaining == null) loader.demand(item);
    return loader.failureFor(item) == null ? loader.imageFor(item) : null;
  }

  void _clearContents() {
    _closeCoverSheet();
    ++_generation;
    _cover?.dispose();
    _cover = null;
    _favouritesOnly = false;
    _single = null;
    _endSelection();
    _assets.clear();
    _addedBy.clear();
    _thumbnails.clear();
    _requestedThumbnails.clear();
    _deferredThumbnails.clear();
    _awaitingThumbnailAuthorization.clear();
    _hasLoadedContents = false;
    _showDescription = false;
    _nextCursor = null;
    _failedCursor = null;
    _failedFirstPage = false;
  }

  /// Takes [asset] out of the album and closes the viewer; else says why not.
  Future<ViewerText?> _remove(PhotosTimelineBucketItem asset) async {
    if (_remaining != null) return (ViewerWords says) => says.removeLater;
    bool current() =>
        mounted &&
        (_viewed?.id == asset.id || _videoId == asset.id) &&
        widget.isSessionActive(widget.session);
    try {
      final removed = await OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).removePhotoFromAlbum(widget.album.id, asset.id);
      if (!current()) return null;
      widget.onMembershipChanged?.call();
      // The video's page goes with it, as the viewer does below.
      final video = _videoRoute;
      if (video != null && video.isActive) video.navigator?.removeRoute(video);
      // Without its photo the viewer closes.
      setState(() {
        _clearContents();
        final title = widget.album.title;
        _removalNotice = removed
            ? (context) => AlbumPageWords.of(context).removed(title)
            : _goneNotice;
      });
      unawaited(_reload = _loadPage());
      return null;
    } on Object catch (error) {
      if (!current()) return null;
      final problem = error is StubeProblem ? error : null;
      if (_refusal(problem)) {
        setState(() => _signInNeeded = true);
      } else if (problem != null &&
          const {401, 403, 404}.contains(problem.status)) {
        setState(() {
          _clearContents();
          _accessLost = true;
          _error = problem;
        });
        widget.onMembershipChanged?.call();
        return null;
      }
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(widget.session, _now.add(delay));
        _watchDeadline();
      }
      return (ViewerWords says) => says.removalFailed(problem?.title);
    }
  }

  static String _goneNotice(BuildContext context) =>
      AlbumPageWords.of(context).gone;

  String? _tileId(FocusNode? node) {
    final tileContext = node?.context;
    if (tileContext == null || !tileContext.mounted) return null;
    return tileContext.findAncestorWidgetOfExactType<StubeMediaTile>()?.item.id;
  }

  /// Closes what is open on this page: the share page or a question. False with neither open.
  int? _savingGeneration;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Albums stays mounted in the tab stack. Never present Files over another tab.
    if (!TickerMode.valuesOf(context).enabled ||
        ModalRoute.isCurrentOf(context) == false) {
      _savingGeneration = null;
    }
    // Nor the sheet that shares, which is above every tab.
    if (!TickerMode.valuesOf(context).enabled) _sharingChosen = null;
  }

  void _closeSave() => setState(() {
    if (_savingChosen != null) _endSelection();
    _savingGeneration = null;
    _savingChosen = null;
  });

  void _endSelection() {
    if (_single == null) _chosen = null;
    _sharingChosen = null;
    _keepChosen();
  }

  /// Closes the removal question.
  void _keepChosen() {
    _single = null;
    _askingRemoval = false;
    _removingChosen = false;
    _removalProblem = null;
  }

  /// Whether this person put the photo there, or owns the album and nobody else did.
  bool _own(String assetId) =>
      _addedBy.containsKey(assetId) ? _mine(assetId) : _owned;

  /// Starts choosing, with [first] already chosen.
  void _startChoosing([String? first]) {
    setState(() {
      _removalNotice = null;
      _chosen = {?first};
    });
    // After the menu has given the focus back.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _chosen != null) _cancelSelection.requestFocus();
    });
  }

  void _toggleChosen(String id) {
    final chosen = _chosen;
    if (chosen == null || _removingChosen) return;
    setState(() {
      _keepChosen();
      if (!chosen.remove(id) && chosen.length < _selectionLimit) chosen.add(id);
    });
  }

  void _closeShare(List<String> keep) => setState(() {
    if (keep.isEmpty || _single != null) return _endSelection();
    _sharingChosen = null;
    _chosen = {...keep};
  });

  /// What can be done with [items] now; the bar and the menus offer the same.
  ({
    VoidCallback? share,
    VoidCallback? add,
    VoidCallback? remove,
    VoidCallback? save,
  })
  _actionsOn(List<PhotosTimelineBucketItem> items, {String? single}) {
    final ids = [for (final asset in items) asset.id];
    final own = ids.every(_own);
    final idle = ids.isNotEmpty && _remaining == null && !_loading;
    final copies = widget.copies;
    void change(VoidCallback change) => setState(() {
      _single = single;
      change();
    });
    return (
      share: idle && own && copies != null && ids.length <= photosShareMaxItems
          ? () => change(
              () => _sharingChosen = [
                for (final asset in items)
                  PhotosSendItem(
                    assetId: asset.id,
                    video: asset.kind == 'video',
                  ),
              ],
            )
          : null,
      add: idle && own
          ? () => unawaited(
              _addChosen(
                ids,
                video: items.any((asset) => asset.kind == 'video'),
                chosen: single == null,
              ),
            )
          : null,
      remove: idle && (_owned || own)
          ? () => change(() => _askingRemoval = true)
          : null,
      save: idle && copies?.archiveDialog != null && ids.length >= 2
          ? () => setState(() {
              _savingChosen = List.unmodifiable(ids);
              _savingGeneration = _generation;
            })
          : null,
    );
  }

  /// The menu of a photo: the chosen ones it is part of, or that photo alone.
  StubeMenu _photoMenu(
    StubeMediaItem tile,
    List<PhotosTimelineBucketItem> visible,
  ) {
    final chosen = _chosen;
    final whole = chosen?.contains(tile.id) ?? false;
    final items = [
      for (final asset in visible)
        if (whole ? chosen!.contains(asset.id) : asset.id == tile.id) asset,
    ];
    final video = items.any((asset) => asset.kind == 'video');
    final says = LibraryWords.of(context);
    return (
      label: says.actionsFor(items.length, video: video),
      actions: () {
        // An answer of the server or a question is still due.
        if (_accessLost || _removingChosen || _askingRemoval) return const [];
        final actions = _actionsOn(items, single: whole ? null : tile.id);
        final dialog = widget.copies?.archiveDialog;
        return [
          if (chosen == null)
            StubeMenuAction(
              label: says.open,
              onSelected: () =>
                  tile.video ? _openVideo(tile.id) : _openStill(tile.id),
            ),
          if (!whole && !_loading)
            StubeMenuAction(
              label: says.select,
              onSelected: () => chosen == null
                  ? _startChoosing(tile.id)
                  : _toggleChosen(tile.id),
            ),
          if (actions.share case final share?)
            StubeMenuAction(
              label: says.action(PhotosSelectionKind.share),
              onSelected: share,
            ),
          if (actions.add case final add?)
            StubeMenuAction(
              label: says.action(PhotosSelectionKind.addToAlbum),
              onSelected: add,
            ),
          if (actions.save case final save? when dialog != null)
            StubeMenuAction(
              label: says.action(archiveKind(dialog)),
              onSelected: save,
            ),
          if (actions.remove case final remove?)
            StubeMenuAction(
              label: says.action(PhotosSelectionKind.removeFromAlbum),
              destructive: true,
              onSelected: remove,
            ),
        ];
      },
    );
  }

  /// Does what the album's menu asked for, once the page knows that the person may.
  void _takeStep() {
    final step = _step;
    if (step == null || !_hasLoadedContents || _remaining != null) return;
    if (step == AlbumStep.add && !_mayAdd) return;
    _step = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _accessLost || !_hasLoadedContents) return;
      switch (step) {
        case AlbumStep.add:
          unawaited(_openAdd());
        case AlbumStep.share:
          if (_owned) setState(() => _sharing = true);
        case AlbumStep.leave:
          if (!_owned && widget.onLeft != null) setState(() => _leaving = true);
      }
    });
  }

  /// The bar at the top while photos are chosen: how many of those on the page.
  ({String label, VoidCallback onClose, FocusNode? focus}) _selectionTop(
    List<PhotosTimelineBucketItem> visible,
  ) {
    final chosen = _single == null ? _chosen! : {_single!};
    final count = visible.where((a) => chosen.contains(a.id)).length;
    return (
      label: LibraryWords.of(context)
          .selected(count, limit: count == _selectionLimit),
      onClose: () => setState(_endSelection),
      focus: _askingRemoval ? null : _cancelSelection,
    );
  }

  Widget _selectionBar(List<PhotosTimelineBucketItem> visible) {
    final chosen = _single == null ? _chosen! : {_single!};
    // A photo that left the page is no longer counted.
    final items = [
      for (final asset in visible)
        if (chosen.contains(asset.id)) asset,
    ];
    final ids = [for (final asset in items) asset.id];
    final own = ids.every(_own);
    final actions = _actionsOn(items);
    final dialog = widget.copies?.archiveDialog;
    final video = items.any((asset) => asset.kind == 'video');
    final says = AlbumPageWords.of(context);
    final zips = dialog != null && ids.length >= 2;
    final tooMany = ids.length > photosShareMaxItems;
    return AlbumSelectionBar(
      cancelFocus: _askingRemoval ? _cancelSelection : null,
      shares: widget.copies != null,
      onShare: actions.share,
      onAdd: actions.add,
      onRemove: actions.remove,
      onSave: actions.save,
      saveKind: zips ? archiveKind(dialog) : null,
      question: !_askingRemoval || ids.isEmpty
          ? null
          : says.removeQuestion(
              ids.length,
              widget.album.title,
              video: video,
              own: own,
            ),
      removing: _removingChosen,
      onConfirm: () => unawaited(_removeChosen(ids, video: video)),
      onKeep: () => setState(_keepChosen),
      problem: _removalProblem?.call(says),
      hint: !own
          ? says.onlyOwn(owned: _owned, shares: widget.copies != null)
          : tooMany && widget.copies != null
          ? LibraryWords.of(context).tooManyToShare
          : null,
    );
  }

  Future<void> _removeChosen(List<String> ids, {required bool video}) async {
    final chosen = _chosen;
    final single = _single;
    if ((chosen ?? single) == null || _removingChosen || _remaining != null) {
      return;
    }
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(chosen, _chosen) &&
        single == _single &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    setState(() {
      _removingChosen = true;
      _removalProblem = null;
    });
    try {
      final skipped = await OwnerAlbumContentsClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).removePhotosFromAlbum(widget.album.id, ids);
      if (!current()) return;
      widget.onMembershipChanged?.call();
      final removed = ids.length - skipped.length;
      final title = widget.album.title;
      String said(BuildContext context) =>
          AlbumPageWords.of(context)
              .removedCount(removed, title, video: video, kept: skipped.length);
      if (skipped.isEmpty) {
        setState(() {
          _clearContents();
          if (single != null) _chosen = chosen?..remove(single);
          _removalNotice = said;
        });
        unawaited(_reload = _loadPage());
        return;
      }
      // Reading the album again could drop the ones that stay chosen.
      final gone = ids.toSet().difference(skipped);
      setState(() {
        _assets.removeWhere((asset) => gone.contains(asset.id));
        if (single == null) _chosen = {...skipped};
        _keepChosen();
        _removalNotice = said;
      });
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : null;
      if (_refusal(problem)) {
        _signInNeeded = true;
      } else if (problem != null &&
          const {401, 403, 404}.contains(problem.status)) {
        setState(() {
          _clearContents();
          _accessLost = true;
          _error = problem;
        });
        widget.onMembershipChanged?.call();
        return;
      }
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(session, _now.add(delay));
        _watchDeadline();
      }
      setState(() {
        _removingChosen = false;
        _removalProblem = (says) => says.notRemoved(problem);
      });
    }
  }

  Future<void> _addChosen(
    List<String> ids, {
    required bool video,
    bool chosen = true,
  }) async {
    if (_pickerRoute != null || !widget.isSessionActive(widget.session)) return;
    final session = widget.session;
    bool current() =>
        mounted &&
        identical(session, widget.session) &&
        widget.isSessionActive(session);
    final route = MaterialPageRoute<void>(
      builder: (_) => StubeTranslated(
        child: AlbumPickerPage(
          count: ids.length,
          video: video,
          back: _pickerBack,
          child: OwnerAlbumsSection(
            session: session,
            addAssetIds: ids,
            addsVideo: video,
            onAdded: (failed) {
              if (chosen && current() && _chosen != null && failed.isNotEmpty) {
                setState(() => _chosen = {...failed});
              }
            },
            pickerBack: _pickerBack,
            httpClient: widget.httpClient,
            isSessionActive: (_) => current(),
            onAuthenticationFailure: widget.onAuthenticationFailure,
            retryDeadline: widget.retryDeadline,
            onRetryAfter: (_, deadline) {
              widget.onRetryAfter(session, deadline);
              _watchDeadline();
            },
            contributions: widget.contributions,
            now: widget.now,
          ),
        ),
      ),
    );
    _pickerRoute = route;
    await Navigator.of(context).push(route);
    _pickerRoute = null;
    // The album list counts what each album holds.
    if (current()) widget.onMembershipChanged?.call();
  }

  bool _closeInner() {
    if (_sharingChosen != null) {
      setState(() => _single = _sharingChosen = null);
    } else if (_savingGeneration == null &&
        (_chosen != null || _single != null)) {
      // Back waits for a removal that is on its way.
      if (!_removingChosen) {
        setState(_askingRemoval ? _keepChosen : _endSelection);
      }
    } else if (_savingGeneration != null) {
      _closeSave();
    } else if (_sharing) {
      _closeSharing();
    } else if (_leaving) {
      _stay();
    } else {
      return false;
    }
    return true;
  }

  void _fenceThumbnailAttempts(String assetId) {
    final current = _deniedThumbnailThroughPageRequest[assetId] ?? -1;
    if (_pageRequestId > current) {
      _deniedThumbnailThroughPageRequest[assetId] = _pageRequestId;
    }
  }

  void _quarantineAsset(PhotosTimelineBucketItem asset) {
    _fenceThumbnailAttempts(asset.id);
    _previewDeniedAssets[asset.id] = _pageRequestId;
    _deniedBeforePageRequest[asset.id] = _pageRequestId;
    final thumbnail = _thumbnails.remove(asset.id);
    if (thumbnail is MemoryImage) unawaited(_evictImage(thumbnail));
    setState(() {
      if (asset.kind == 'photo') _removalNotice = _goneNotice;
      _assets.removeWhere((item) => item.id == asset.id);
      _requestedThumbnails.remove(asset.id);
      _deferredThumbnails.remove(asset.id);
      _awaitingThumbnailAuthorization.remove(asset.id);
    });
  }

  Future<void> _evictImage(MemoryImage image) async {
    await image.evict();
  }

  Future<void> _discardStream(Stream<List<int>> stream) async {
    try {
      await stream.listen((_) {}).cancel();
    } on Object {
      // Discard stale response bytes without exposing them to the replacement view.
    }
  }

  void _retry() {
    if (_remaining != null) return;
    if (_failedFirstPage) {
      unawaited(_loadPage());
    } else if (_failedCursor case final cursor?) {
      unawaited(_loadPage(cursor: cursor, replace: false));
    } else {
      unawaited(_loadPage());
    }
  }

  void _loadMore() {
    final cursor = _nextCursor;
    if (cursor == null || _loading || _error != null || _remaining != null) {
      return;
    }
    unawaited(_loadPage(cursor: cursor, replace: false));
  }

  @override
  Widget build(BuildContext context) {
    final contents = Visibility(
      visible: !_sharing,
      maintainState: true,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () {
            final choosing = _chosen != null || _single != null;
            if (!choosing || !_closeInner()) widget.onBack();
          },
        },
        child: PhotosSheetOver(
          sheet: _shareSheet(_generation),
          child: _buildContents(context),
        ),
      ),
    );
    final above = _sharing
        ? AlbumShareView(
            album: widget.album,
            session: widget.session,
            httpClient: widget.httpClient,
            isSessionActive: widget.isSessionActive,
            onAuthenticationFailure: widget.onAuthenticationFailure,
            onRetryAfter: _retryAfter,
            filledByBackup: widget.filledByBackup,
            onChanged: () => widget.onMembershipChanged?.call(),
            onBack: _closeSharing,
            enabled: _remaining == null,
            fillsPage: widget.fillsPage,
          )
        : null;
    if (widget.fillsPage) {
      return Stack(fit: StackFit.expand, children: [contents, ?above]);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [contents, ?above],
    );
  }

  AlbumPageWords get _says => AlbumPageWords.of(context);

  String get _backLabel =>
      widget.backLabel ?? AlbumWords.of(context).backToAlbums;

  static const _notLoaded = StubeProblem(
    type: 'urn:stube:problem:internal',
    title: 'Could not load album contents',
    status: 500,
  );

  static const _noAnswer = StubeProblem(
    type: 'urn:stube:problem:unavailable',
    title: 'Could not load album contents',
    status: 503,
  );

  String _whyNotLoaded(StubeProblem error) {
    if (identical(error, _noAnswer)) return _says.noAnswerWhy;
    if (identical(error, _notLoaded)) return _says.notLoadedWhy;
    final says = StubeTexts.ofScreen(context)
        .problem(error.type, title: error.title, detail: error.detail);
    return says.detail ?? says.title;
  }

  bool get _owned => widget.album.role == 'owner';

  bool get _canEdit =>
      _owned &&
      _hasLoadedContents &&
      !_accessLost &&
      !_loading &&
      _error == null &&
      _remaining == null;

  /// Whether what is shown stays when a request is refused: only where the person can sign in
  /// again from here.
  bool get _keeps => widget.onSignInAgain != null;

  bool get _ended => _keeps && photosSignInEnded(widget.session);

  /// A 401 for a sign-in that has not ended, so nobody's access was taken.
  bool _refusal(StubeProblem? problem) =>
      _keeps && !_ended && problem?.status == 401;

  List<Widget> _pageStatus() => [
    if (_loadingMore)
      StubeLoading(label: _says.loadingMore)
    else if (_keeps &&
        (_error?.status == 401 ||
            _error != null && _ended ||
            _error == null && _signInNeeded))
      _signInQuestion()
    else if (_keeps &&
        _assets.isNotEmpty &&
        _error != null &&
        _error!.retryAfter == null)
      _keptFailure(_error!)
    else if (_error case final error?)
      StubeProblemView(
        problem: error,
        // An album that was taken away says so in the server's words.
        words: _accessLost
            ? null
            : (title: _says.notLoaded, detail: _whyNotLoaded(error)),
        onRetry: _accessLost ? null : _retry,
        now: widget.now ?? DateTime.now,
      ),
  ];

  /// Why the photos below could not be read again.
  Widget _keptFailure(StubeProblem error) => Padding(
    padding: AlbumPage.inset(context)
        .copyWith(bottom: Theme.of(context).extension<StubeTokens>()!.space4),
    child: PhotosKeptNotice(
      message: '${_says.notLoaded}. ${_whyNotLoaded(error)}',
      isError: true,
      tryAgain: (label: AlbumWords.of(context).tryAgain, onPressed: _retry),
    ),
  );

  Widget _signInQuestion() {
    final says = AlbumWords.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Padding(
      padding: AlbumPage.inset(context).copyWith(bottom: tokens.space4),
      child: PhotosKeptNotice(
        message: _assets.isEmpty
            ? says.signInToView
            : ViewerWords.of(context).signInToGoOn,
        signIn: (
          label: says.signInAgain,
          onPressed: () => unawaited(widget.onSignInAgain!(widget.session)),
        ),
        tryAgain: _accessLost
            ? null
            : (label: says.tryAgain, onPressed: _retry),
      ),
    );
  }

  List<Widget> _moreButton() => [
    if (_nextCursor != null &&
        _error == null &&
        !_loading &&
        _remaining == null)
      TextButton(onPressed: _loadMore, child: Text(_says.loadMore)),
  ];

  void _retryAfter(Duration delay) {
    widget.onRetryAfter(widget.session, _now.add(delay));
    _watchDeadline();
  }

  void _closeSharing() {
    setState(() {
      _sharing = false;
      _sharingSeen = true;
      _audienceCurrent = false;
    });
    // The row names who can see it now.
    unawaited(_readAudience());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _shareButton.requestFocus();
    });
  }

  /// The sheet that shares the chosen photos, while there is one.
  Widget? _shareSheet(int generation) {
    final copies = widget.copies;
    final items = _sharingChosen;
    if (items == null || copies == null || _accessLost) return null;
    bool shown() => _current(generation) && identical(items, _sharingChosen);
    return PhotosShareSeveralPanel(
      items: items,
      service: copies,
      client: OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: shown,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ),
      isCurrent: shown,
      close: _closeShare,
    );
  }

  Widget _buildContents(BuildContext context) {
    final generation = _generation;
    final dialog = widget.copies?.archiveDialog;
    bool current() =>
        _current(generation) && !_accessLost && _savingGeneration == generation;
    if (dialog != null && current()) {
      final chosen = _savingChosen;
      return PhotosArchiveSave(
        albumId: chosen == null ? widget.album.id : null,
        assets: chosen,
        title: chosen == null
            ? widget.album.title
            : LibraryWords.of(context).selected(chosen.length),
        dialog: dialog,
        client: OwnerAlbumContentsClient(
          session: widget.session,
          httpClient: widget.httpClient,
          isCurrent: current,
          onAuthenticationFailure: widget.onAuthenticationFailure,
        ),
        isCurrent: current,
        close: _closeSave,
        fills: widget.fillsPage,
      );
    }
    _takeStep();
    final description = widget.album.description.trim();
    final error = _error;
    final matching = _assets.where(_matchesFilter);
    final visibleAssets = matching
        .where((asset) => !_awaitingThumbnailAuthorization.contains(asset.id))
        .toList();
    final awaitingThumbnail = matching.any(
      (asset) => _awaitingThumbnailAuthorization.contains(asset.id),
    );
    final inset = AlbumPage.inset(context);
    final onLeft = !_owned && _hasLoadedContents && !_accessLost
        ? widget.onLeft
        : null;
    final phone =
        widget.fillsPage &&
        MediaQuery.sizeOf(context).width < StubeScaffold.railBreakpoint;
    final share = _owned && !_accessLost
        ? StubeBarAction(
            focusNode: _shareButton,
            label: _says.share(widget.album.title),
            icon: const Icon(Icons.person_add_alt_outlined),
            onPressed: _hasLoadedContents && _remaining == null
                ? () => setState(() => _sharing = true)
                : null,
          )
        : null;
    final add = _mayAdd && !_accessLost
        ? StubeBarAction(
            label: AlbumWords.of(context).addPhotos,
            icon: const Icon(Icons.add_photo_alternate_outlined),
            onPressed: _hasLoadedContents && _remaining == null
                ? () => unawaited(_openAdd())
                : null,
          )
        : null;
    final actions = <StubeBarAction>[
      ?add,
      ?share,
      if (_canEdit && widget.onEdit != null)
        StubeBarAction(
          label: _says.edit(widget.album.title),
          icon: const Icon(Icons.edit_outlined),
          onPressed: () {
            if (_current(generation) && _canEdit) widget.onEdit?.call();
          },
        ),
      if (_chosen == null && visibleAssets.isNotEmpty && !_accessLost)
        StubeBarAction(
          label: _says.selectPhotos,
          icon: const Icon(Icons.check_circle_outline),
          menuOnly: true,
          onPressed: _loading ? null : _startChoosing,
        ),
      if (_owned && (_assets.isNotEmpty || _favouritesOnly))
        StubeBarAction(
          label: _favouritesOnly ? _says.showAll : _says.favouritesOnly,
          selected: _favouritesOnly,
          icon: const Icon(Icons.favorite_border),
          selectedIcon: const Icon(Icons.favorite),
          onPressed: () => setState(() => _favouritesOnly = !_favouritesOnly),
        ),
      StubeBarAction(
        label: _says.refresh,
        icon: const Icon(Icons.refresh),
        onPressed:
            _loading ||
                _remaining != null ||
                _failedCursor != null ||
                _failedFirstPage
            ? null
            : () => unawaited(_loadPage()),
      ),
      if (dialog != null &&
          _hasLoadedContents &&
          !_accessLost &&
          _assets.any(
            (asset) => !_awaitingThumbnailAuthorization.contains(asset.id),
          ) &&
          !_leaving)
        StubeBarAction(
          label: LibraryWords.of(context).action(archiveKind(dialog)),
          icon: const Icon(Icons.download_outlined),
          menuOnly: true,
          onPressed: _loading || _remaining != null
              ? null
              : () {
                  if (_current(generation)) {
                    setState(() {
                      _savingChosen = null;
                      _savingGeneration = generation;
                    });
                  }
                },
        ),
      if (onLeft != null)
        StubeBarAction(
          label: AlbumWords.of(context).leaveAlbum,
          icon: const Icon(Icons.logout),
          menuOnly: true,
          onPressed: _leaving || _remaining != null
              ? null
              : () => setState(() {
                  _leaving = true;
                  _leaveRunning = false;
                }),
        ),
    ];
    final pageBar = StubePageBar(
      primary: widget.fillsPage,
      title: widget.album.title,
      subtitle: _subtitle,
      backLabel: _backLabel,
      backFocus: _albumsBack,
      onBack: widget.onBack,
      actions: actions,
    );
    // The question stays with the bar it came from, wherever the photos are scrolled to.
    final question = onLeft == null || !_leaving
        ? null
        : CallbackShortcuts(
            bindings: {const SingleActivator(LogicalKeyboardKey.escape): _stay},
            child: Padding(
              padding: inset,
              child: SharedAlbumLeave(
                album: widget.album,
                session: widget.session,
                httpClient: widget.httpClient,
                isSessionActive: widget.isSessionActive,
                onAuthenticationFailure: widget.onAuthenticationFailure,
                onRetryAfter: _retryAfter,
                onLeft: onLeft,
                onCancel: _stay,
                onLeaving: (running) => _leaveRunning = running,
                enabled: _remaining == null,
                // Nobody is named by a server that does not record who added what.
                ownPhotos: _addedBy.isNotEmpty
                    ? (
                        count: _assets.where((a) => _mine(a.id)).length,
                        video: _assets.any(
                          (a) => a.kind == 'video' && _mine(a.id),
                        ),
                        complete: _nextCursor == null && _error == null,
                      )
                    : null,
              ),
            ),
          );
    final selecting = (_chosen != null || _single != null) && !_accessLost;
    final bar = selecting
        ? Builder(
            builder: (context) {
              final top = _selectionTop(visibleAssets);
              return StubeSelectionBar(
                label: top.label,
                onClose: top.onClose,
                closeFocus: top.focus,
              );
            },
          )
        : question == null
        ? pageBar
        : Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [pageBar, question],
          );
    final above = <Widget>[
      if (phone && _hasLoadedContents && !_accessLost) _peopleRow(add),
      if (_hasLoadedContents && description.isNotEmpty)
        _descriptionLines(description, inset),
      if (_removalNotice case final notice?)
        Padding(
          padding: inset,
          child: Semantics(liveRegion: true, child: Text(notice(context))),
        ),
      if (_loading && _assets.isEmpty) StubeLoading(label: _says.loading),
      if (_loading && _assets.isNotEmpty && !_loadingMore)
        StubeLoading(label: _says.refreshing),
      ..._pageStatus(),
      if (awaitingThumbnail && visibleAssets.isEmpty && !_loading)
        StubeLoading(label: _says.checkingAccess),
      if (_waitingForDeadline && _assets.isEmpty && error == null)
        Padding(
          padding: inset,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(AlbumWords.of(context).tryLater),
              TextButton(
                onPressed: _remaining == null ? _retry : null,
                child: Text(AlbumWords.of(context).reload),
              ),
            ],
          ),
        ),
      if (_hasLoadedContents &&
          visibleAssets.isEmpty &&
          !awaitingThumbnail &&
          error == null &&
          !_loading)
        _favouritesOnly
            ? StubeEmptyState(
                title: _says.noFavourites,
                description: _says.noFavouritesMeaning,
              )
            : StubeEmptyState(
                title: _says.empty,
                description: _says.emptyMeaning(mayAdd: _owned || _mayAdd),
              ),
    ];
    final selection = (_chosen == null && _single == null) || _accessLost
        ? null
        : _selectionBar(visibleAssets);
    final below = <Widget>[..._moreButton()];
    Widget column(List<Widget> children) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: children,
    );
    final header = !phone
        ? null
        : AlbumCoverHeader(
            title: widget.album.title,
            line: _coverLine,
            cover: _coverPicture(),
            backLabel: _backLabel,
            backFocus: _albumsBack,
            onBack: widget.onBack,
            share: share,
            selection: selection == null ? null : _selectionTop(visibleAssets),
            empty: _hasLoadedContents && _assets.isEmpty,
            // Add is beside the people.
            menu: actions
                .where((action) => action != share && action != add)
                .toList(),
          );
    final barExtent = AlbumCoverHeader.barHeight(
      MediaQuery.paddingOf(context).top,
    );
    // The cover runs under the status bar; the question lies at the bottom.
    Widget underCover(Widget scrolled) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(child: scrolled),
        if (question != null)
          SafeArea(
            top: false,
            // Large text can make it taller than a small phone.
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(context).height * 2 / 3,
              ),
              child: SingleChildScrollView(primary: false, child: question),
            ),
          ),
        ?selection,
      ],
    );
    if (header != null && visibleAssets.isEmpty) {
      return underCover(
        CustomScrollView(
          slivers: [
            header,
            SliverToBoxAdapter(child: column([...above, ...below])),
          ],
        ),
      );
    }
    if (visibleAssets.isEmpty) {
      return AlbumPage(
        fills: widget.fillsPage,
        bar: bar,
        children: [...above, ...below, ?selection],
      );
    }
    Widget grid({Widget? top, Widget? header, Widget? footer}) => Focus(
      focusNode: _gridFocus,
      child: LayoutBuilder(
        builder: (context, constraints) {
          _gridSpace = constraints;
          return StubeMediaGrid(
            columns: StubeMediaGridDensity.columnsFor(constraints.maxWidth),
            header: header,
            footer: footer,
            bar: top,
            barExtent: top == null ? 0 : barExtent,
            focusableTiles: true,
            scroller: _gridScroller,
            selectionMode: _chosen != null,
            selected: _chosen ?? const {},
            onTap: (item) => _toggleChosen(item.id),
            longPressLabel: LibraryWords.of(context).select,
            menuOf: (item) => _photoMenu(item, visibleAssets),
            onLongPress: _loading || _accessLost
                ? null
                : (item) => _startChoosing(item.id),
            onOpen: (item) =>
                item.video ? _openVideo(item.id) : _openStill(item.id),
            sections: [
              StubeMediaSection(
                title: '',
                items: [
                  for (final (index, asset) in visibleAssets.indexed)
                    StubeMediaItem(
                      id: asset.id,
                      caption: [
                        _says.tile(index + 1, photo: asset.kind == 'photo'),
                        ?photoTakenWords(
                          context,
                          asset.takenLocal,
                          dayOnly: asset.noCaptureDate ?? false,
                        ),
                        ?_attribution(asset.id)?.call(ViewerWords.of(context)),
                      ].join(', '),
                      favourite: asset.favourite,
                      hasMotion: asset.hasMotion,
                      duration:
                          asset.kind == 'video' && asset.durationMs != null
                          ? Duration(milliseconds: asset.durationMs!)
                          : null,
                      thumb: _thumbnails[asset.id],
                      thumbhash:
                          _awaitingThumbnailAuthorization.contains(asset.id)
                          ? null
                          : asset.thumbhash,
                      video: asset.kind == 'video',
                      isNew: _new.contains(asset.id),
                    ),
                ],
              ),
            ],
          );
        },
      ),
    );
    if (header != null) {
      return underCover(
        grid(top: header, header: column(above), footer: column(below)),
      );
    }
    if (widget.fillsPage) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          bar,
          Expanded(
            child: SafeArea(
              top: false,
              bottom: false,
              child: grid(header: column(above), footer: column(below)),
            ),
          ),
          ?selection,
        ],
      );
    }
    return column([
      bar,
      ...above,
      SizedBox(height: MediaQuery.sizeOf(context).height * 0.48, child: grid()),
      ...below,
      ?selection,
    ]);
  }

  void _stay() {
    if (_leaveRunning) return;
    setState(() => _leaving = false);
    _albumsBack.requestFocus();
  }

  /// Who shared the album, if someone else did, and how many items it holds.
  String? get _subtitle {
    final parts = [
      if (widget.ownerName case final name? when !_owned)
        AlbumWords.of(context).sharedBy(name),
      ?_countLabel,
      ?_newLabel,
    ];
    return parts.isEmpty ? null : parts.join(' · ');
  }

  /// The description's first two lines, and More where there is more.
  Widget _descriptionLines(String description, EdgeInsetsGeometry inset) =>
      Padding(
        padding: inset.add(
          EdgeInsets.symmetric(
            vertical: Theme.of(context).extension<StubeTokens>()!.space2,
          ),
        ),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final painter = TextPainter(
              text: TextSpan(
                text: description,
                style: DefaultTextStyle.of(context).style,
              ),
              textDirection: Directionality.of(context),
              textScaler: MediaQuery.textScalerOf(context),
              maxLines: 2,
            )..layout(maxWidth: constraints.maxWidth);
            final long = painter.didExceedMaxLines;
            painter.dispose();
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  description,
                  maxLines: _showDescription ? null : 2,
                  overflow: _showDescription ? null : TextOverflow.ellipsis,
                ),
                if (long)
                  Semantics(
                    expanded: _showDescription,
                    child: TextButton(
                      onPressed: () =>
                          setState(() => _showDescription = !_showDescription),
                      child: Text(
                        _showDescription ? _says.less : _says.more,
                        semanticsLabel: _showDescription
                            ? _says.hideDescription
                            : _says.showDescription,
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
      );

  /// Who the album is shared with, and Add where the person may.
  Widget _peopleRow(StubeBarAction? add) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final audience = _audienceCurrent ? _audience : null;
    final names = _names;
    final people = [
      if (_owned && audience != null && !audience.everyone && names != null)
        for (final id in audience.accounts)
          AlbumWords.of(context).person(names, id),
      if (!_owned) ?widget.ownerName,
    ];
    // Null where nothing is known.
    final String? words;
    final list = AlbumWords.of(context);
    if (!_owned) {
      final owner = widget.ownerName;
      words = owner == null ? list.sharedWithYou : list.sharedBy(owner);
    } else if (audience == null) {
      words = null;
    } else if (!audience.everyone && audience.accounts.isEmpty) {
      // Guest links are not part of the audience.
      words = _says.onlyYou;
    } else {
      words = list.sharedWith(audience, people);
    }
    if (words == null && add == null) return const SizedBox.shrink();
    final who = Row(
      spacing: tokens.space2,
      children: [
        if (people.isNotEmpty) PhotosPeopleInitials(people),
        Expanded(child: Text(words ?? '')),
      ],
    );
    final button = add == null
        ? null
        : TextButton(
            onPressed: add.onPressed,
            child: Text(list.add, semanticsLabel: add.label),
          );
    // Large text leaves no room for both side by side.
    final stacked = MediaQuery.textScalerOf(context).scale(1) > 1.3;
    return Padding(
      key: const ValueKey('album-people-row'),
      padding: EdgeInsetsDirectional.only(
        start: tokens.space5,
        top: tokens.space2,
        end: tokens.space2,
        bottom: tokens.space2,
      ),
      child: stacked
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                who,
                if (button != null)
                  Align(
                    alignment: AlignmentDirectional.centerEnd,
                    child: button,
                  ),
              ],
            )
          : Row(
              children: [
                Expanded(child: who),
                ?button,
              ],
            ),
    );
  }

  /// The line under the title on the cover.
  String? get _coverLine {
    final audience = _audienceCurrent ? _audience : null;
    final shared =
        _owned &&
        (audience == null
            ? widget.album.shared && !_sharingSeen
            : audience.everyone || audience.accounts.isNotEmpty);
    final parts = [
      ?_dates,
      ?_countLabel,
      ?_newLabel,
      if (shared) AlbumWords.of(context).shared,
    ];
    return parts.isEmpty ? null : parts.join(' · ');
  }

  /// When the album's pictures were taken, once all of them are loaded.
  String? get _dates {
    // Kept photos are still all of them when reading them again failed.
    if (!_hasLoadedContents ||
        _nextCursor != null ||
        _error != null && !_keeps) {
      return null;
    }
    final days = [
      for (final asset in _assets)
        ?DateTime.tryParse(photoCaptureTime(asset.takenLocal) ?? ''),
    ]..sort();
    if (days.isEmpty) return null;
    return _says.days(
      DateUtils.dateOnly(days.first),
      DateUtils.dateOnly(days.last),
      MaterialLocalizations.of(context),
    );
  }

  /// How many items the album holds: counted once all of them are loaded, else as the list said.
  String? get _countLabel {
    if (_accessLost) return null;
    final count = _hasLoadedContents && _nextCursor == null && _error == null
        ? _assets.length
        : widget.album.count;
    return count == 0 && !_hasLoadedContents
        ? null
        : AlbumWords.of(context).count(count);
  }
}
