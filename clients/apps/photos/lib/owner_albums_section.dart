import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// A session-scoped, read-only view of albums the active account owns.
class OwnerAlbumsSection extends StatefulWidget {
  /// Creates the list for the active account and shared HTTP client.
  const OwnerAlbumsSection({
    required this.session,
    required this.httpClient,
    super.key,
  });

  /// The account whose token and server scope every request.
  final AccountSession session;

  /// The app's shared client for HTTP transport.
  final http.Client httpClient;

  @override
  State<OwnerAlbumsSection> createState() => _OwnerAlbumsSectionState();
}

class _OwnerAlbumsSectionState extends State<OwnerAlbumsSection> {
  static const _pageSize = 50;
  final _albums = <PhotosAlbumSummary>[];
  String? _nextCursor;
  String? _failedCursor;
  Object? _error;
  bool _loading = true;
  bool _loadingMore = false;
  int _generation = 0;

  @override
  void initState() {
    super.initState();
    _loadFirstPage();
  }

  bool _current(int generation) => mounted && generation == _generation;

  Future<void> _loadFirstPage() async {
    final generation = ++_generation;
    setState(() {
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
    try {
      var token = await widget.session.tokens.accessTokenFor();
      if (!_current(generation)) return;
      if (token == null) {
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      Future<PhotosAlbumPage> request() => PhotosApi(
        StubeClient(
          baseUrl: widget.session.server.origin,
          httpClient: widget.httpClient,
          bearerToken: () => token,
        ),
      ).listAlbums(filter: 'owned', cursor: cursor, limit: _pageSize);

      PhotosAlbumPage page;
      try {
        page = await request();
      } on StubeProblem catch (problem) {
        if (problem.status != 401 ||
            problem.type != 'urn:stube:problem:unauthenticated' ||
            !_current(generation)) {
          rethrow;
        }
        token = await widget.session.tokens.refresh();
        if (!_current(generation) || token == null) rethrow;
        page = await request();
      }
      if (!_current(generation)) return;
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
      if (!_current(generation)) return;
      final problem = error is StubeProblem ? error : null;
      final accessDenied = problem?.type == 'urn:stube:problem:forbidden';
      final authenticationFailed = problem?.status == 401;
      setState(() {
        if (accessDenied || authenticationFailed) {
          _albums.clear();
          _nextCursor = null;
          _failedCursor = null;
        } else {
          _failedCursor = cursor;
        }
        _error =
            problem ??
            const StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Could not load albums',
              status: 500,
            );
        _loading = false;
        _loadingMore = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_loading) return const StubeLoading(label: 'Loading albums');
    final error = _error;
    if (_albums.isEmpty && error != null) {
      final problem = error as StubeProblem;
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          StubeProblemView(problem: problem, onRetry: _loadFirstPage),
          if (problem.type == 'urn:stube:problem:forbidden')
            TextButton(onPressed: _loadFirstPage, child: const Text('Retry')),
        ],
      );
    }
    if (_albums.isEmpty) {
      return const StubeEmptyState(
        title: 'No albums yet',
        description: 'Albums you own will appear here.',
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: AlignmentDirectional.centerEnd,
          child: IconButton(
            tooltip: 'Refresh albums',
            onPressed: _loadingMore ? null : _loadFirstPage,
            icon: const Icon(Icons.refresh),
          ),
        ),
        for (final album in _albums)
          ListTile(
            title: Text(album.title),
            subtitle: Text('${album.count} photos'),
            leading: const Icon(Icons.photo_album_outlined),
          ),
        if (error != null)
          StubeProblemView(
            problem: error as StubeProblem,
            onRetry: _loadNextPage,
          ),
        if (_nextCursor != null || _failedCursor != null)
          TextButton(
            onPressed: _loadingMore ? null : _loadNextPage,
            child: Text(_loadingMore ? 'Loading…' : 'Load more albums'),
          ),
      ],
    );
  }
}
