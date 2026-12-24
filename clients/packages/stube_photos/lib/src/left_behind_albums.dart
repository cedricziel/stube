import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';

/// Shared albums whose owner left the household, for a household owner to end.
///
/// The household owner may not see what is in them, so the page names no photo, cover or count.
class LeftBehindAlbums extends StatefulWidget {
  /// Creates the page for [albums].
  const LeftBehindAlbums({
    required this.albums,
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.onRetryAfter,
    required this.onDeleted,
    required this.onBack,
    this.names = const {},
    this.enabled = true,
    this.fillsPage = false,
    super.key,
  });

  /// The albums to list.
  final List<PhotosLeftBehindAlbum> albums;

  /// The names of people who left, by account id. An account without one is "Someone who left".
  final Map<String, String> names;

  /// The household owner's account.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Called with the time the server asks to wait.
  final ValueChanged<Duration> onRetryAfter;

  /// Called with the id of an album that is gone.
  final ValueChanged<String> onDeleted;

  /// Returns to the album list.
  final VoidCallback onBack;

  /// Whether requests may be sent now.
  final bool enabled;

  /// Whether the view has the height of a page to itself; see [AlbumPage.fills].
  final bool fillsPage;

  @override
  State<LeftBehindAlbums> createState() => _LeftBehindAlbumsState();
}

class _LeftBehindAlbumsState extends State<LeftBehindAlbums> {
  final _back = FocusNode();
  final _delete = FocusNode();
  final _cancel = FocusNode();

  /// The album [_delete] belongs to, and whether its question is open.
  String? _chosen;
  bool _asking = false;
  bool _busy = false;
  String? _notice;
  bool _failed = false;

  @override
  void dispose() {
    _back.dispose();
    _delete.dispose();
    _cancel.dispose();
    super.dispose();
  }

  void _focus(FocusNode node) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && node.context != null) node.requestFocus();
      });

  void _ask(PhotosLeftBehindAlbum album) {
    setState(() {
      _chosen = album.id;
      _asking = true;
      _notice = null;
    });
    _focus(_cancel);
  }

  void _keep() {
    if (_busy) return;
    setState(() {
      _asking = false;
      _notice = null;
    });
    _focus(_delete);
  }

  Future<void> _end(PhotosLeftBehindAlbum album) async {
    if (_busy || !widget.enabled) return;
    bool current() => mounted && widget.isSessionActive(widget.session);
    setState(() {
      _busy = true;
      _notice = null;
    });
    try {
      try {
        await LeftBehindAlbumsClient(
          session: widget.session,
          httpClient: widget.httpClient,
          isCurrent: current,
          onAuthenticationFailure: widget.onAuthenticationFailure,
        ).delete(album.id);
      } on StubeProblem catch (problem) {
        // Gone already, as after a lost answer or when its owner is back.
        if (problem.status != 404) rethrow;
      }
      if (!current()) return;
      _asking = false;
      _failed = false;
      _notice = '“${album.title}” is deleted.';
      widget.onDeleted(album.id);
      _focus(_back);
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : null;
      if (problem?.retryAfter case final delay? when delay > Duration.zero) {
        widget.onRetryAfter(delay);
      }
      _failed = true;
      _notice = problem?.title ?? 'Could not delete the album. Try again.';
      _focus(_cancel);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  String _leaver(PhotosLeftBehindAlbum album) =>
      widget.names[album.leftBy] ?? 'Someone who left';

  static String _audience(PhotosLeftBehindAlbum album) =>
      switch (album.people) {
        _ when album.everyoneInHousehold => 'Everyone in the household sees it',
        1 => '1 person sees it',
        final people => '${people ?? 0} people see it',
      };

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final inset = AlbumPage.inset(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): _asking
            ? _keep
            : widget.onBack,
      },
      child: AlbumPage(
        fills: widget.fillsPage,
        bar: StubePageBar(
          primary: widget.fillsPage,
          title: 'Albums left behind',
          backLabel: 'Back to Albums',
          backFocus: _back,
          autofocusBack: true,
          onBack: widget.onBack,
        ),
        children: [
          AlbumPage.rows(
            context,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: tokens.space2,
              children: [
                if (widget.albums.isNotEmpty)
                  Padding(
                    padding: inset,
                    child: Text(
                      'The people who shared these albums have left the household, '
                      'so only a household owner can delete them.',
                      style: theme.textTheme.bodyMedium?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                if (_notice case final notice?)
                  Padding(
                    padding: inset,
                    child: Semantics(
                      liveRegion: true,
                      child: _failed
                          ? StubeMessageBlock.error(message: notice)
                          : StubeMessageBlock.info(message: notice),
                    ),
                  ),
                if (widget.albums.isEmpty)
                  const StubeEmptyState(title: 'No albums left behind'),
                for (final album in widget.albums) ...[
                  ListTile(
                    key: ValueKey(album.id),
                    leading: const Icon(Icons.photo_album_outlined),
                    title: Text(album.title),
                    subtitle: Text('${_leaver(album)} · ${_audience(album)}'),
                    trailing: _asking && _chosen == album.id
                        ? null
                        : TextButton(
                            focusNode: _chosen == album.id ? _delete : null,
                            onPressed: _busy || !widget.enabled
                                ? null
                                : () => _ask(album),
                            child: Text(
                              'Delete',
                              semanticsLabel: 'Delete: ${album.title}',
                            ),
                          ),
                  ),
                  if (_asking && _chosen == album.id)
                    Padding(padding: inset, child: _question(album, tokens)),
                ],
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _question(PhotosLeftBehindAlbum album, StubeTokens tokens) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        'Delete “${album.title}”? The album ends for everyone who sees it. No '
        'photo is deleted.',
      ),
      if (_busy)
        const StubeLoading(label: 'Deleting the album')
      else
        Wrap(
          spacing: tokens.space2,
          children: [
            TextButton(
              focusNode: _cancel,
              onPressed: _keep,
              child: const Text('Cancel'),
            ),
            TextButton(
              onPressed: widget.enabled ? () => unawaited(_end(album)) : null,
              child: const Text('Delete album'),
            ),
          ],
        ),
    ],
  );
}
