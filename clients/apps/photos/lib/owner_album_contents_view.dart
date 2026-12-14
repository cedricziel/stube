import 'dart:async';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// A session-scoped, read-only view of one owner's album contents.
class OwnerAlbumContentsView extends StatefulWidget {
  /// Creates the contents view for a deliberately selected owner album.
  const OwnerAlbumContentsView({
    required this.album,
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.retryDeadline,
    required this.onRetryAfter,
    required this.onBack,
    this.now,
    super.key,
  });

  /// The album selected from this session's owner list.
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

  /// Clock used by retry countdowns; apps use wall time.
  final DateTime Function()? now;

  @override
  State<OwnerAlbumContentsView> createState() => _OwnerAlbumContentsViewState();
}

class _OwnerAlbumContentsViewState extends State<OwnerAlbumContentsView> {
  static const _pageSize = 50;
  final _assets = <PhotosTimelineBucketItem>[];
  final _thumbnails = <String, ImageProvider>{};
  final _requestedThumbnails = <String>{};
  // Kept through same-view access resets, then discarded with this view.
  final _deniedBeforePageRequest = <String, int>{};
  final _awaitingThumbnailAuthorization = <String>{};
  final _deferredThumbnails =
      <String, ({PhotosTimelineBucketItem asset, int generation})>{};
  bool _loading = true;
  bool _loadingMore = false;
  bool _waitingForDeadline = false;
  bool _hasLoadedContents = false;
  bool _accessLost = false;
  String? _nextCursor;
  String? _failedCursor;
  bool _failedFirstPage = false;
  StubeProblem? _error;
  int _generation = 0;
  int _pageRequestId = 0;
  Timer? _deadlineTimer;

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
    ++_generation;
    _deadlineTimer?.cancel();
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
      if (!_current(request.generation)) continue;
      _requestedThumbnails.remove(request.asset.id);
      unawaited(_loadThumbnail(request.asset, request.generation));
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
        final deniedAt = _deniedBeforePageRequest[item.id];
        return deniedAt == null || pageRequestId > deniedAt;
      }).toList();
      final knownIds = replace
          ? <String>{}
          : _assets.map((item) => item.id).toSet();
      final newItems = pageCandidates
          .where((item) => knownIds.add(item.id))
          .toList();
      final awaitingThumbnails = newItems
          .where((item) => _deniedBeforePageRequest.containsKey(item.id))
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
        unawaited(_loadThumbnail(asset, thumbnailGeneration));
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
        ++_generation;
        _assets.clear();
        _thumbnails.clear();
        _requestedThumbnails.clear();
        _deferredThumbnails.clear();
        _awaitingThumbnailAuthorization.clear();
        _hasLoadedContents = false;
        _nextCursor = null;
        _failedCursor = null;
        _failedFirstPage = false;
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
    int generation,
  ) async {
    if (!_requestedThumbnails.add(asset.id) || !_current(generation)) return;
    if (_remaining != null) {
      _deferThumbnail(asset, generation);
      return;
    }
    try {
      final stream =
          await OwnerAlbumContentsClient(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: () => _current(generation),
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ).getAssetThumbnail(
            assetId: asset.id,
            variant: 'thumb',
            version: asset.thumbV,
            canSendRequest: () => _remaining == null,
          );
      if (!_current(generation)) {
        await _discardStream(stream);
        return;
      }
      final bytes = BytesBuilder(copy: false);
      await for (final chunk in stream) {
        if (!_current(generation)) return;
        bytes.add(chunk);
      }
      if (!_current(generation)) return;
      setState(() {
        _deniedBeforePageRequest.remove(asset.id);
        _awaitingThumbnailAuthorization.remove(asset.id);
        _thumbnails[asset.id] = MemoryImage(bytes.takeBytes());
      });
    } on OwnerAlbumThumbnailRequestDeferred {
      _deferThumbnail(asset, generation);
    } on Object catch (error) {
      if (!_current(generation)) return;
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
          ++_generation;
          setState(() {
            _assets.clear();
            _thumbnails.clear();
            _requestedThumbnails.clear();
            _deferredThumbnails.clear();
            _awaitingThumbnailAuthorization.clear();
            _hasLoadedContents = false;
            _loading = false;
            _loadingMore = false;
            _waitingForDeadline = false;
            _nextCursor = null;
            _failedCursor = null;
            _failedFirstPage = false;
            _accessLost = true;
            _error = problem;
          });
        } else {
          setState(() {
            _deniedBeforePageRequest[asset.id] = _pageRequestId;
            _awaitingThumbnailAuthorization.remove(asset.id);
            _assets.removeWhere((item) => item.id == asset.id);
            _thumbnails.remove(asset.id);
            _requestedThumbnails.remove(asset.id);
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

  void _deferThumbnail(PhotosTimelineBucketItem asset, int generation) {
    if (!_current(generation)) return;
    if (_remaining == null) {
      _requestedThumbnails.remove(asset.id);
      unawaited(_loadThumbnail(asset, generation));
      return;
    }
    _deferredThumbnails[asset.id] = (asset: asset, generation: generation);
    _watchDeadline();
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
    final error = _error;
    final visibleAssets = _assets
        .where((asset) => !_awaitingThumbnailAuthorization.contains(asset.id))
        .toList();
    final awaitingThumbnail = _assets.length != visibleAssets.length;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            TextButton.icon(
              onPressed: widget.onBack,
              icon: const Icon(Icons.arrow_back),
              label: const Text('Back to Albums'),
            ),
            const Spacer(),
            IconButton(
              tooltip: 'Refresh album contents',
              onPressed:
                  _loading ||
                      _remaining != null ||
                      _failedCursor != null ||
                      _failedFirstPage
                  ? null
                  : () => unawaited(_loadPage()),
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        Text(
          widget.album.title,
          style: Theme.of(context).textTheme.titleMedium,
        ),
        if (_loading && _assets.isEmpty)
          const StubeLoading(label: 'Loading album contents'),
        if (_loading && _assets.isNotEmpty && !_loadingMore)
          const StubeLoading(label: 'Refreshing album contents'),
        if (_loadingMore)
          const StubeLoading(label: 'Loading more album contents'),
        if (awaitingThumbnail && visibleAssets.isEmpty && !_loading)
          const StubeLoading(label: 'Checking album access'),
        if (_waitingForDeadline && _assets.isEmpty && error == null)
          Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Text('Try again later'),
              TextButton(
                onPressed: _remaining == null ? _retry : null,
                child: const Text('Retry'),
              ),
            ],
          ),
        if (error != null)
          StubeProblemView(
            problem: error,
            onRetry: _accessLost ? null : _retry,
            now: widget.now ?? DateTime.now,
          ),
        if (_hasLoadedContents &&
            visibleAssets.isEmpty &&
            !awaitingThumbnail &&
            error == null &&
            !_loading)
          const StubeEmptyState(
            title: 'No photos in this album',
            description: 'Photos added to this album will appear here.',
          ),
        if (visibleAssets.isNotEmpty) ...[
          SizedBox(
            height: MediaQuery.sizeOf(context).height * 0.48,
            child: StubeMediaGrid(
              sections: [
                StubeMediaSection(
                  title: '',
                  items: [
                    for (final asset in visibleAssets)
                      StubeMediaItem(
                        id: asset.id,
                        caption: asset.id,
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
        ],
        if (_nextCursor != null &&
            error == null &&
            !_loading &&
            _remaining == null)
          TextButton(
            onPressed: _loadingMore ? null : _loadMore,
            child: const Text('Load more album contents'),
          ),
      ],
    );
  }
}
