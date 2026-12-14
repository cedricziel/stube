import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// A session-scoped, read-only view of albums the active account owns.
class OwnerAlbumsSection extends StatefulWidget {
  /// Creates the list for the active account and shared HTTP client.
  const OwnerAlbumsSection({
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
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
  StubeProblem? _error;
  bool _started = false;
  bool _loading = false;
  bool _loadingMore = false;
  int _generation = 0;

  bool _current(int generation, AccountSession session) =>
      mounted &&
      generation == _generation &&
      identical(session, widget.session) &&
      widget.isSessionActive(session);

  Future<void> _loadFirstPage() async {
    final generation = ++_generation;
    setState(() {
      _started = true;
      _albums.clear();
      _nextCursor = null;
      _failedCursor = null;
      _error = null;
      _loading = true;
      _loadingMore = false;
    });
    await _requestPage(generation, null, replace: true);
  }

  Future<void> _loadNextPage() async {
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
      setState(() {
        if (accessDenied || authenticationFailed) {
          _albums.clear();
          _nextCursor = null;
          _failedCursor = null;
        } else {
          _failedCursor = cursor;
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
      onPressed: _loadingMore || error != null ? null : _loadFirstPage,
      icon: const Icon(Icons.refresh),
    ),
  );

  @override
  Widget build(BuildContext context) {
    if (!_started) {
      return Align(
        alignment: AlignmentDirectional.centerStart,
        child: TextButton(
          onPressed: _loadFirstPage,
          child: const Text('Load albums'),
        ),
      );
    }
    if (_loading) return const StubeLoading(label: 'Loading albums');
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
            TextButton(onPressed: _loadFirstPage, child: const Text('Retry')),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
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
          ),
        if (error != null)
          StubeProblemView(
            problem: error,
            onRetry: _loadNextPage,
            now: widget.now ?? DateTime.now,
          ),
        if (error == null &&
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
