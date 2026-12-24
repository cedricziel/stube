import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'album_photo_save.dart';
import 'album_share_view.dart';
import 'photo_capture_time.dart';
import 'photos_send_copy.dart';
import 'photos_video_page.dart';
import 'shared_album_leave.dart';
import 'zoomable_still.dart';

/// Closes the photo or the share page open inside an album, for a system Back.
class AlbumInnerBack {
  bool Function()? _step;

  /// Goes back one step inside the album, or holds a Back that has to wait. False when the album
  /// itself is what is open.
  bool close() => _step?.call() ?? false;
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
    this.onEdit,
    this.focusBackOnOpen = false,
    this.onMembershipChanged,
    this.ownerName,
    this.onLeft,
    this.canShare = false,
    this.copies,
    this.fillsPage = false,
    this.innerBack,
    this.now,
    super.key,
  });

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

  /// AppRoot-owned retry deadline for this canonical server/account.
  final DateTime? Function(AccountSession session) retryDeadline;

  /// Remembers a server Retry-After for this account and server.
  final void Function(AccountSession session, DateTime deadline) onRetryAfter;

  /// Returns to the owner list.
  final VoidCallback onBack;

  /// Opens the owner list's revision-checked editor.
  final VoidCallback? onEdit;

  /// Carry keyboard focus from the album list into its contents.
  final bool focusBackOnOpen;

  /// Requests fresh counts and permissions when the member returns.
  final VoidCallback? onMembershipChanged;

  /// The name of the person who shared the album, when it is known.
  final String? ownerName;

  /// Called when the person left an album that was shared with them. Without it leaving is not
  /// offered.
  final VoidCallback? onLeft;

  /// Whether the owner can choose who sees the album.
  final bool canShare;

  /// Saves an opened photo to the device. Without it, or without its saver, saving is not offered.
  final PhotosSendCopyService? copies;

  /// Whether the view has the height of a page to itself and scrolls on its own. Otherwise it
  /// lies in a page that scrolls.
  final bool fillsPage;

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
  final _previewFocus = FocusNode();
  final _previewBack = FocusNode();
  final _removeButton = FocusNode();
  final _cancelButton = FocusNode();
  FocusNode? _opener;
  String? _openerId;
  PhotosTimelineBucketItem? _previewAsset;
  Route<void>? _videoRoute;
  StubeProblem? _previewProblem;
  MemoryImage? _previewImage;
  StreamIterator<List<int>>? _previewIterator;
  MemoryImage? _decodeFailureScheduledFor;
  int _previewGeneration = 0;
  bool _confirmRemoval = false;
  bool _removing = false;
  String? _removalError;
  String? _removalNotice;
  bool _previewLoading = false;
  bool _previewWaitingForDeadline = false;
  bool _previewUnavailable = false;

  DateTime get _now => widget.now?.call() ?? DateTime.now();
  DateTime? get _activeDeadline => widget.retryDeadline(widget.session);
  Duration? get _remaining {
    final deadline = _activeDeadline;
    return deadline == null || !deadline.isAfter(_now)
        ? null
        : deadline.difference(_now);
  }

  @override
  void initState() {
    super.initState();
    widget.innerBack?._step = _closeInner;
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
    final video = _videoRoute;
    if (video != null) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (video.isActive) video.navigator?.removeRoute(video);
      });
    }
    _gridFocus.dispose();
    _albumsBack.dispose();
    _shareButton.dispose();
    _previewFocus.dispose();
    _previewBack.dispose();
    _removeButton.dispose();
    _cancelButton.dispose();
    ++_generation;
    ++_previewGeneration;
    _deadlineTimer?.cancel();
    final iterator = _previewIterator;
    if (iterator != null) unawaited(_cancelPreviewIterator(iterator));
    final image = _previewImage;
    if (image != null) unawaited(_evictImage(image));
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
    final generation = _generation;
    final pageRequestId = ++_pageRequestId;
    setState(() {
      _loading = true;
      _loadingMore = !replace && _assets.isNotEmpty;
      _waitingForDeadline = false;
      _error = null;
    });
    try {
      final page =
          await OwnerAlbumContentsClient(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: () => _current(generation),
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ).listAlbumAssets(
            albumId: widget.album.id,
            cursor: cursor,
            limit: _pageSize,
          );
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
      final selectedPreview = _previewAsset;
      if (replace && selectedPreview != null) {
        final replacementIndex = newItems.indexWhere(
          (item) => item.id == selectedPreview.id,
        );
        if (replacementIndex < 0 ||
            newItems[replacementIndex].thumbV != selectedPreview.thumbV) {
          _returnToContents();
        }
      }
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
          _thumbnails.clear();
          _requestedThumbnails.clear();
          _deferredThumbnails.clear();
          _awaitingThumbnailAuthorization
            ..clear()
            ..addAll(awaitingThumbnails);
        } else {
          _assets.addAll(newItems);
          _awaitingThumbnailAuthorization.addAll(awaitingThumbnails);
        }
        _hasLoadedContents = true;
        _error = null;
        _accessLost = false;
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
    } on Object catch (error) {
      if (!_current(generation)) return;
      final problem = error is StubeProblem
          ? error
          : const StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Could not load album contents',
              status: 500,
            );
      final accessLost =
          problem.type == 'urn:stube:problem:forbidden' ||
          problem.type == 'urn:stube:problem:not-found' ||
          problem.status == 401 ||
          problem.status == 403 ||
          problem.status == 404;
      if (accessLost) {
        if (_previewAsset != null) _invalidatePreview(problem: problem);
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
      if (problem.type == 'urn:stube:problem:derivative-unavailable' &&
          problem.status == 404) {
        // The authorized asset exists; only this derived representation is pending.
        // Keep any prior authorization quarantine until a successful thumbnail read.
      } else if (problem.status == 401 ||
          problem.status == 403 ||
          problem.status == 404 ||
          problem.type == 'urn:stube:problem:forbidden' ||
          problem.type == 'urn:stube:problem:not-found') {
        if (problem.status == 401) {
          if (_previewAsset != null) _invalidatePreview(problem: problem);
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
          if (_previewAsset?.id == asset.id) {
            _invalidatePreview(problem: problem);
          }
          setState(() {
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

  PhotosTimelineBucketItem? _targetPhoto(int step, {required bool edge}) {
    final current = _previewAsset;
    if (current == null ||
        _previewImage == null ||
        _accessLost ||
        _confirmRemoval ||
        _removing ||
        _remaining != null) {
      return null;
    }
    final index = _assets.indexWhere((item) => item.id == current.id);
    if (index < 0) return null;
    if (edge) {
      final ordered = step < 0 ? _assets : _assets.reversed;
      final target = ordered.where(_eligible).firstOrNull;
      return target?.id == current.id ? null : target;
    }
    for (var i = index + step; i >= 0 && i < _assets.length; i += step) {
      if (_eligible(_assets[i])) return _assets[i];
    }
    return null;
  }

  VoidCallback? _stepAction(int step, {bool edge = false}) {
    final target = _targetPhoto(step, edge: edge);
    if (target == null) return null;
    final generation = _previewGeneration;
    return () {
      if (!mounted ||
          generation != _previewGeneration ||
          !widget.isSessionActive(widget.session) ||
          !identical(target, _targetPhoto(step, edge: edge))) {
        return;
      }
      unawaited(_evictImage(_previewImage!));
      _previewBack.requestFocus();
      _showStill(target);
    };
  }

  void _openStillPreview(String assetId) {
    if (!mounted ||
        !widget.isSessionActive(widget.session) ||
        _accessLost ||
        _previewAsset != null ||
        _previewUnavailable) {
      return;
    }
    final assetIndex = _assets.indexWhere((item) => item.id == assetId);
    if (assetIndex < 0) return;
    final asset = _assets[assetIndex];
    if (!_eligible(asset)) return;
    _opener = _gridFocus.traversalDescendants
        .where((node) => _tileId(node) == assetId)
        .firstOrNull;
    _openerId = assetId;
    _previewBack.requestFocus();
    _showStill(asset);
  }

  void _openVideo(String assetId, {bool motion = false}) {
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
        motion: motion,
        session: session,
        isCurrent: current,
        createClient: ({required session, required isCurrent}) =>
            OwnerAlbumContentsClient(
              session: session,
              httpClient: widget.httpClient,
              isCurrent: isCurrent,
              onAuthenticationFailure: (_) async {},
              endSessionOnAuthenticationFailure: false,
            ),
        onReauthenticationRequired: () =>
            unawaited(widget.onAuthenticationFailure(session)),
        // A refused clip says nothing about its photo.
        onDenied: motion ? null : () => _quarantinePreviewAsset(asset),
      ),
    );
    _videoRoute = route;
    unawaited(
      Navigator.of(context).push(route).whenComplete(() => _videoRoute = null),
    );
  }

  void _showStill(PhotosTimelineBucketItem asset) {
    final generation = ++_previewGeneration;
    setState(() {
      _previewAsset = asset;
      _removalNotice = null;
      _removalError = null;
      _confirmRemoval = false;
      _removing = false;
      _previewProblem = null;
      _previewUnavailable = false;
      _previewImage = null;
      _previewWaitingForDeadline = false;
      _previewLoading = true;
    });
    unawaited(_loadStillPreview(asset, generation));
  }

  bool _currentPreview(int generation, PhotosTimelineBucketItem asset) =>
      mounted &&
      generation == _previewGeneration &&
      identical(_previewAsset, asset) &&
      !_previewDeniedAssets.containsKey(asset.id) &&
      !_deniedBeforePageRequest.containsKey(asset.id) &&
      widget.isSessionActive(widget.session);

  Future<void> _loadStillPreview(
    PhotosTimelineBucketItem asset,
    int generation,
  ) async {
    if (_remaining != null) {
      if (_currentPreview(generation, asset)) {
        setState(() {
          _previewLoading = false;
          _previewWaitingForDeadline = true;
        });
        _watchDeadline();
      }
      return;
    }
    StreamIterator<List<int>>? iterator;
    try {
      final stream =
          await OwnerAlbumContentsClient(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: () => _currentPreview(generation, asset),
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ).getAssetThumbnail(
            assetId: asset.id,
            variant: 'preview',
            version: asset.thumbV,
            canSendRequest: () => _remaining == null,
          );
      if (!_currentPreview(generation, asset)) {
        await _discardStream(stream);
        return;
      }
      final bytes = BytesBuilder(copy: false);
      iterator = StreamIterator(stream);
      _previewIterator = iterator;
      while (await iterator.moveNext()) {
        if (!_currentPreview(generation, asset)) return;
        bytes.add(iterator.current);
      }
      if (!_currentPreview(generation, asset)) return;
      setState(() {
        _previewImage = MemoryImage(bytes.takeBytes());
        _decodeFailureScheduledFor = null;
        _previewLoading = false;
        _previewProblem = null;
      });
    } on OwnerAlbumThumbnailRequestDeferred {
      if (!_currentPreview(generation, asset)) return;
      setState(() {
        _previewLoading = false;
        _previewWaitingForDeadline = true;
      });
    } on Object catch (error) {
      _showPreviewProblem(error, generation, asset);
    } finally {
      if (iterator != null) {
        if (identical(_previewIterator, iterator)) _previewIterator = null;
        await _cancelPreviewIterator(iterator);
      }
    }
  }

  void _showPreviewProblem(
    Object error,
    int generation,
    PhotosTimelineBucketItem asset,
  ) {
    if (!_currentPreview(generation, asset)) return;
    final problem = error is StubeProblem
        ? error
        : const StubeProblem(
            type: 'urn:stube:problem:internal',
            title: 'Could not load preview',
            status: 500,
          );
    if (problem.retryAfter case final delay? when delay > Duration.zero) {
      widget.onRetryAfter(widget.session, _now.add(delay));
      WidgetsBinding.instance.addPostFrameCallback((_) => _watchDeadline());
    }
    final derivativeUnavailable =
        problem.status == 404 &&
        problem.type == 'urn:stube:problem:derivative-unavailable';
    if (!derivativeUnavailable &&
        (problem.status == 403 ||
            problem.type == 'urn:stube:problem:forbidden' ||
            problem.status == 404 ||
            problem.type == 'urn:stube:problem:not-found')) {
      _quarantinePreviewAsset(asset);
      _invalidatePreview(problem: problem);
      return;
    }
    final image = _previewImage;
    if (image != null) unawaited(_evictImage(image));
    setState(() {
      _previewImage = null;
      _previewLoading = false;
      _previewWaitingForDeadline = false;
      _previewProblem = problem;
    });
  }

  bool _canRetryStillPreview(PhotosTimelineBucketItem asset, int generation) {
    if (!_currentPreview(generation, asset) ||
        _previewLoading ||
        _previewIterator != null ||
        _previewImage != null ||
        _remaining != null) {
      return false;
    }
    if (_previewWaitingForDeadline) return true;
    final problemType = _previewProblem?.type;
    return problemType != null &&
        problemType != 'urn:stube:problem:forbidden' &&
        problemType != 'urn:stube:problem:not-found';
  }

  void _retryStillPreview(PhotosTimelineBucketItem asset, int generation) {
    if (!_canRetryStillPreview(asset, generation)) return;
    final retryGeneration = ++_previewGeneration;
    setState(() {
      _previewProblem = null;
      _previewWaitingForDeadline = false;
      _previewLoading = true;
    });
    unawaited(_loadStillPreview(asset, retryGeneration));
  }

  void _clearContents() {
    ++_generation;
    _favouritesOnly = false;
    _assets.clear();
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

  Future<void> _remove(PhotosTimelineBucketItem asset, int generation) async {
    bool current() => _currentPreview(generation, asset);
    if (!current() ||
        !_confirmRemoval ||
        _removing ||
        _loading ||
        widget.album.role != 'owner' ||
        _remaining != null ||
        _previewImage == null) {
      return;
    }
    // The confirmation buttons leave the tree while the request runs.
    if (_previewFocus.hasFocus) _previewFocus.requestFocus();
    setState(() {
      _removing = true;
      _removalError = null;
    });
    try {
      final removed = await OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).removePhotoFromAlbum(widget.album.id, asset.id);
      if (!current()) return;
      widget.onMembershipChanged?.call();
      _clearContents();
      _returnToContents();
      _removalNotice = removed
          ? 'Removed from ${widget.album.title}'
          : 'This photo is no longer available in this album.';
      await _loadPage();
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : null;
      if (problem != null && const {401, 403, 404}.contains(problem.status)) {
        _clearContents();
        _accessLost = true;
        _error = problem;
        widget.onMembershipChanged?.call();
        _returnToContents();
        return;
      }
      final delay = problem?.retryAfter;
      if (delay != null && delay > Duration.zero) {
        widget.onRetryAfter(widget.session, _now.add(delay));
        _watchDeadline();
      }
      setState(() {
        _removing = false;
        _removalError =
            problem?.title ?? 'Could not remove this photo. Try again.';
      });
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (current() &&
            _previewFocus.hasPrimaryFocus &&
            _confirmRemoval &&
            !_removing) {
          _cancelButton.requestFocus();
        }
      });
    }
  }

  String? _tileId(FocusNode? node) {
    final tileContext = node?.context;
    if (tileContext == null || !tileContext.mounted) return null;
    return tileContext.findAncestorWidgetOfExactType<StubeMediaTile>()?.item.id;
  }

  void _cancelRemoval() {
    setState(() {
      _confirmRemoval = false;
      _removalError = null;
    });
    _removeButton.requestFocus();
  }

  void _escapePreview() {
    if (_previewAsset != null) {
      if (_removing) return;
      if (_confirmRemoval) return _cancelRemoval();
    }
    _backToContents();
  }

  void _backToContents() => _returnToContents(restoreTile: true);

  /// Does what the arrow of an open photo or of the share page does; false with neither open.
  bool _closeInner() {
    if (_sharing) {
      _closeSharing();
    } else if (_previewAsset != null || _previewUnavailable) {
      if (!_removing || _previewAsset == null) _backToContents();
    } else if (_leaving) {
      _stay();
    } else {
      return false;
    }
    return true;
  }

  void _returnToContents({bool restoreTile = false}) {
    final restoreFocus = _previewFocus.hasFocus;
    final opener = restoreTile ? _opener : null;
    final openerId = _openerId;
    _openerId = null;
    _opener = null;
    ++_previewGeneration;
    final iterator = _previewIterator;
    _previewIterator = null;
    if (iterator != null) unawaited(_cancelPreviewIterator(iterator));
    final image = _previewImage;
    if (image != null) unawaited(_evictImage(image));
    setState(() {
      _previewAsset = null;
      _previewProblem = null;
      _previewUnavailable = false;
      _previewImage = null;
      _previewLoading = false;
      _previewWaitingForDeadline = false;
    });
    if (!restoreFocus) return;
    final generation = _previewGeneration;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          generation != _previewGeneration ||
          !widget.isSessionActive(widget.session) ||
          ModalRoute.isCurrentOf(context) == false) {
        return;
      }
      if (!_accessLost &&
          opener != null &&
          openerId != null &&
          _tileId(opener) == openerId &&
          _assets.any((item) => item.id == openerId && _eligible(item))) {
        opener.requestFocus();
      } else {
        _albumsBack.requestFocus();
      }
    });
  }

  void _fenceThumbnailAttempts(String assetId) {
    final current = _deniedThumbnailThroughPageRequest[assetId] ?? -1;
    if (_pageRequestId > current) {
      _deniedThumbnailThroughPageRequest[assetId] = _pageRequestId;
    }
  }

  void _quarantinePreviewAsset(PhotosTimelineBucketItem asset) {
    _fenceThumbnailAttempts(asset.id);
    _previewDeniedAssets[asset.id] = _pageRequestId;
    _deniedBeforePageRequest[asset.id] = _pageRequestId;
    final thumbnail = _thumbnails.remove(asset.id);
    if (thumbnail is MemoryImage) unawaited(_evictImage(thumbnail));
    setState(() {
      _assets.removeWhere((item) => item.id == asset.id);
      _requestedThumbnails.remove(asset.id);
      _deferredThumbnails.remove(asset.id);
      _awaitingThumbnailAuthorization.remove(asset.id);
    });
  }

  Future<void> _evictImage(MemoryImage image) async {
    await image.evict();
  }

  void _invalidatePreview({required StubeProblem problem}) {
    ++_previewGeneration;
    final iterator = _previewIterator;
    _previewIterator = null;
    if (iterator != null) unawaited(_cancelPreviewIterator(iterator));
    final image = _previewImage;
    if (image != null) unawaited(_evictImage(image));
    setState(() {
      _previewAsset = null;
      _previewProblem = problem;
      _previewUnavailable = true;
      _previewImage = null;
      _previewLoading = false;
      _previewWaitingForDeadline = false;
    });
  }

  Future<void> _cancelPreviewIterator(
    StreamIterator<List<int>> iterator,
  ) async {
    try {
      await iterator.cancel();
    } on Object {
      // The selection lifetime ended; cancellation must not surface a stale error.
    }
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
    final previewAsset = _previewAsset;
    final previous = _stepAction(-1);
    final next = _stepAction(1);
    final contents = Visibility(
      visible: !_sharing && previewAsset == null && !_previewUnavailable,
      maintainState: true,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): widget.onBack,
        },
        child: _buildContents(context),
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
            onChanged: () => widget.onMembershipChanged?.call(),
            onBack: _closeSharing,
            enabled: _remaining == null,
            fillsPage: widget.fillsPage,
          )
        : previewAsset != null || _previewUnavailable
        ? CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.escape): _escapePreview,
              const SingleActivator(LogicalKeyboardKey.arrowLeft): ?previous,
              const SingleActivator(LogicalKeyboardKey.arrowRight): ?next,
              const SingleActivator(LogicalKeyboardKey.home): ?_stepAction(
                -1,
                edge: true,
              ),
              const SingleActivator(LogicalKeyboardKey.end): ?_stepAction(
                1,
                edge: true,
              ),
            },
            child: Focus(
              focusNode: _previewFocus,
              skipTraversal: true,
              child: _buildStillPreview(context, previous, next),
            ),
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

  String? _previewPosition() {
    final current = _previewAsset;
    if (current == null || _previewImage == null || _accessLost) return null;
    var count = 0;
    int? position;
    for (final item in _assets.where(_eligible)) {
      count++;
      if (item.id == current.id) position = count;
    }
    return position == null ? null : 'Photo $position of $count loaded';
  }

  Widget _buildStillPreview(
    BuildContext context,
    VoidCallback? previous,
    VoidCallback? next,
  ) {
    final asset = _previewAsset;
    final generation = _previewGeneration;
    final retry = asset != null && _canRetryStillPreview(asset, generation)
        ? () => _retryStillPreview(asset, generation)
        : null;
    final title = _previewAsset == null
        ? 'Preview unavailable'
        : 'Still preview';
    return AlbumPage(
      fills: widget.fillsPage,
      bar: StubePageBar(
        primary: widget.fillsPage,
        title: title,
        backLabel: 'Back to album contents',
        backFocus: _previewBack,
        onBack: _removing && asset != null ? null : _backToContents,
      ),
      children: [
        if (asset != null &&
            _previewImage != null &&
            widget.album.role == 'owner')
          if (!_confirmRemoval)
            TextButton(
              focusNode: _removeButton,
              onPressed: _loading || _remaining != null
                  ? null
                  : () {
                      setState(() => _confirmRemoval = true);
                      _cancelButton.requestFocus();
                    },
              child: const Text('Remove from album'),
            )
          else ...[
            Text(
              'Remove this photo${asset.hasMotion ? ' and its paired clip' : ''} from “${widget.album.title}”? The photo stays in your library.',
            ),
            if (_removalError != null)
              Semantics(liveRegion: true, child: Text(_removalError!)),
            if (_removing)
              const StubeLoading(label: 'Removing from album')
            else
              Wrap(
                children: [
                  TextButton(
                    focusNode: _cancelButton,
                    onPressed: _cancelRemoval,
                    child: const Text('Cancel'),
                  ),
                  TextButton(
                    onPressed: _remaining != null || _loading
                        ? null
                        : () => _remove(asset, generation),
                    child: const Text('Remove'),
                  ),
                ],
              ),
          ],
        if (_previewImage != null && asset != null)
          if (photoCaptureTime(asset.takenLocal) case final taken?)
            Text('Taken $taken', textAlign: TextAlign.center),
        if (_previewImage != null && asset != null && asset.hasMotion)
          TextButton.icon(
            onPressed: _removing
                ? null
                : () => _openVideo(asset.id, motion: true),
            icon: const Icon(Icons.motion_photos_on),
            label: const Text('Play motion'),
          ),
        if (widget.copies case final copies?
            when copies.saver != null && _previewImage != null && asset != null)
          AlbumPhotoSave(
            key: ValueKey(asset.id),
            assetId: asset.id,
            service: copies,
            session: widget.session,
            createClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: widget.httpClient,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: widget.onAuthenticationFailure,
                  endSessionOnAuthenticationFailure: false,
                ),
            isCurrent: () => _currentPreview(generation, asset),
            onSignInRequired: () =>
                unawaited(widget.onAuthenticationFailure(widget.session)),
            enabled: !_removing && _remaining == null,
            hasMotion: asset.hasMotion,
          ),
        if (_previewPosition() case final position?)
          Wrap(
            alignment: WrapAlignment.center,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              if (previous != null)
                IconButton(
                  tooltip: 'Previous photo',
                  onPressed: previous,
                  icon: const StubeIcon('chevron-left'),
                ),
              Semantics(liveRegion: true, child: Text(position)),
              if (next != null)
                IconButton(
                  tooltip: 'Next photo',
                  onPressed: next,
                  icon: const StubeIcon('chevron-right'),
                ),
            ],
          ),
        if (_previewImage != null &&
            !_confirmRemoval &&
            !_removing &&
            next == null &&
            (_error == null || _failedCursor != null)) ...[
          ..._pageStatus(),
          ..._moreButton(),
        ],
        if (_previewLoading) const StubeLoading(label: 'Loading still preview'),
        if (_previewWaitingForDeadline)
          TextButton(onPressed: retry, child: const Text('Retry preview')),
        if (_previewProblem case final problem?)
          StubeProblemView(
            problem: problem,
            onRetry: retry,
            now: widget.now ?? DateTime.now,
          ),
        if (_previewImage case final image?)
          ZoomableStill(
            imageHeight: MediaQuery.sizeOf(context).height * 0.62,
            key: ObjectKey(image),
            canZoom: !_confirmRemoval && !_removing,
            previous: previous,
            next: next,
            child: Image(
              image: image,
              fit: BoxFit.contain,
              semanticLabel: 'Photo preview',
              errorBuilder: (context, error, stackTrace) {
                if (!identical(_decodeFailureScheduledFor, image)) {
                  _decodeFailureScheduledFor = image;
                  WidgetsBinding.instance.addPostFrameCallback((_) {
                    if (identical(_decodeFailureScheduledFor, image)) {
                      _decodeFailureScheduledFor = null;
                    }
                    if (!mounted ||
                        !_currentPreview(generation, asset!) ||
                        !identical(_previewImage, image)) {
                      unawaited(_evictImage(image));
                      return;
                    }
                    unawaited(_evictImage(image));
                    setState(() {
                      _previewImage = null;
                      _previewLoading = false;
                      _previewWaitingForDeadline = false;
                      _previewProblem = const StubeProblem(
                        type: 'urn:stube:problem:internal',
                        title: 'Could not load preview',
                        status: 500,
                      );
                    });
                  });
                }
                return const SizedBox.shrink();
              },
            ),
          ),
      ],
    );
  }

  bool get _owned => widget.album.role == 'owner';

  bool get _canEdit =>
      _owned &&
      _hasLoadedContents &&
      !_accessLost &&
      !_loading &&
      !_removing &&
      _error == null &&
      _remaining == null &&
      _previewAsset == null;

  List<Widget> _pageStatus() => [
    if (_loadingMore)
      const StubeLoading(label: 'Loading more album contents')
    else if (_error case final error?)
      StubeProblemView(
        problem: error,
        onRetry: _accessLost ? null : _retry,
        now: widget.now ?? DateTime.now,
      ),
  ];

  List<Widget> _moreButton() => [
    if (_nextCursor != null &&
        _error == null &&
        !_loading &&
        _remaining == null)
      TextButton(
        onPressed: _loadMore,
        child: const Text('Load more album contents'),
      ),
  ];

  void _retryAfter(Duration delay) {
    widget.onRetryAfter(widget.session, _now.add(delay));
    _watchDeadline();
  }

  void _closeSharing() {
    setState(() => _sharing = false);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _shareButton.requestFocus();
    });
  }

  Widget _buildContents(BuildContext context) {
    final generation = _generation;
    final description = widget.album.description.trim();
    final error = _error;
    final matching = _assets.where(_matchesFilter);
    final visibleAssets = matching
        .where((asset) => !_awaitingThumbnailAuthorization.contains(asset.id))
        .toList();
    final awaitingThumbnail = matching.any(
      (asset) => _awaitingThumbnailAuthorization.contains(asset.id),
    );
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final inset = AlbumPage.inset(context);
    final onLeft = !_owned && _hasLoadedContents && !_accessLost
        ? widget.onLeft
        : null;
    final pageBar = StubePageBar(
      primary: widget.fillsPage,
      title: widget.album.title,
      subtitle: _subtitle,
      backLabel: 'Back to Albums',
      backFocus: _albumsBack,
      onBack: widget.onBack,
      actions: [
        if (widget.canShare && _owned && !_accessLost)
          StubeBarAction(
            focusNode: _shareButton,
            label: 'Share album ${widget.album.title}',
            icon: const Icon(Icons.person_add_alt_outlined),
            onPressed: _hasLoadedContents && _remaining == null
                ? () => setState(() => _sharing = true)
                : null,
          ),
        if (_canEdit && widget.onEdit != null)
          StubeBarAction(
            label: 'Edit album ${widget.album.title}',
            icon: const Icon(Icons.edit_outlined),
            onPressed: () {
              if (_current(generation) && _canEdit) widget.onEdit?.call();
            },
          ),
        if (_owned && (_assets.isNotEmpty || _favouritesOnly))
          StubeBarAction(
            label: _favouritesOnly ? 'Show all items' : 'Show favourites only',
            selected: _favouritesOnly,
            icon: const Icon(Icons.favorite_border),
            selectedIcon: const Icon(Icons.favorite),
            onPressed: () => setState(() => _favouritesOnly = !_favouritesOnly),
          ),
        StubeBarAction(
          label: 'Refresh album contents',
          icon: const Icon(Icons.refresh),
          onPressed:
              _loading ||
                  _remaining != null ||
                  _failedCursor != null ||
                  _failedFirstPage
              ? null
              : () => unawaited(_loadPage()),
        ),
        if (onLeft != null)
          StubeBarAction(
            label: 'Leave album',
            icon: const Icon(Icons.logout),
            menuOnly: true,
            onPressed: _leaving || _remaining != null
                ? null
                : () => setState(() {
                    _leaving = true;
                    _leaveRunning = false;
                  }),
          ),
      ],
    );
    // The question stays with the bar it came from, wherever the photos are scrolled to.
    final bar = onLeft == null || !_leaving
        ? pageBar
        : CallbackShortcuts(
            bindings: {const SingleActivator(LogicalKeyboardKey.escape): _stay},
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                pageBar,
                Padding(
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
                  ),
                ),
              ],
            ),
          );
    final above = <Widget>[
      if (_hasLoadedContents && description.isNotEmpty) ...[
        Align(
          alignment: AlignmentDirectional.centerStart,
          child: Semantics(
            expanded: _showDescription,
            child: TextButton.icon(
              onPressed: () =>
                  setState(() => _showDescription = !_showDescription),
              icon: Icon(
                _showDescription ? Icons.expand_less : Icons.expand_more,
              ),
              label: Text(
                _showDescription ? 'Hide description' : 'Show description',
              ),
            ),
          ),
        ),
        if (_showDescription) Padding(padding: inset, child: Text(description)),
      ],
      if (_removalNotice != null)
        Padding(
          padding: inset,
          child: Semantics(liveRegion: true, child: Text(_removalNotice!)),
        ),
      if (_loading && _assets.isEmpty)
        const StubeLoading(label: 'Loading album contents'),
      if (_loading && _assets.isNotEmpty && !_loadingMore)
        const StubeLoading(label: 'Refreshing album contents'),
      ..._pageStatus(),
      if (awaitingThumbnail && visibleAssets.isEmpty && !_loading)
        const StubeLoading(label: 'Checking album access'),
      if (_waitingForDeadline && _assets.isEmpty && error == null)
        Padding(
          padding: inset,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text('Try again later'),
              TextButton(
                onPressed: _remaining == null ? _retry : null,
                child: const Text('Retry'),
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
            ? const StubeEmptyState(
                title: 'No favourites in loaded items',
                description:
                    'Choose Show all items to see the rest of the album.',
              )
            : StubeEmptyState(
                title: 'No photos in this album',
                description: _owned
                    ? 'Photos added to this album will appear here.'
                    : 'Photos its owner shares will appear here.',
              ),
    ];
    final below = <Widget>[..._moreButton()];
    Widget column(List<Widget> children) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: children,
    );
    if (visibleAssets.isEmpty) {
      return AlbumPage(
        fills: widget.fillsPage,
        bar: bar,
        children: [...above, ...below],
      );
    }
    Widget grid({Widget? header, Widget? footer}) => Focus(
      focusNode: _gridFocus,
      child: LayoutBuilder(
        builder: (context, constraints) => StubeMediaGrid(
          columns: StubeMediaGridDensity.columnsFor(constraints.maxWidth),
          margin: tokens.space5,
          header: header,
          footer: footer,
          focusableTiles: true,
          onOpen: (item) =>
              item.video ? _openVideo(item.id) : _openStillPreview(item.id),
          sections: [
            StubeMediaSection(
              title: '',
              items: [
                for (final (index, asset) in visibleAssets.indexed)
                  StubeMediaItem(
                    id: asset.id,
                    caption: [
                      asset.kind == 'photo'
                          ? 'Photo ${index + 1}'
                          : 'Item ${index + 1}',
                      ?photoCaptureTime(asset.takenLocal),
                    ].join(', '),
                    favourite: asset.favourite,
                    hasMotion: asset.hasMotion,
                    duration: asset.kind == 'video' && asset.durationMs != null
                        ? Duration(milliseconds: asset.durationMs!)
                        : null,
                    thumb: _thumbnails[asset.id],
                    thumbhash:
                        _awaitingThumbnailAuthorization.contains(asset.id)
                        ? null
                        : asset.thumbhash,
                    video: asset.kind == 'video',
                  ),
              ],
            ),
          ],
        ),
      ),
    );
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
        ],
      );
    }
    return column([
      bar,
      ...above,
      SizedBox(height: MediaQuery.sizeOf(context).height * 0.48, child: grid()),
      ...below,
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
      if (widget.ownerName case final name? when !_owned) 'Shared by $name',
      ?_countLabel,
    ];
    return parts.isEmpty ? null : parts.join(' · ');
  }

  /// How many items the album holds: counted once all of them are loaded, else as the list said.
  String? get _countLabel {
    if (_accessLost) return null;
    final count = _hasLoadedContents && _nextCursor == null && _error == null
        ? _assets.length
        : widget.album.count;
    return count == 0 && !_hasLoadedContents ? null : AlbumPage.count(count);
  }
}
