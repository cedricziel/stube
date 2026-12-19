import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'owner_album_contents_view.dart';

/// A session-scoped, read-only view of albums the active account owns.
class OwnerAlbumsSection extends StatefulWidget {
  /// Creates the list for the active account and shared HTTP client.
  const OwnerAlbumsSection({
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.retryDeadline,
    required this.onRetryAfter,
    this.loadOnOpen = false,
    this.now,
    super.key,
  });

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

  /// Start the first page when the person explicitly opened this route.
  final bool loadOnOpen;

  /// Clock used by retry countdowns; apps use wall time.
  final DateTime Function()? now;

  @override
  State<OwnerAlbumsSection> createState() => _OwnerAlbumsSectionState();
}

class _OwnerAlbumsSectionState extends State<OwnerAlbumsSection> {
  static const _pageSize = 50;
  final _albums = <PhotosAlbumSummary>[];
  String? _nextCursor;
  String? _failedCursor;
  bool _failedFirstPage = false;
  StubeProblem? _error;
  bool _started = false;
  bool _loading = false;
  bool _loadingMore = false;
  int _generation = 0;
  PhotosAlbumSummary? _openAlbum;
  Timer? _deadlineTimer;

  DateTime get _now => widget.now?.call() ?? DateTime.now();
  DateTime? get _activeDeadline => widget.retryDeadline(widget.session);
  Duration? get _remaining {
    final deadline = _activeDeadline;
    return deadline == null || !deadline.isAfter(_now)
        ? null
        : deadline.difference(_now);
  }

  void _watchDeadline() {
    if (!mounted) return;
    _deadlineTimer?.cancel();
    if (_remaining == null) return;
    _deadlineTimer = Timer.periodic(const Duration(seconds: 1), (timer) {
      if (!mounted) return timer.cancel();
      setState(() {});
      if (_remaining == null) timer.cancel();
    });
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _watchDeadline();
      if (widget.loadOnOpen &&
          !_started &&
          widget.isSessionActive(widget.session)) {
        unawaited(_loadFirstPage());
      }
    });
  }

  @override
  void dispose() {
    _deadlineTimer?.cancel();
    super.dispose();
  }

  bool _current(int generation, AccountSession session) =>
      mounted &&
      generation == _generation &&
      identical(session, widget.session) &&
      widget.isSessionActive(session);

  Future<void> _loadFirstPage() async {
    if (_remaining != null) return;
    final generation = ++_generation;
    setState(() {
      _started = true;
      _failedCursor = null;
      _failedFirstPage = false;
      _error = null;
      _loading = true;
      _loadingMore = false;
    });
    await _requestPage(generation, null, replace: true);
  }

  void _openOwnerAlbum(PhotosAlbumSummary album) {
    setState(() => _openAlbum = album);
  }

  void _returnToAlbums() {
    setState(() => _openAlbum = null);
  }

  Future<void> _loadNextPage() async {
    if (_remaining != null || _loading || _loadingMore || _failedFirstPage) {
      return;
    }
    final cursor = _failedCursor ?? _nextCursor;
    if (cursor == null || _loadingMore) return;
    final generation = _generation;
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
  }) async {
    final session = widget.session;
    if (_remaining != null) return;
    try {
      final page = await OwnerAlbumListClient(
        session: session,
        httpClient: widget.httpClient,
        isCurrent: () => _current(generation, session),
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).listAlbums(cursor: cursor, limit: _pageSize);
      if (!_current(generation, session)) return;
      setState(() {
        if (replace) _albums.clear();
        _albums.addAll(page.items);
        _nextCursor = page.nextCursor;
        _failedCursor = null;
        _failedFirstPage = false;
        _error = null;
        _loading = false;
        _loadingMore = false;
      });
    } on Object catch (error) {
      if (!_current(generation, session)) return;
      final problem = error is StubeProblem
          ? error
          : const StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Could not load albums',
              status: 500,
            );
      final accessDenied = problem.type == 'urn:stube:problem:forbidden';
      final authenticationFailed = problem.status == 401;
      final retryAfter = problem.retryAfter;
      if (retryAfter != null && retryAfter > Duration.zero) {
        widget.onRetryAfter(session, _now.add(retryAfter));
        WidgetsBinding.instance.addPostFrameCallback((_) => _watchDeadline());
      }
      setState(() {
        if (accessDenied || authenticationFailed) {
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
  }

  Widget _refreshButton(StubeProblem? error) => Align(
    alignment: AlignmentDirectional.centerEnd,
    child: IconButton(
      tooltip: 'Refresh albums',
      onPressed: _loading || _loadingMore || error != null || _remaining != null
          ? null
          : _loadFirstPage,
      icon: const Icon(Icons.refresh),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final openAlbum = _openAlbum;
    if (openAlbum != null) {
      return OwnerAlbumContentsView(
        key: ValueKey((ObjectKey(widget.session), openAlbum.id)),
        album: openAlbum,
        session: widget.session,
        httpClient: widget.httpClient,
        isSessionActive: widget.isSessionActive,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        retryDeadline: widget.retryDeadline,
        onRetryAfter: widget.onRetryAfter,
        now: widget.now,
        onBack: _returnToAlbums,
      );
    }
    final remaining = _remaining;
    if (!_started) {
      return Align(
        alignment: AlignmentDirectional.centerStart,
        child: remaining == null
            ? TextButton(
                onPressed: _loadFirstPage,
                child: const Text('Load albums'),
              )
            : Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Text('Try again later'),
                  TextButton(onPressed: null, child: const Text('Retry')),
                ],
              ),
      );
    }
    if (_loading && _albums.isEmpty) {
      return const StubeLoading(label: 'Loading albums');
    }
    final error = _error;
    if (_albums.isEmpty && error != null) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          StubeProblemView(
            problem: error,
            onRetry: _loadFirstPage,
            now: widget.now ?? DateTime.now,
          ),
          if (error.type == 'urn:stube:problem:forbidden')
            TextButton(
              onPressed: remaining == null ? _loadFirstPage : null,
              child: const Text('Retry'),
            ),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_loading) const StubeLoading(label: 'Refreshing albums'),
        if (_loadingMore) const StubeLoading(label: 'Loading more albums'),
        _refreshButton(error),
        if (_albums.isEmpty)
          const StubeEmptyState(
            title: 'No albums yet',
            description: 'Albums you own will appear here.',
          ),
        for (final album in _albums)
          ListTile(
            title: Text(album.title),
            subtitle: Text('${album.count} photos'),
            leading: const Icon(Icons.photo_album_outlined),
            onTap: () => _openOwnerAlbum(album),
          ),
        if (error != null)
          StubeProblemView(
            problem: error,
            onRetry: _failedFirstPage ? _loadFirstPage : _loadNextPage,
            now: widget.now ?? DateTime.now,
          ),
        if (error == null &&
            remaining == null &&
            !_loading &&
            !_loadingMore &&
            (_nextCursor != null || _failedCursor != null))
          TextButton(
            onPressed: _loadNextPage,
            child: const Text('Load more albums'),
          ),
      ],
    );
  }
}
